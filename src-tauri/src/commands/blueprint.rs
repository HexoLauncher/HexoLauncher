use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Mutex as StdMutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use base64::Engine;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;

use super::modpack_browse::http;
use super::{minecraft_dir, path_string};
use crate::error::{CmdError, CmdResult};
use crate::store::accounts::{self, AccountKind, AccountStore};
use crate::store::{now_secs, read_json, store_dir, store_file, write_json};

const AUTH_FILE: &str = "blueprint_auth.json";
const MOJANG_JOIN: &str = "https://sessionserver.mojang.com/session/minecraft/join";
const SESSION_MARGIN_SECS: u64 = 60;
const SILENT_LOGIN_COOLDOWN: Duration = Duration::from_secs(60);
const SILENT_LOGIN_TIMEOUT: Duration = Duration::from_secs(15);
const MAX_IMAGE_BYTES: usize = 10 * 1024 * 1024;

/// 藍圖庫登入單飛鎖；永遠先拿此鎖再呼叫 `accounts::resolve`，避免與帳號鎖互鎖。
static BLUEPRINT_LOGIN_LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
/// 僅保護 `blueprint_auth.json` 讀改寫的短鎖，絕不跨越網路呼叫持有。
static AUTH_STORE_LOCK: OnceLock<AsyncMutex<()>> = OnceLock::new();
static AUTH_RUNTIME: OnceLock<StdMutex<AuthRuntime>> = OnceLock::new();

fn blueprint_login_lock() -> &'static AsyncMutex<()> {
    BLUEPRINT_LOGIN_LOCK.get_or_init(|| AsyncMutex::new(()))
}

fn auth_store_lock() -> &'static AsyncMutex<()> {
    AUTH_STORE_LOCK.get_or_init(|| AsyncMutex::new(()))
}

fn auth_runtime() -> MutexGuard<'static, AuthRuntime> {
    AUTH_RUNTIME
        .get_or_init(|| StdMutex::new(AuthRuntime::default()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
struct AuthRuntime {
    cooldowns: HashMap<String, Instant>,
    logout_gen: HashMap<String, u64>,
}

impl AuthRuntime {
    fn is_in_cooldown(&self, key: &str, now: Instant) -> bool {
        self.cooldowns.get(key).is_some_and(|until| now < *until)
    }

    fn set_cooldown(&mut self, key: &str, now: Instant) {
        self.cooldowns
            .insert(key.to_string(), now + SILENT_LOGIN_COOLDOWN);
    }

    fn clear_cooldown(&mut self, key: &str) {
        self.cooldowns.remove(key);
    }

    fn logout_gen(&self, key: &str) -> u64 {
        self.logout_gen.get(key).copied().unwrap_or(0)
    }

    fn record_logout(&mut self, key: &str) {
        let entry = self.logout_gen.entry(key.to_string()).or_insert(0);
        *entry = entry.wrapping_add(1);
        self.cooldowns.remove(key);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SessionDecision {
    Missing,
    Valid,
    Expired,
    ExpiredInCooldown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FailureKind {
    Definitive,
    Transient,
}

fn is_session_expired(session: &StoredSession, now: u64) -> bool {
    session.expires_at != 0 && session.expires_at <= now + SESSION_MARGIN_SECS
}

fn decide_session(
    saved: Option<&StoredSession>,
    now: u64,
    in_cooldown: bool,
) -> SessionDecision {
    match saved {
        None => SessionDecision::Missing,
        Some(s) if !is_session_expired(s, now) => SessionDecision::Valid,
        Some(_) if in_cooldown => SessionDecision::ExpiredInCooldown,
        Some(_) => SessionDecision::Expired,
    }
}

fn classify_account_error(err: &CmdError) -> FailureKind {
    if err.kind == "noAccount"
        || matches!(
            err.code.as_deref(),
            Some(
                "login_expired"
                    | "no_refresh_token"
                    | "no_account"
                    | "account_not_found"
                    | "offline_no_refresh"
            )
        )
    {
        FailureKind::Definitive
    } else {
        FailureKind::Transient
    }
}

fn classify_mojang_status(status: reqwest::StatusCode) -> FailureKind {
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        FailureKind::Definitive
    } else {
        FailureKind::Transient
    }
}

fn classify_server_error(
    status: reqwest::StatusCode,
    server_code: Option<&str>,
) -> FailureKind {
    if server_code == Some("terms_required")
        || status == reqwest::StatusCode::UNAUTHORIZED
        || status == reqwest::StatusCode::FORBIDDEN
    {
        FailureKind::Definitive
    } else {
        FailureKind::Transient
    }
}

const SERVER: Option<&str> = match option_env!("NOLAUNCHER_BLUEPRINT_SERVER") {
    Some(url) if !url.is_empty() => Some(url),
    _ if cfg!(debug_assertions) => Some("http://localhost:8080"),
    _ => None,
};

const WEB: Option<&str> = match option_env!("NOLAUNCHER_BLUEPRINT_WEB") {
    Some(url) if !url.is_empty() => Some(url),
    _ if cfg!(debug_assertions) => Some("http://localhost:5173"),
    _ => None,
};

pub fn cache_dir() -> CmdResult<PathBuf> {
    Ok(store_dir()?.join("blueprint-cache"))
}

fn web_url() -> Option<String> {
    WEB.map(|url| url.trim_end_matches('/').to_string())
}

fn server_url() -> CmdResult<String> {
    SERVER
        .map(|url| url.trim_end_matches('/').to_string())
        .ok_or_else(|| CmdError::coded("blueprintUnavailable", "blueprint_unavailable", &[]))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct User {
    pub uuid: String,
    pub username: String,
    #[serde(alias = "createdAt")]
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Tag {
    pub slug: String,
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Owner {
    pub uuid: String,
    pub username: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VersionRange {
    pub min: Option<String>,
    pub max: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileInfo {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Cover {
    pub url: Option<String>,
    pub source: Option<String>,
    pub image_id: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Render {
    pub status: String,
    pub url: Option<String>,
    pub error: Option<String>,
    pub mc_version: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Image {
    pub id: String,
    pub url: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct Blueprint {
    pub id: String,
    pub owner: Owner,
    pub name: String,
    pub description: String,
    pub format: String,
    pub tags: Vec<String>,
    pub mc_versions: VersionRange,
    pub data_version: Option<i64>,
    pub size: Option<Vec<i64>>,
    pub total_blocks: Option<i64>,
    pub file: FileInfo,
    pub cover: Cover,
    pub render: Render,
    pub images: Vec<Image>,
    pub download_count: u64,
    #[serde(default)]
    pub view_count: u64,
    #[serde(default)]
    pub like_count: u64,
    #[serde(default)]
    pub favorite_count: u64,
    /// 登入時才有：自己有沒有點讚／收藏。
    #[serde(default)]
    pub viewer: Option<Viewer>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Viewer {
    pub liked: bool,
    pub favorited: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "camelCase", deserialize = "snake_case"))]
pub struct BlueprintList {
    pub items: Vec<Blueprint>,
    pub page: u32,
    pub per_page: u32,
    pub total: u64,
}

#[derive(Debug, Deserialize)]
struct Challenge {
    server_id: String,
}

#[derive(Debug, Deserialize)]
struct LoginResponse {
    token: String,
    user: User,
}

#[derive(Debug, Deserialize)]
struct ServerError {
    error: String,
    message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoredSession {
    token: String,
    expires_at: u64,
    user: User,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct AuthStore {
    sessions: HashMap<String, StoredSession>,
    terms: HashMap<String, String>,
}

#[derive(Debug, Deserialize)]
struct TermsResponse {
    version: String,
    content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintTerms {
    pub version: String,
    pub content: String,
    pub accepted: bool,
}

impl AuthStore {
    async fn load() -> CmdResult<Self> {
        Ok(read_json(&store_file(AUTH_FILE)?)
            .await?
            .unwrap_or_default())
    }

    async fn save(&self) -> CmdResult<()> {
        write_json(&store_file(AUTH_FILE)?, self).await
    }
}

fn session_key(server: &str, uuid: &str) -> String {
    format!("{}|{}", server, plain_uuid(uuid))
}

fn plain_uuid(uuid: &str) -> String {
    uuid.replace('-', "").to_ascii_lowercase()
}

fn jwt_exp(token: &str) -> u64 {
    let Some(payload) = token.split('.').nth(1) else {
        return 0;
    };
    base64::engine::general_purpose::URL_SAFE_NO_PAD
        .decode(payload.trim_end_matches('='))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .and_then(|claims| claims.get("exp").and_then(|v| v.as_u64()))
        .unwrap_or(0)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionAccount {
    pub id: String,
    pub player_name: String,
    pub online: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlueprintSession {
    pub server: String,
    /// 藍圖庫網站的網址；沒有設定時為 null。
    pub web: Option<String>,
    /// 啟動器目前選的帳號；離線帳號可以瀏覽和下載，但不能登入藍圖庫。
    pub account: Option<SessionAccount>,
    /// 已登入藍圖庫時的使用者。
    pub user: Option<User>,
}

async fn current_session_state(
    server: &str,
) -> CmdResult<(BlueprintSession, Option<(String, String)>, SessionDecision)> {
    let store = AccountStore::load().await?;
    let selected = store
        .selected
        .as_deref()
        .and_then(|id| store.accounts.iter().find(|a| a.id == id));

    let Some(account) = selected else {
        return Ok((
            BlueprintSession {
                server: server.to_string(),
                web: web_url(),
                account: None,
                user: None,
            },
            None,
            SessionDecision::Missing,
        ));
    };

    let online = account.kind == AccountKind::Microsoft;
    let mut user = None;
    let mut token_and_uuid = None;
    let mut decision = SessionDecision::Missing;
    if online && !account.uuid.is_empty() {
        let auth = AuthStore::load().await?;
        let key = session_key(server, &account.uuid);
        let in_cooldown = auth_runtime().is_in_cooldown(&key, Instant::now());
        let saved = auth.sessions.get(&key);
        decision = decide_session(saved, now_secs(), in_cooldown);
        if decision == SessionDecision::Valid {
            if let Some(saved) = saved {
                user = Some(saved.user.clone());
                token_and_uuid = Some((saved.token.clone(), saved.user.uuid.clone()));
            }
        }
    }

    Ok((
        BlueprintSession {
            server: server.to_string(),
            web: web_url(),
            account: Some(SessionAccount {
                id: account.id.clone(),
                player_name: account.player_name.clone(),
                online,
            }),
            user,
        },
        token_and_uuid,
        decision,
    ))
}

async fn forget_session(server: &str, uuid: &str) -> CmdResult<()> {
    let _guard = auth_store_lock().lock().await;
    let mut auth = AuthStore::load().await?;
    if auth.sessions.remove(&session_key(server, uuid)).is_some() {
        auth.save().await?;
    }
    Ok(())
}

/// 收到 401 時不直接刪除紀錄，改標記為過期以觸發靜默續期。
/// 只在儲存的 token 仍等於被拒絕的那一把時才標記，避免蓋掉同時續期好的新權杖。
async fn mark_session_expired(server: &str, uuid: &str, rejected_token: &str) -> CmdResult<()> {
    let _guard = auth_store_lock().lock().await;
    let mut auth = AuthStore::load().await?;
    if let Some(saved) = auth.sessions.get_mut(&session_key(server, uuid)) {
        if saved.token == rejected_token {
            saved.expires_at = 1;
            auth.save().await?;
        }
    }
    Ok(())
}

fn not_signed_in() -> CmdError {
    CmdError::coded("blueprintAuth", "blueprint_not_signed_in", &[])
}

struct Authed {
    server: String,
    token: String,
    uuid: String,
}

struct LoginOutcome {
    token: String,
    expires_at: u64,
    user: User,
}

#[derive(Debug)]
struct LoginError {
    error: CmdError,
    kind: FailureKind,
}

async fn parse_server_failure(response: reqwest::Response) -> (CmdError, FailureKind) {
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    let parsed = serde_json::from_str::<ServerError>(&body).ok();
    let server_code = parsed.as_ref().map(|err| err.error.as_str());
    let kind = classify_server_error(status, server_code);
    let message = match &parsed {
        Some(err) => format!("{}（{}）", err.message, err.error),
        None if !body.trim().is_empty() => format!("HTTP {}: {}", status.as_u16(), body.trim()),
        None => format!("HTTP {}", status.as_u16()),
    };
    let err_kind = if server_code == Some("terms_required") {
        "blueprintTerms"
    } else if status == reqwest::StatusCode::UNAUTHORIZED {
        "blueprintAuth"
    } else {
        "blueprint"
    };
    (CmdError::new(err_kind, message), kind)
}

async fn perform_blueprint_login_http(
    server: &str,
    mojang_join_url: &str,
    player_name: &str,
    access_token: &str,
    uuid: &str,
    terms_version: Option<&str>,
) -> Result<LoginOutcome, LoginError> {
    let challenge_resp = http()
        .post(format!("{}/auth/challenge", server))
        .header(reqwest::header::CONTENT_LENGTH, 0)
        .send()
        .await
        .map_err(|e| LoginError {
            error: e.into(),
            kind: FailureKind::Transient,
        })?;
    if !challenge_resp.status().is_success() {
        let (error, kind) = parse_server_failure(challenge_resp).await;
        return Err(LoginError { error, kind });
    }
    let challenge: Challenge = challenge_resp.json().await.map_err(|e| LoginError {
        error: e.into(),
        kind: FailureKind::Transient,
    })?;

    let joined = http()
        .post(mojang_join_url)
        .json(&serde_json::json!({
            "accessToken": access_token,
            "selectedProfile": plain_uuid(uuid),
            "serverId": challenge.server_id,
        }))
        .send()
        .await
        .map_err(|e| LoginError {
            error: e.into(),
            kind: FailureKind::Transient,
        })?;
    if !joined.status().is_success() {
        let status = joined.status();
        return Err(LoginError {
            error: CmdError::coded(
                "blueprintAuth",
                "blueprint_mojang_rejected",
                &[("status", &status.as_u16())],
            ),
            kind: classify_mojang_status(status),
        });
    }

    let login_resp = http()
        .post(format!("{}/auth/login", server))
        .json(&serde_json::json!({
            "username": player_name,
            "server_id": challenge.server_id,
            "terms_version": terms_version,
        }))
        .send()
        .await
        .map_err(|e| LoginError {
            error: e.into(),
            kind: FailureKind::Transient,
        })?;
    if !login_resp.status().is_success() {
        let (error, kind) = parse_server_failure(login_resp).await;
        return Err(LoginError { error, kind });
    }
    let login: LoginResponse = login_resp.json().await.map_err(|e| LoginError {
        error: e.into(),
        kind: FailureKind::Transient,
    })?;

    Ok(LoginOutcome {
        expires_at: jwt_exp(&login.token),
        token: login.token,
        user: login.user,
    })
}

async fn perform_login_for_account(
    server: &str,
    account_id: &str,
    terms_version: Option<&str>,
) -> Result<(String, LoginOutcome), LoginError> {
    let account = accounts::resolve(Some(account_id))
        .await
        .map_err(|error| LoginError {
            kind: classify_account_error(&error),
            error,
        })?;
    let (Some(access_token), Some(uuid)) = (account.access_token, account.uuid) else {
        return Err(LoginError {
            error: CmdError::coded("blueprintAuth", "blueprint_offline_account", &[]),
            kind: FailureKind::Definitive,
        });
    };
    let outcome = perform_blueprint_login_http(
        server,
        MOJANG_JOIN,
        &account.player_name,
        &access_token,
        &uuid,
        terms_version,
    )
    .await?;
    Ok((uuid, outcome))
}

/// 僅在目前選取的 Microsoft 帳號有既有工作階段且已過期時靜默重登；受單飛鎖與 15 秒逾時保護。
async fn silent_renew_selected(server: &str) -> Option<Authed> {
    let deadline = tokio::time::Instant::now() + SILENT_LOGIN_TIMEOUT;
    let _login_guard = match tokio::time::timeout_at(deadline, blueprint_login_lock().lock()).await
    {
        Ok(guard) => guard,
        Err(_) => return None,
    };

    let store = AccountStore::load().await.ok()?;
    let account = store
        .selected
        .as_deref()
        .and_then(|id| store.accounts.iter().find(|a| a.id == id))?;
    if account.kind != AccountKind::Microsoft || account.uuid.is_empty() {
        return None;
    }

    let account_id = account.id.clone();
    let uuid = account.uuid.clone();
    let key = session_key(server, &uuid);

    let (decision, saved, terms_version) = {
        let auth = AuthStore::load().await.ok()?;
        let in_cooldown = auth_runtime().is_in_cooldown(&key, Instant::now());
        let saved = auth.sessions.get(&key).cloned();
        let decision = decide_session(saved.as_ref(), now_secs(), in_cooldown);
        let terms_version = auth.terms.get(server).cloned();
        (decision, saved, terms_version)
    };

    match decision {
        SessionDecision::Valid => {
            let saved = saved?;
            return Some(Authed {
                server: server.to_string(),
                token: saved.token,
                uuid: saved.user.uuid,
            });
        }
        SessionDecision::Missing | SessionDecision::ExpiredInCooldown => return None,
        SessionDecision::Expired => {}
    }

    let gen_before = auth_runtime().logout_gen(&key);
    let attempt = tokio::time::timeout_at(
        deadline,
        perform_login_for_account(server, &account_id, terms_version.as_deref()),
    )
    .await;

    match attempt {
        Ok(Ok((resolved_uuid, outcome))) => {
            if plain_uuid(&resolved_uuid) != plain_uuid(&uuid) {
                return None;
            }
            let saved_ok = {
                let _store_guard = auth_store_lock().lock().await;
                if auth_runtime().logout_gen(&key) != gen_before {
                    false
                } else if let Ok(mut auth) = AuthStore::load().await {
                    if auth.sessions.contains_key(&key) {
                        auth.sessions.insert(
                            key.clone(),
                            StoredSession {
                                token: outcome.token.clone(),
                                expires_at: outcome.expires_at,
                                user: outcome.user.clone(),
                            },
                        );
                        let wrote = auth.save().await.is_ok();
                        if wrote {
                            auth_runtime().clear_cooldown(&key);
                        }
                        wrote
                    } else {
                        false
                    }
                } else {
                    false
                }
            };
            if !saved_ok {
                return None;
            }
            // 若期間切換了帳號，不可把舊帳號的權杖套到新帳號上。
            let latest_accounts = AccountStore::load().await.ok()?;
            if latest_accounts.selected.as_deref() != Some(account_id.as_str()) {
                return None;
            }
            Some(Authed {
                server: server.to_string(),
                token: outcome.token,
                uuid: outcome.user.uuid,
            })
        }
        Ok(Err(login_err)) => {
            match login_err.kind {
                FailureKind::Definitive => {
                    let _ = forget_session(server, &uuid).await;
                    auth_runtime().clear_cooldown(&key);
                }
                FailureKind::Transient => {
                    auth_runtime().set_cooldown(&key, Instant::now());
                }
            }
            None
        }
        Err(_) => {
            auth_runtime().set_cooldown(&key, Instant::now());
            None
        }
    }
}

async fn try_authed(server: &str) -> CmdResult<Option<Authed>> {
    let (_, token_and_uuid, decision) = current_session_state(server).await?;
    match decision {
        SessionDecision::Valid => Ok(token_and_uuid.map(|(token, uuid)| Authed {
            server: server.to_string(),
            token,
            uuid,
        })),
        SessionDecision::Expired => Ok(silent_renew_selected(server).await),
        SessionDecision::Missing | SessionDecision::ExpiredInCooldown => Ok(None),
    }
}

async fn authed() -> CmdResult<Authed> {
    let server = server_url()?;
    try_authed(&server).await?.ok_or_else(not_signed_in)
}

async fn error_from(response: reqwest::Response) -> CmdError {
    parse_server_failure(response).await.0
}

async fn send(request: reqwest::RequestBuilder) -> CmdResult<reqwest::Response> {
    let response = request.send().await?;
    if response.status().is_success() {
        Ok(response)
    } else {
        Err(error_from(response).await)
    }
}

async fn send_json<T: serde::de::DeserializeOwned>(
    request: reqwest::RequestBuilder,
) -> CmdResult<T> {
    Ok(send(request).await?.json().await?)
}

async fn send_authed(
    mut build: impl FnMut(&Authed) -> CmdResult<reqwest::RequestBuilder>,
) -> CmdResult<reqwest::Response> {
    let auth = authed().await?;
    match send(build(&auth)?.bearer_auth(&auth.token)).await {
        Err(err) if err.kind == "blueprintAuth" => {
            let _ = mark_session_expired(&auth.server, &auth.uuid, &auth.token).await;
            if let Some(renewed) = silent_renew_selected(&auth.server).await {
                if renewed.token != auth.token {
                    let retry = send(build(&renewed)?.bearer_auth(&renewed.token)).await;
                    if let Err(retry_err) = &retry {
                        if retry_err.kind == "blueprintAuth" {
                            // 第二次仍 401，不再重試避免死循環。
                            let _ = mark_session_expired(
                                &renewed.server,
                                &renewed.uuid,
                                &renewed.token,
                            )
                            .await;
                            auth_runtime()
                                .set_cooldown(&session_key(&renewed.server, &renewed.uuid), Instant::now());
                        }
                    }
                    return retry;
                }
            }
            Err(err)
        }
        other => other,
    }
}

async fn authed_json<T: serde::de::DeserializeOwned>(
    build: impl FnMut(&Authed) -> CmdResult<reqwest::RequestBuilder>,
) -> CmdResult<T> {
    Ok(send_authed(build).await?.json().await?)
}

async fn send_maybe_authed(
    server: &str,
    build: impl Fn() -> reqwest::RequestBuilder,
) -> CmdResult<reqwest::Response> {
    if let Ok(Some(auth)) = try_authed(server).await {
        match send(build().bearer_auth(&auth.token)).await {
            Err(err) if err.kind == "blueprintAuth" => {
                let _ = mark_session_expired(&auth.server, &auth.uuid, &auth.token).await;
                if let Some(renewed) = silent_renew_selected(&auth.server).await {
                    if renewed.token != auth.token {
                        match send(build().bearer_auth(&renewed.token)).await {
                            Err(err2) if err2.kind == "blueprintAuth" => {
                                let _ = mark_session_expired(
                                    &renewed.server,
                                    &renewed.uuid,
                                    &renewed.token,
                                )
                                .await;
                                auth_runtime().set_cooldown(
                                    &session_key(&renewed.server, &renewed.uuid),
                                    Instant::now(),
                                );
                            }
                            other => return other,
                        }
                    }
                }
            }
            other => return other,
        }
    }
    send(build()).await
}

fn camel_keys(value: serde_json::Value) -> serde_json::Value {
    use serde_json::Value;
    match value {
        Value::Object(map) => Value::Object(
            map.into_iter()
                .map(|(key, value)| (to_camel(&key), camel_keys(value)))
                .collect(),
        ),
        Value::Array(items) => Value::Array(items.into_iter().map(camel_keys).collect()),
        other => other,
    }
}

fn to_camel(key: &str) -> String {
    let mut out = String::with_capacity(key.len());
    let mut upper = false;
    for c in key.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

async fn camel_json(response: reqwest::Response) -> CmdResult<serde_json::Value> {
    Ok(camel_keys(response.json().await?))
}

fn check_id(id: &str) -> CmdResult<&str> {
    let ok = !id.is_empty() && id.chars().all(|c| c.is_ascii_hexdigit() || c == '-');
    if !ok {
        return Err(CmdError::launcher_code("invalid_id", &[("id", &id)]));
    }
    Ok(id)
}

fn blueprint_url(server: &str, id: &str) -> CmdResult<String> {
    Ok(format!("{}/blueprints/{}", server, check_id(id)?))
}

#[tauri::command]
pub async fn blueprint_session() -> CmdResult<BlueprintSession> {
    let server = server_url()?;
    let (session, _, decision) = current_session_state(&server).await?;
    if decision == SessionDecision::Expired {
        let _ = silent_renew_selected(&server).await;
        return Ok(current_session_state(&server).await?.0);
    }
    Ok(session)
}

#[tauri::command]
pub async fn blueprint_terms() -> CmdResult<Option<BlueprintTerms>> {
    let server = server_url()?;
    let response = http().get(format!("{}/terms", server)).send().await?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    if !response.status().is_success() {
        return Err(error_from(response).await);
    }
    let terms: TermsResponse = response.json().await?;
    let auth = AuthStore::load().await?;
    Ok(Some(BlueprintTerms {
        accepted: auth.terms.get(&server) == Some(&terms.version),
        version: terms.version,
        content: terms.content,
    }))
}

#[tauri::command]
pub async fn blueprint_login(terms_version: Option<String>) -> CmdResult<BlueprintSession> {
    let server = server_url()?;
    let _login_guard = blueprint_login_lock().lock().await;

    let store = AccountStore::load().await?;
    let account = store
        .selected
        .as_deref()
        .and_then(|id| store.accounts.iter().find(|a| a.id == id))
        .ok_or_else(|| CmdError::coded("noAccount", "no_account", &[]))?;
    if account.kind != AccountKind::Microsoft {
        return Err(CmdError::coded(
            "blueprintAuth",
            "blueprint_offline_account",
            &[],
        ));
    }
    let account_id = account.id.clone();
    let initial_uuid = account.uuid.clone();
    let initial_key = session_key(&server, &initial_uuid);
    // 主動登入忽略冷卻限制。
    auth_runtime().clear_cooldown(&initial_key);
    let gen_before = auth_runtime().logout_gen(&initial_key);

    let terms_version = match terms_version {
        Some(version) => Some(version),
        None => AuthStore::load().await?.terms.get(&server).cloned(),
    };

    let (uuid, outcome) = perform_login_for_account(&server, &account_id, terms_version.as_deref())
        .await
        .map_err(|e| e.error)?;

    let key = session_key(&server, &uuid);
    {
        let _store_guard = auth_store_lock().lock().await;
        if auth_runtime().logout_gen(&initial_key) == gen_before {
            let mut auth = AuthStore::load().await?;
            if let Some(version) = terms_version {
                auth.terms.insert(server.clone(), version);
            }
            auth.sessions.insert(
                key.clone(),
                StoredSession {
                    expires_at: outcome.expires_at,
                    token: outcome.token,
                    user: outcome.user,
                },
            );
            auth.save().await?;
            auth_runtime().clear_cooldown(&key);
        }
    }

    Ok(current_session_state(&server).await?.0)
}

#[tauri::command]
pub async fn blueprint_logout() -> CmdResult<BlueprintSession> {
    let server = server_url()?;
    let store = AccountStore::load().await?;
    if let Some(account) = store
        .selected
        .as_deref()
        .and_then(|id| store.accounts.iter().find(|a| a.id == id))
    {
        if account.kind == AccountKind::Microsoft && !account.uuid.is_empty() {
            let key = session_key(&server, &account.uuid);
            auth_runtime().record_logout(&key);
            forget_session(&server, &account.uuid).await?;
        }
    }
    Ok(current_session_state(&server).await?.0)
}

#[tauri::command]
pub async fn blueprint_tags() -> CmdResult<Vec<Tag>> {
    let server = server_url()?;
    send_json(http().get(format!("{}/tags", server))).await
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct BlueprintQuery {
    pub q: String,
    pub owner: Option<String>,
    /// 只列出這個群組的藍圖。
    pub group: Option<String>,
    /// new | updated | downloads | views | likes | favorites
    pub sort: Option<String>,
    pub tags: Vec<String>,
    pub version: Option<String>,
    pub page: u32,
    pub per_page: u32,
}

impl Default for BlueprintQuery {
    fn default() -> Self {
        Self {
            q: String::new(),
            owner: None,
            group: None,
            sort: None,
            tags: Vec::new(),
            version: None,
            page: 1,
            per_page: 24,
        }
    }
}

#[tauri::command]
pub async fn blueprint_search(query: BlueprintQuery) -> CmdResult<BlueprintList> {
    let server = server_url()?;
    let mut params: Vec<(&str, String)> = vec![
        ("page", query.page.max(1).to_string()),
        ("per_page", query.per_page.clamp(1, 100).to_string()),
    ];
    let q = query.q.trim();
    if !q.is_empty() {
        params.push(("q", q.to_string()));
    }
    if let Some(owner) = query
        .owner
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        params.push(("owner", owner.to_string()));
    }
    if !query.tags.is_empty() {
        params.push(("tags", query.tags.join(",")));
    }
    if let Some(version) = query
        .version
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        params.push(("version", version.to_string()));
    }
    if let Some(group) = query.group.as_deref().filter(|s| !s.is_empty()) {
        params.push(("group", check_id(group)?.to_string()));
    }
    if let Some(sort) = query.sort.as_deref().filter(|s| !s.is_empty()) {
        params.push(("sort", sort.to_string()));
    }

    let url = format!("{}/blueprints", server);
    Ok(send_maybe_authed(&server, || http().get(&url).query(&params))
        .await?
        .json()
        .await?)
}

#[tauri::command]
pub async fn blueprint_get(id: String) -> CmdResult<Blueprint> {
    let server = server_url()?;
    let url = blueprint_url(&server, &id)?;
    Ok(send_maybe_authed(&server, || http().get(&url))
        .await?
        .json()
        .await?)
}

#[tauri::command]
pub async fn blueprint_view(id: String) -> CmdResult<()> {
    let server = server_url()?;
    let url = format!("{}/view", blueprint_url(&server, &id)?);
    send_maybe_authed(&server, || {
        http().post(&url).header(reqwest::header::CONTENT_LENGTH, 0)
    })
    .await?;
    Ok(())
}

#[tauri::command]
pub async fn blueprint_react(id: String, kind: String, on: bool) -> CmdResult<serde_json::Value> {
    if kind != "like" && kind != "favorite" {
        return Err(CmdError::launcher_code(
            "unsupported_action",
            &[("kind", &kind)],
        ));
    }
    check_id(&id)?;
    let response = send_authed(|auth| {
        let url = format!("{}/{}", blueprint_url(&auth.server, &id)?, kind);
        Ok(if on {
            http().put(url).header(reqwest::header::CONTENT_LENGTH, 0)
        } else {
            http().delete(url)
        })
    })
    .await?;
    camel_json(response).await
}

#[tauri::command]
pub async fn blueprint_materials(id: String) -> CmdResult<serde_json::Value> {
    let url = format!("{}/materials", blueprint_url(&server_url()?, &id)?);
    camel_json(send(http().get(url)).await?).await
}

#[tauri::command]
pub async fn blueprint_activity(
    kind: String,
    page: u32,
    per_page: u32,
) -> CmdResult<serde_json::Value> {
    if !matches!(kind.as_str(), "likes" | "favorites" | "views" | "downloads") {
        return Err(CmdError::launcher_code(
            "unsupported_record",
            &[("kind", &kind)],
        ));
    }
    let page = page.max(1);
    let per_page = per_page.clamp(1, 100);
    let response = send_authed(|auth| {
        Ok(http()
            .get(format!("{}/users/me/{}", auth.server, kind))
            .query(&[("page", page), ("per_page", per_page)]))
    })
    .await?;
    camel_json(response).await
}

#[tauri::command]
pub async fn blueprint_profile(uuid: Option<String>) -> CmdResult<serde_json::Value> {
    match uuid {
        Some(uuid) => {
            let url = format!("{}/users/{}", server_url()?, check_id(&uuid)?);
            camel_json(send(http().get(url)).await?).await
        }
        None => {
            let response =
                send_authed(|auth| Ok(http().get(format!("{}/users/me", auth.server)))).await?;
            camel_json(response).await
        }
    }
}

#[tauri::command]
pub async fn blueprint_update_bio(bio: String) -> CmdResult<serde_json::Value> {
    let body = serde_json::json!({ "bio": bio });
    let response = send_authed(|auth| {
        Ok(http()
            .patch(format!("{}/users/me", auth.server))
            .json(&body))
    })
    .await?;
    camel_json(response).await
}

#[tauri::command]
pub async fn group_kinds() -> CmdResult<Vec<Tag>> {
    send_json(http().get(format!("{}/group-kinds", server_url()?))).await
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct GroupQuery {
    pub q: String,
    pub kind: Option<String>,
    pub member: Option<String>,
    pub sort: Option<String>,
    pub page: u32,
    pub per_page: u32,
}

#[tauri::command]
pub async fn group_list(query: GroupQuery) -> CmdResult<serde_json::Value> {
    let server = server_url()?;
    let mut params: Vec<(&str, String)> = vec![
        ("page", query.page.max(1).to_string()),
        ("per_page", query.per_page.clamp(1, 100).to_string()),
    ];
    let q = query.q.trim();
    if !q.is_empty() {
        params.push(("q", q.to_string()));
    }
    for (key, value) in [("kind", &query.kind), ("sort", &query.sort)] {
        if let Some(value) = value.as_deref().filter(|s| !s.is_empty()) {
            params.push((key, value.to_string()));
        }
    }
    if let Some(member) = query.member.as_deref().filter(|s| !s.is_empty()) {
        params.push(("member", check_id(member)?.to_string()));
    }
    let url = format!("{}/groups", server);
    camel_json(send_maybe_authed(&server, || http().get(&url).query(&params)).await?).await
}

fn group_url(server: &str, id: &str) -> CmdResult<String> {
    Ok(format!("{}/groups/{}", server, check_id(id)?))
}

#[tauri::command]
pub async fn group_get(id: String) -> CmdResult<serde_json::Value> {
    let server = server_url()?;
    let url = group_url(&server, &id)?;
    camel_json(send_maybe_authed(&server, || http().get(&url)).await?).await
}

#[tauri::command]
pub async fn group_members(id: String, page: u32) -> CmdResult<serde_json::Value> {
    let url = format!("{}/members", group_url(&server_url()?, &id)?);
    let request = http()
        .get(url)
        .query(&[("page", page.max(1)), ("per_page", 100)]);
    camel_json(send(request).await?).await
}

#[tauri::command]
pub async fn group_join(id: String) -> CmdResult<serde_json::Value> {
    check_id(&id)?;
    let response = send_authed(|auth| {
        let url = format!("{}/join", group_url(&auth.server, &id)?);
        Ok(http().post(url).header(reqwest::header::CONTENT_LENGTH, 0))
    })
    .await?;
    camel_json(response).await
}

#[tauri::command]
pub async fn group_leave(id: String) -> CmdResult<()> {
    check_id(&id)?;
    send_authed(|auth| {
        let url = format!(
            "{}/members/{}",
            group_url(&auth.server, &id)?,
            check_id(&auth.uuid)?
        );
        Ok(http().delete(url))
    })
    .await?;
    Ok(())
}

#[tauri::command]
pub async fn group_my_invites() -> CmdResult<serde_json::Value> {
    let response = send_authed(|auth| {
        Ok(http()
            .get(format!("{}/users/me/invites", auth.server))
            .query(&[("per_page", 100)]))
    })
    .await?;
    camel_json(response).await
}

#[tauri::command]
pub async fn group_invite_respond(id: String, accept: bool) -> CmdResult<serde_json::Value> {
    check_id(&id)?;
    let action = if accept { "accept" } else { "decline" };
    let response = send_authed(|auth| {
        let url = format!("{}/invites/{}/{}", auth.server, check_id(&id)?, action);
        Ok(http().post(url).header(reqwest::header::CONTENT_LENGTH, 0))
    })
    .await?;
    if response.status() == reqwest::StatusCode::NO_CONTENT {
        return Ok(serde_json::Value::Null);
    }
    camel_json(response).await
}

#[tauri::command]
pub async fn notification_list(page: u32, unread: bool) -> CmdResult<serde_json::Value> {
    let mut params = vec![
        ("page", page.max(1).to_string()),
        ("per_page", "30".to_string()),
    ];
    if unread {
        params.push(("unread", "true".to_string()));
    }
    let response = send_authed(|auth| {
        Ok(http()
            .get(format!("{}/notifications", auth.server))
            .query(&params))
    })
    .await?;
    camel_json(response).await
}

#[tauri::command]
pub async fn notification_unread_count() -> CmdResult<u64> {
    let server = server_url()?;
    if try_authed(&server).await?.is_none() {
        return Ok(0);
    }
    let response = match send_authed(|auth| {
        Ok(http().get(format!("{}/notifications/unread-count", auth.server)))
    })
    .await
    {
        Ok(resp) => resp,
        Err(err) if err.code.as_deref() == Some("blueprint_not_signed_in") => return Ok(0),
        Err(err) => return Err(err),
    };
    let body: serde_json::Value = response.json().await?;
    Ok(body.get("unread").and_then(|v| v.as_u64()).unwrap_or(0))
}

#[tauri::command]
pub async fn notification_read(id: Option<String>) -> CmdResult<()> {
    if let Some(id) = &id {
        check_id(id)?;
    }
    send_authed(|auth| {
        let url = match &id {
            Some(id) => format!("{}/notifications/{}/read", auth.server, check_id(id)?),
            None => format!("{}/notifications/read-all", auth.server),
        };
        Ok(http().post(url).header(reqwest::header::CONTENT_LENGTH, 0))
    })
    .await?;
    Ok(())
}

#[tauri::command]
pub async fn notification_delete(id: String) -> CmdResult<()> {
    check_id(&id)?;
    send_authed(|auth| {
        let url = format!("{}/notifications/{}", auth.server, check_id(&id)?);
        Ok(http().delete(url))
    })
    .await?;
    Ok(())
}

fn sha256_hex(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn extension_of(blueprint: &Blueprint) -> &'static str {
    if blueprint.format == "schem" {
        "schem"
    } else {
        "litematic"
    }
}

async fn fetch_file(blueprint: &Blueprint) -> CmdResult<Vec<u8>> {
    let sha = blueprint.file.sha256.to_ascii_lowercase();
    let cached = cache_dir()?.join(format!("{}.{}", sha, extension_of(blueprint)));
    if let Ok(bytes) = tokio::fs::read(&cached).await {
        if sha256_hex(&bytes) == sha {
            return Ok(bytes);
        }
    }

    let server = server_url()?;
    let url = format!("{}/download", blueprint_url(&server, &blueprint.id)?);
    // 登入時帶 token，下載會記到自己的下載紀錄。
    let bytes = send_maybe_authed(&server, || http().get(&url))
        .await?
        .bytes()
        .await?
        .to_vec();
    if sha256_hex(&bytes) != sha {
        return Err(CmdError::coded(
            "checksumMismatch",
            "blueprint_sha_mismatch",
            &[("name", &blueprint.file.name)],
        ));
    }

    if let Some(parent) = cached.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    tokio::fs::write(&cached, &bytes).await?;
    Ok(bytes)
}

pub fn safe_file_name(name: &str, fallback: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_start_matches('.').to_string();
    if cleaned.is_empty() {
        fallback.to_string()
    } else {
        cleaned
    }
}

async fn free_path(dir: &Path, file_name: &str) -> PathBuf {
    let candidate = dir.join(file_name);
    if !candidate.exists() {
        return candidate;
    }
    let (stem, ext) = match file_name.rsplit_once('.') {
        Some((stem, ext)) => (stem.to_string(), format!(".{}", ext)),
        None => (file_name.to_string(), String::new()),
    };
    (2..)
        .map(|n| dir.join(format!("{} ({}){}", stem, n, ext)))
        .find(|p| !p.exists())
        .unwrap_or(candidate)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstalledBlueprint {
    pub file_name: String,
    pub path: String,
    pub existed: bool,
}

#[tauri::command]
pub async fn blueprint_install(
    base_dir: String,
    instance_name: String,
    id: String,
) -> CmdResult<InstalledBlueprint> {
    let blueprint = blueprint_get(id).await?;
    let bytes = fetch_file(&blueprint).await?;

    let dir = minecraft_dir(Path::new(&base_dir), &instance_name)?.join("schematics");
    tokio::fs::create_dir_all(&dir).await?;

    let fallback = format!("{}.{}", blueprint.id, extension_of(&blueprint));
    let file_name = safe_file_name(&blueprint.file.name, &fallback);

    let same = dir.join(&file_name);
    if let Ok(existing) = tokio::fs::read(&same).await {
        if sha256_hex(&existing) == blueprint.file.sha256.to_ascii_lowercase() {
            return Ok(InstalledBlueprint {
                file_name,
                path: path_string(&same),
                existed: true,
            });
        }
    }

    let target = free_path(&dir, &file_name).await;
    tokio::fs::write(&target, &bytes).await?;
    Ok(InstalledBlueprint {
        file_name: target
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or(file_name),
        path: path_string(&target),
        existed: false,
    })
}

#[tauri::command]
pub async fn blueprint_save_as(id: String, target_path: String) -> CmdResult<String> {
    let blueprint = blueprint_get(id).await?;
    let bytes = fetch_file(&blueprint).await?;
    tokio::fs::write(&target_path, &bytes).await?;
    Ok(target_path)
}

#[tauri::command]
pub async fn blueprint_preview(id: String, format: String) -> CmdResult<String> {
    if format != "litematic" {
        return Err(CmdError::launcher_code("preview_litematic_only", &[]));
    }
    let server = server_url()?;
    let url = format!("{}/preview", blueprint_url(&server, &id)?);
    let bytes = send(http().get(url)).await?.bytes().await?;
    Ok(base64::engine::general_purpose::STANDARD.encode(bytes))
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadRequest {
    pub path: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub mc_version_min: String,
    #[serde(default)]
    pub mc_version_max: String,
}

fn file_part(path: &Path, bytes: Vec<u8>, mime: &str) -> CmdResult<reqwest::multipart::Part> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| "file".to_string());
    Ok(reqwest::multipart::Part::bytes(bytes)
        .file_name(name)
        .mime_str(mime)?)
}

#[tauri::command]
pub async fn blueprint_upload(request: UploadRequest) -> CmdResult<Blueprint> {
    let path = PathBuf::from(&request.path);
    let lower = request.path.to_ascii_lowercase();
    if !lower.ends_with(".litematic") && !lower.ends_with(".schem") {
        return Err(CmdError::launcher_code("upload_format_only", &[]));
    }
    let bytes = tokio::fs::read(&path).await?;

    // multipart Form 無法 clone，每次送出（含 401 重試）都重新組裝。
    authed_json(|auth| {
        let mut form = reqwest::multipart::Form::new().part(
            "file",
            file_part(&path, bytes.clone(), "application/octet-stream")?,
        );
        for (key, value) in [
            ("name", &request.name),
            ("description", &request.description),
            ("mc_version_min", &request.mc_version_min),
            ("mc_version_max", &request.mc_version_max),
        ] {
            let value = value.trim();
            if !value.is_empty() {
                form = form.text(key, value.to_string());
            }
        }
        for tag in &request.tags {
            form = form.text("tags", tag.clone());
        }
        Ok(http()
            .post(format!("{}/blueprints", auth.server))
            .multipart(form))
    })
    .await
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all(serialize = "snake_case", deserialize = "camelCase"))]
pub struct BlueprintPatch {
    pub name: String,
    pub description: String,
    pub tags: Vec<String>,
    pub mc_version_min: String,
    pub mc_version_max: String,
}

#[tauri::command]
pub async fn blueprint_update(id: String, patch: BlueprintPatch) -> CmdResult<Blueprint> {
    check_id(&id)?;
    authed_json(|auth| Ok(http().patch(blueprint_url(&auth.server, &id)?).json(&patch))).await
}

#[tauri::command]
pub async fn blueprint_delete(id: String) -> CmdResult<()> {
    check_id(&id)?;
    send_authed(|auth| Ok(http().delete(blueprint_url(&auth.server, &id)?))).await?;
    Ok(())
}

#[tauri::command]
pub async fn blueprint_rerender(id: String) -> CmdResult<Blueprint> {
    check_id(&id)?;
    authed_json(|auth| {
        let url = format!("{}/rerender", blueprint_url(&auth.server, &id)?);
        Ok(http().post(url).header(reqwest::header::CONTENT_LENGTH, 0))
    })
    .await
}

fn blueprint_image_mime(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some("image/webp"),
        _ => None,
    }
}

fn file_display_name(path: &Path) -> String {
    path.file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or_else(|| path.display().to_string())
}

fn validate_blueprint_image(path: &Path, bytes: &[u8]) -> CmdResult<&'static str> {
    let name = file_display_name(path);
    if bytes.len() > MAX_IMAGE_BYTES {
        let mb = format!("{:.1}", bytes.len() as f64 / (1024.0 * 1024.0));
        return Err(CmdError::launcher_code(
            "blueprint_image_too_large",
            &[("name", &name), ("size", &mb)],
        ));
    }
    blueprint_image_mime(bytes)
        .ok_or_else(|| CmdError::launcher_code("image_format_only", &[("value", &name)]))
}

/// 讀取並驗證藍圖截圖（10 MB 以內、依內容檢查 PNG/JPEG/WebP），回傳 data URL 供縮圖預覽。
#[tauri::command]
pub async fn blueprint_read_image(path: String) -> CmdResult<String> {
    let file_path = PathBuf::from(&path);
    let meta = tokio::fs::metadata(&file_path).await?;
    if meta.len() > MAX_IMAGE_BYTES as u64 {
        let name = file_display_name(&file_path);
        let mb = format!("{:.1}", meta.len() as f64 / (1024.0 * 1024.0));
        return Err(CmdError::launcher_code(
            "blueprint_image_too_large",
            &[("name", &name), ("size", &mb)],
        ));
    }
    let bytes = tokio::fs::read(&file_path).await?;
    let mime = validate_blueprint_image(&file_path, &bytes)?;
    Ok(format!(
        "data:{};base64,{}",
        mime,
        base64::engine::general_purpose::STANDARD.encode(&bytes)
    ))
}

#[tauri::command]
pub async fn blueprint_add_images(id: String, paths: Vec<String>) -> CmdResult<Blueprint> {
    check_id(&id)?;
    if paths.is_empty() {
        return blueprint_get(id).await;
    }

    let mut files: Vec<(PathBuf, &'static str, Vec<u8>)> = Vec::with_capacity(paths.len());
    for raw in &paths {
        let path = PathBuf::from(raw);
        let meta = tokio::fs::metadata(&path).await?;
        if meta.len() > MAX_IMAGE_BYTES as u64 {
            let name = file_display_name(&path);
            let mb = format!("{:.1}", meta.len() as f64 / (1024.0 * 1024.0));
            return Err(CmdError::launcher_code(
                "blueprint_image_too_large",
                &[("name", &name), ("size", &mb)],
            ));
        }
        let bytes = tokio::fs::read(&path).await?;
        let mime = validate_blueprint_image(&path, &bytes)?;
        files.push((path, mime, bytes));
    }

    authed_json(|auth| {
        let mut form = reqwest::multipart::Form::new();
        for (path, mime, bytes) in &files {
            form = form.part("image", file_part(path, bytes.clone(), mime)?);
        }
        let url = format!("{}/images", blueprint_url(&auth.server, &id)?);
        Ok(http().post(url).multipart(form))
    })
    .await
}

#[tauri::command]
pub async fn blueprint_delete_image(id: String, image_id: String) -> CmdResult<Blueprint> {
    check_id(&id)?;
    check_id(&image_id)?;
    authed_json(|auth| {
        let url = format!(
            "{}/images/{}",
            blueprint_url(&auth.server, &id)?,
            check_id(&image_id)?
        );
        Ok(http().delete(url))
    })
    .await
}

#[tauri::command]
pub async fn blueprint_set_cover(id: String, image_id: Option<String>) -> CmdResult<Blueprint> {
    check_id(&id)?;
    let body = serde_json::json!({ "image_id": image_id });
    authed_json(|auth| {
        let url = format!("{}/cover", blueprint_url(&auth.server, &id)?);
        Ok(http().put(url).json(&body))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_rejects_path_tricks() {
        assert!(check_id("0b6f6a1e-2c2f-4a57-9b7e-3f7c1d2a9e10").is_ok());
        for bad in ["", "../users/me", "abc/def", "x?y=1", "%2e%2e"] {
            assert!(check_id(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn file_names_stay_in_folder() {
        assert_eq!(safe_file_name("農場.litematic", "x"), "農場.litematic");
        assert_eq!(
            safe_file_name("../../evil.litematic", "x"),
            "_.._evil.litematic"
        );
        assert_eq!(safe_file_name("a\\b:c.schem", "x"), "a_b_c.schem");
        assert_eq!(safe_file_name("  ", "fallback"), "fallback");
        assert_eq!(safe_file_name(".hidden", "x"), "hidden");
    }

    #[test]
    fn reads_jwt_exp() {
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"sub":"abc","exp":1893456000}"#);
        assert_eq!(jwt_exp(&format!("h.{payload}.s")), 1893456000);
        assert_eq!(jwt_exp("not-a-jwt"), 0);
    }

    #[test]
    fn session_key_ignores_uuid_format() {
        assert_eq!(
            session_key("http://x", "0B6F6A1E-2C2F-4A57-9B7E-3F7C1D2A9E10"),
            session_key("http://x", "0b6f6a1e2c2f4a579b7e3f7c1d2a9e10")
        );
    }

    #[test]
    fn auth_store_round_trips() {
        let user: User = serde_json::from_value(serde_json::json!({
            "uuid": "u", "username": "Steve", "created_at": "2026-01-01T00:00:00Z"
        }))
        .unwrap();
        let mut store = AuthStore::default();
        store.sessions.insert(
            "k".into(),
            StoredSession {
                token: "t".into(),
                expires_at: 1,
                user,
            },
        );
        let json = serde_json::to_string(&store).unwrap();
        let back: AuthStore = serde_json::from_str(&json).unwrap();
        assert_eq!(back.sessions["k"].user.created_at, "2026-01-01T00:00:00Z");
    }

    #[test]
    fn parses_blueprint_from_server() {
        let json = r#"{
            "id": "0b6f6a1e-2c2f-4a57-9b7e-3f7c1d2a9e10",
            "owner": { "uuid": "u", "username": "Steve" },
            "name": "甘蔗機", "description": "", "format": "litematic",
            "tags": ["farm"], "mc_versions": { "min": "1.20", "max": null },
            "data_version": 3465, "size": [3, 4, 5], "total_blocks": 42,
            "file": { "name": "a.litematic", "size": 10, "sha256": "ab" },
            "cover": { "url": null, "source": null, "image_id": null },
            "render": { "status": "pending", "url": null, "error": null, "mc_version": null },
            "images": [], "download_count": 7,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        }"#;
        let bp: Blueprint = serde_json::from_str(json).unwrap();
        let out = serde_json::to_value(&bp).unwrap();
        assert_eq!(out["mcVersions"]["min"], "1.20");
        assert_eq!(out["downloadCount"], 7);
        assert_eq!(out["render"]["mcVersion"], serde_json::Value::Null);
        assert_eq!(out["cover"]["imageId"], serde_json::Value::Null);
    }

    #[test]
    fn new_endpoints_come_back_in_camel_case() {
        let value = camel_keys(serde_json::json!({
            "viewer_invite": { "id": "x" },
            "items": [{ "invite_id": "a", "group": { "avatar_url": null } }],
            "links": [{ "type": "discord", "url": "u" }]
        }));
        assert_eq!(value["viewerInvite"]["id"], "x");
        assert_eq!(value["items"][0]["inviteId"], "a");
        assert!(value["items"][0]["group"].get("avatarUrl").is_some());
        assert_eq!(value["links"][0]["type"], "discord");
    }

    #[test]
    fn older_servers_without_counts_still_parse() {
        let json = r#"{
            "id": "x", "owner": { "uuid": "u", "username": "Steve" },
            "name": "n", "description": "", "format": "litematic", "tags": [],
            "mc_versions": { "min": null, "max": null }, "data_version": null,
            "size": null, "total_blocks": null,
            "file": { "name": "a.litematic", "size": 1, "sha256": "ab" },
            "cover": { "url": null, "source": null, "image_id": null },
            "render": { "status": "done", "url": null, "error": null, "mc_version": null },
            "images": [], "download_count": 0,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z"
        }"#;
        let bp: Blueprint = serde_json::from_str(json).unwrap();
        let out = serde_json::to_value(&bp).unwrap();
        assert_eq!(out["likeCount"], 0);
        assert_eq!(out["viewer"], serde_json::Value::Null);
    }

    #[test]
    fn patch_goes_out_as_snake_case() {
        let patch: BlueprintPatch = serde_json::from_value(serde_json::json!({
            "name": "n", "description": "", "tags": [], "mcVersionMin": "1.20", "mcVersionMax": ""
        }))
        .unwrap();
        let out = serde_json::to_value(&patch).unwrap();
        assert_eq!(out["mc_version_min"], "1.20");
        assert_eq!(out["mc_version_max"], "");
    }

    fn sample_session(expires_at: u64) -> StoredSession {
        StoredSession {
            token: "jwt".into(),
            expires_at,
            user: User {
                uuid: "0b6f6a1e-2c2f-4a57-9b7e-3f7c1d2a9e10".into(),
                username: "Steve".into(),
                created_at: "2026-01-01T00:00:00Z".into(),
            },
        }
    }

    #[test]
    fn session_decisions_distinguish_missing_expired_valid_and_cooldown() {
        let now = 10_000;
        // 沒有紀錄（含主動登出後）不可自動重登
        assert_eq!(decide_session(None, now, false), SessionDecision::Missing);
        assert_eq!(decide_session(None, now, true), SessionDecision::Missing);

        // 有效 JWT 或無期限（0）直接使用
        let valid = sample_session(now + 120);
        assert_eq!(
            decide_session(Some(&valid), now, false),
            SessionDecision::Valid
        );
        let no_exp = sample_session(0);
        assert_eq!(
            decide_session(Some(&no_exp), now, false),
            SessionDecision::Valid
        );

        // 已過期或被 401 標記為 1 -> 依冷卻決定是否嘗試靜默重登
        let expired = sample_session(now + 30);
        assert_eq!(
            decide_session(Some(&expired), now, false),
            SessionDecision::Expired
        );
        assert_eq!(
            decide_session(Some(&expired), now, true),
            SessionDecision::ExpiredInCooldown
        );
        let marked = sample_session(1);
        assert_eq!(
            decide_session(Some(&marked), now, false),
            SessionDecision::Expired
        );
    }

    #[test]
    fn runtime_cooldown_and_logout_generation() {
        let mut rt = AuthRuntime::default();
        let key = "http://local|abc";
        let t0 = Instant::now();

        assert!(!rt.is_in_cooldown(key, t0));
        rt.set_cooldown(key, t0);
        assert!(rt.is_in_cooldown(key, t0));
        assert!(rt.is_in_cooldown(key, t0 + Duration::from_secs(59)));
        assert!(!rt.is_in_cooldown(key, t0 + Duration::from_secs(60)));

        // 主動登入清除冷卻
        rt.set_cooldown(key, t0);
        rt.clear_cooldown(key);
        assert!(!rt.is_in_cooldown(key, t0));

        // 登出遞增世代並清除冷卻
        rt.set_cooldown(key, t0);
        let before = rt.logout_gen(key);
        rt.record_logout(key);
        assert_eq!(rt.logout_gen(key), before + 1);
        assert!(!rt.is_in_cooldown(key, t0));
    }

    #[test]
    fn classifies_blueprint_login_failures() {
        assert_eq!(
            classify_account_error(&CmdError::coded("authError", "login_expired", &[])),
            FailureKind::Definitive
        );
        assert_eq!(
            classify_account_error(&CmdError::coded("network", "lib_network", &[])),
            FailureKind::Transient
        );

        assert_eq!(
            classify_mojang_status(reqwest::StatusCode::UNAUTHORIZED),
            FailureKind::Definitive
        );
        assert_eq!(
            classify_mojang_status(reqwest::StatusCode::FORBIDDEN),
            FailureKind::Definitive
        );
        assert_eq!(
            classify_mojang_status(reqwest::StatusCode::TOO_MANY_REQUESTS),
            FailureKind::Transient
        );
        assert_eq!(
            classify_mojang_status(reqwest::StatusCode::SERVICE_UNAVAILABLE),
            FailureKind::Transient
        );

        assert_eq!(
            classify_server_error(reqwest::StatusCode::FORBIDDEN, Some("terms_required")),
            FailureKind::Definitive
        );
        assert_eq!(
            classify_server_error(reqwest::StatusCode::TOO_MANY_REQUESTS, None),
            FailureKind::Transient
        );
        assert_eq!(
            classify_server_error(reqwest::StatusCode::INTERNAL_SERVER_ERROR, None),
            FailureKind::Transient
        );
    }

    #[test]
    fn validates_blueprint_image_content_and_size() {
        let png = [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00];
        let jpg = [0xFF, 0xD8, 0xFF, 0xE0];
        let webp = b"RIFF\x00\x00\x00\x00WEBP";
        let gif = b"GIF89a\x00\x00";

        assert_eq!(
            validate_blueprint_image(Path::new("a.png"), &png).unwrap(),
            "image/png"
        );
        assert_eq!(
            validate_blueprint_image(Path::new("a.jpg"), &jpg).unwrap(),
            "image/jpeg"
        );
        assert_eq!(
            validate_blueprint_image(Path::new("a.webp"), webp).unwrap(),
            "image/webp"
        );

        // 假副檔名（內容其實是 GIF）必須依內容拒絕並帶上檔名
        let bad = validate_blueprint_image(Path::new("fake.png"), gif).unwrap_err();
        assert_eq!(bad.code.as_deref(), Some("image_format_only"));
        assert_eq!(bad.params.get("value").map(String::as_str), Some("fake.png"));

        // 超過 10 MB 必須拒絕並帶上檔名
        let mut huge = vec![0u8; MAX_IMAGE_BYTES + 1];
        huge[..png.len()].copy_from_slice(&png);
        let too_big = validate_blueprint_image(Path::new("huge.png"), &huge).unwrap_err();
        assert_eq!(too_big.code.as_deref(), Some("blueprint_image_too_large"));
        assert_eq!(
            too_big.params.get("name").map(String::as_str),
            Some("huge.png")
        );
    }

    async fn spawn_mock_http(
        responses: Vec<(u16, &'static str, String)>,
    ) -> (String, tokio::task::JoinHandle<()>) {
        use tokio::io::{AsyncReadExt, AsyncWriteExt};
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = listener.local_addr().unwrap();
        let handle = tokio::spawn(async move {
            for (status, reason, body) in responses {
                let Ok((mut stream, _)) = listener.accept().await else {
                    break;
                };
                let mut buf = [0u8; 4096];
                let _ = stream.read(&mut buf).await;
                let resp = format!(
                    "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                let _ = stream.write_all(resp.as_bytes()).await;
                let _ = stream.shutdown().await;
            }
        });
        (format!("http://{addr}"), handle)
    }

    #[tokio::test]
    async fn blueprint_login_http_handles_success_terms_and_mojang_statuses() {
        // 1. 正常登入流程
        let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD
            .encode(br#"{"sub":"u","exp":1893456000}"#);
        let jwt = format!("h.{payload}.s");
        let (bp_url, bp_task) = spawn_mock_http(vec![
            (200, "OK", r#"{"server_id":"srv-1"}"#.into()),
            (
                200,
                "OK",
                serde_json::json!({
                    "token": jwt,
                    "user": { "uuid": "u-1", "username": "Steve", "created_at": "2026-01-01T00:00:00Z" }
                })
                .to_string(),
            ),
        ])
        .await;
        let (mojang_url, mojang_task) = spawn_mock_http(vec![(204, "No Content", String::new())]).await;

        let ok = perform_blueprint_login_http(
            &bp_url,
            &mojang_url,
            "Steve",
            "tok",
            "0b6f6a1e-2c2f-4a57-9b7e-3f7c1d2a9e10",
            Some("v1"),
        )
        .await
        .unwrap();
        assert_eq!(ok.expires_at, 1893456000);
        assert_eq!(ok.user.username, "Steve");
        let _ = bp_task.await;
        let _ = mojang_task.await;

        // 2. terms_required -> 不可恢復（Definitive）
        let (bp_url, bp_task) = spawn_mock_http(vec![
            (200, "OK", r#"{"server_id":"srv-2"}"#.into()),
            (
                403,
                "Forbidden",
                r#"{"error":"terms_required","message":"請同意條款"}"#.into(),
            ),
        ])
        .await;
        let (mojang_url, mojang_task) = spawn_mock_http(vec![(204, "No Content", String::new())]).await;

        let err = perform_blueprint_login_http(&bp_url, &mojang_url, "Steve", "tok", "u-1", None)
            .await
            .err()
            .unwrap();
        assert_eq!(err.kind, FailureKind::Definitive);
        assert_eq!(err.error.kind, "blueprintTerms");
        let _ = bp_task.await;
        let _ = mojang_task.await;

        // 3. Mojang 503 -> 暫時性失敗（Transient），保留 session 並冷卻
        let (bp_url, bp_task) = spawn_mock_http(vec![(200, "OK", r#"{"server_id":"srv-3"}"#.into())]).await;
        let (mojang_url, mojang_task) =
            spawn_mock_http(vec![(503, "Service Unavailable", String::new())]).await;

        let err = perform_blueprint_login_http(&bp_url, &mojang_url, "Steve", "tok", "u-1", None)
            .await
            .err()
            .unwrap();
        assert_eq!(err.kind, FailureKind::Transient);
        let _ = bp_task.await;
        let _ = mojang_task.await;
    }
}
