use std::sync::OnceLock;

use hexomc_lib::{HexoError, MicrosoftAuth};
use serde::{Deserialize, Serialize};
use tokio::sync::Mutex;

use super::{now_secs, read_json, store_file, write_json};
use crate::error::{CmdError, CmdResult};

const FILE: &str = "accounts.json";

const REFRESH_MARGIN: u64 = 120;
const MS_REFRESH_PREFIX: &str = "Microsoft token refresh failed (";

static REFRESH_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn refresh_lock() -> &'static Mutex<()> {
    REFRESH_LOCK.get_or_init(|| Mutex::new(()))
}

fn login_expired_error(player_name: &str) -> CmdError {
    CmdError::coded("authError", "login_expired", &[("name", &player_name)])
}

/// 判斷 Microsoft refresh 失敗是否為不可恢復的拒絕（`invalid_grant`／`interaction_required`）。
/// 網路錯誤、429、5xx 與 Xbox／Minecraft 服務錯誤不可設為需重新登入。
pub(crate) fn is_definitive_refresh_rejection(err: &HexoError) -> bool {
    match err {
        HexoError::AuthError(msg) => is_definitive_refresh_rejection_message(msg),
        _ => false,
    }
}

fn is_definitive_refresh_rejection_message(msg: &str) -> bool {
    let Some(rest) = msg.strip_prefix(MS_REFRESH_PREFIX) else {
        return false;
    };
    let Some((status_part, detail)) = rest.split_once("): ") else {
        return false;
    };
    let status: u16 = status_part
        .split_whitespace()
        .next()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    if status != 400 && status != 401 {
        return false;
    }
    let lower = detail.to_ascii_lowercase();
    const MARKERS: &[&str] = &[
        "invalid_grant",
        "interaction_required",
        "aadsts70000",
        "aadsts70008",
        "aadsts50173",
        "aadsts50076",
        "aadsts50079",
        "aadsts65001",
        "aadsts50058",
        "aadsts53003",
        "aadsts50158",
        "the refresh token has expired",
        "the provided grant has expired",
        "refresh token is invalid",
        "grant is invalid",
        "due to it being revoked",
    ];
    MARKERS.iter().any(|marker| lower.contains(marker))
}

/// 打包時用 `NOLAUNCHER_MS_CLIENT_ID` 帶進來的 Azure 應用程式 (client) ID。
/// hexomc-lib 0.1.5 起不再內建，登入流程要自己給一組。
const MS_CLIENT_ID: Option<&str> = option_env!("NOLAUNCHER_MS_CLIENT_ID");

pub fn ms_auth() -> CmdResult<MicrosoftAuth> {
    let client_id = MS_CLIENT_ID.unwrap_or_default().trim();
    if client_id.is_empty() {
        return Err(CmdError::coded("authError", "no_ms_client_id", &[]));
    }
    Ok(MicrosoftAuth::new(client_id)?)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum AccountKind {
    Microsoft,
    Offline,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredAccount {
    pub id: String,
    pub kind: AccountKind,
    pub player_name: String,
    #[serde(default)]
    pub uuid: String,
    #[serde(default)]
    pub access_token: String,
    #[serde(default)]
    pub refresh_token: String,
    #[serde(default)]
    pub xuid: String,
    #[serde(default)]
    pub expires_at: u64,
    #[serde(default)]
    pub needs_relogin: bool,
}

impl StoredAccount {
    fn expired_at(&self, now: u64) -> bool {
        self.kind == AccountKind::Microsoft && self.expires_at <= now + REFRESH_MARGIN
    }

    fn expired(&self) -> bool {
        self.expired_at(now_secs())
    }

    fn needs_relogin_at(&self, now: u64) -> bool {
        self.kind == AccountKind::Microsoft
            && ((self.refresh_token.is_empty() && self.expired_at(now)) || self.needs_relogin)
    }

    fn view_at(&self, selected: Option<&str>, now: u64) -> AccountView {
        AccountView {
            id: self.id.clone(),
            kind: self.kind,
            player_name: self.player_name.clone(),
            uuid: self.uuid.clone(),
            expires_at: self.expires_at,
            expired: self.expired_at(now),
            needs_relogin: self.needs_relogin_at(now),
            selected: selected == Some(self.id.as_str()),
        }
    }

    fn view(&self, selected: Option<&str>) -> AccountView {
        self.view_at(selected, now_secs())
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountView {
    pub id: String,
    pub kind: AccountKind,
    pub player_name: String,
    pub uuid: String,
    pub expires_at: u64,
    pub expired: bool,
    pub needs_relogin: bool,
    pub selected: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AccountStore {
    pub accounts: Vec<StoredAccount>,
    pub selected: Option<String>,
}

impl AccountStore {
    pub async fn load() -> CmdResult<Self> {
        Ok(read_json(&store_file(FILE)?).await?.unwrap_or_default())
    }

    pub async fn save(&self) -> CmdResult<()> {
        write_json(&store_file(FILE)?, self).await
    }

    pub fn views(&self) -> Vec<AccountView> {
        let selected = self.selected.as_deref();
        self.accounts.iter().map(|a| a.view(selected)).collect()
    }

    fn upsert(&mut self, account: StoredAccount) {
        let id = account.id.clone();
        match self.accounts.iter_mut().find(|a| a.id == id) {
            Some(slot) => *slot = account,
            None => self.accounts.push(account),
        }
        self.selected = Some(id);
    }

    /// 只更新既有帳號槽位，不更動 `selected`，帳號期間被移除時也不補回。
    fn update_existing(&mut self, account_id: &str, updated: StoredAccount) -> bool {
        if let Some(slot) = self.accounts.iter_mut().find(|a| a.id == account_id) {
            *slot = updated;
            true
        } else {
            false
        }
    }

    /// 只在帳號仍在且 refresh token 未被重新登入替換時標記需重新登入。
    fn mark_needs_relogin(&mut self, account_id: &str, attempted_refresh_token: &str) -> bool {
        if let Some(slot) = self.accounts.iter_mut().find(|a| a.id == account_id) {
            if slot.refresh_token == attempted_refresh_token && !slot.needs_relogin {
                slot.needs_relogin = true;
                return true;
            }
        }
        false
    }

    fn take_selected(&self, id: Option<&str>) -> Option<&StoredAccount> {
        let id = id.or(self.selected.as_deref())?;
        self.accounts.iter().find(|a| a.id == id)
    }
}

pub struct ResolvedAccount {
    pub player_name: String,
    pub access_token: Option<String>,
    pub uuid: Option<String>,
    pub xuid: Option<String>,
}

async fn refresh_microsoft_account(
    account_id: &str,
    force: bool,
) -> CmdResult<(StoredAccount, Vec<AccountView>)> {
    let _guard = refresh_lock().lock().await;
    let store = AccountStore::load().await?;
    let account = store
        .accounts
        .iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| CmdError::launcher_code("account_not_found", &[("id", &account_id)]))?
        .clone();

    if account.kind == AccountKind::Offline {
        return Err(CmdError::launcher_code("offline_no_refresh", &[]));
    }
    if !force {
        if account.needs_relogin {
            return Err(login_expired_error(&account.player_name));
        }
        // 等鎖期間其他呼叫可能已更新好權杖，直接沿用。
        if !account.expired() {
            return Ok((account, store.views()));
        }
    }
    if account.refresh_token.is_empty() {
        return if force {
            Err(CmdError::coded("authError", "no_refresh_token", &[]))
        } else {
            Err(login_expired_error(&account.player_name))
        };
    }

    match ms_auth()?.refresh_token(&account.refresh_token).await {
        Ok(refreshed) => {
            let updated = from_auth(refreshed);
            let mut latest = AccountStore::load().await?;
            if latest.update_existing(account_id, updated.clone()) {
                latest.save().await?;
            }
            Ok((updated, latest.views()))
        }
        Err(err) => {
            if is_definitive_refresh_rejection(&err) {
                let mut latest = AccountStore::load().await?;
                if latest.mark_needs_relogin(account_id, &account.refresh_token) {
                    let _ = latest.save().await;
                }
                return Err(login_expired_error(&account.player_name));
            }
            Err(err.into())
        }
    }
}

pub async fn resolve(account_id: Option<&str>) -> CmdResult<ResolvedAccount> {
    let store = AccountStore::load().await?;

    let account = store
        .take_selected(account_id)
        .ok_or_else(|| CmdError::coded("noAccount", "no_account", &[]))?
        .clone();

    if account.kind == AccountKind::Offline {
        return Ok(ResolvedAccount {
            player_name: account.player_name,
            access_token: None,
            uuid: None,
            xuid: None,
        });
    }

    let account = if account.needs_relogin {
        return Err(login_expired_error(&account.player_name));
    } else if account.expired() {
        refresh_microsoft_account(&account.id, false).await?.0
    } else {
        account
    };

    Ok(ResolvedAccount {
        player_name: account.player_name,
        access_token: Some(account.access_token),
        uuid: Some(account.uuid),
        xuid: Some(account.xuid),
    })
}

pub fn from_auth(auth: hexomc_lib::AuthResult) -> StoredAccount {
    StoredAccount {
        id: format!("msa:{}", auth.uuid),
        kind: AccountKind::Microsoft,
        player_name: auth.player_name,
        uuid: auth.uuid,
        access_token: auth.access_token,
        refresh_token: auth.refresh_token,
        xuid: auth.xuid,
        expires_at: auth.expires_at,
        needs_relogin: false,
    }
}

pub async fn store_account(account: StoredAccount) -> CmdResult<Vec<AccountView>> {
    let mut store = AccountStore::load().await?;
    store.upsert(account);
    store.save().await?;
    Ok(store.views())
}

#[tauri::command]
pub async fn list_accounts() -> CmdResult<Vec<AccountView>> {
    Ok(AccountStore::load().await?.views())
}

#[tauri::command]
pub async fn add_offline_account(player_name: String) -> CmdResult<Vec<AccountView>> {
    let name = player_name.trim().to_string();
    if name.is_empty() {
        return Err(CmdError::launcher_code("player_name_empty", &[]));
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') || name.len() > 16 {
        return Err(CmdError::launcher_code("offline_name_rules", &[]));
    }

    store_account(StoredAccount {
        id: format!("offline:{}", name.to_lowercase()),
        kind: AccountKind::Offline,
        player_name: name,
        uuid: String::new(),
        access_token: String::new(),
        refresh_token: String::new(),
        xuid: String::new(),
        expires_at: 0,
        needs_relogin: false,
    })
    .await
}

#[tauri::command]
pub async fn remove_account(account_id: String) -> CmdResult<Vec<AccountView>> {
    let mut store = AccountStore::load().await?;
    store.accounts.retain(|a| a.id != account_id);
    if store.selected.as_deref() == Some(account_id.as_str()) {
        store.selected = store.accounts.first().map(|a| a.id.clone());
    }
    store.save().await?;
    Ok(store.views())
}

#[tauri::command]
pub async fn select_account(account_id: String) -> CmdResult<Vec<AccountView>> {
    let mut store = AccountStore::load().await?;
    if !store.accounts.iter().any(|a| a.id == account_id) {
        return Err(CmdError::launcher_code(
            "account_not_found",
            &[("id", &account_id)],
        ));
    }
    store.selected = Some(account_id);
    store.save().await?;
    Ok(store.views())
}

#[tauri::command]
pub async fn refresh_account(account_id: String) -> CmdResult<Vec<AccountView>> {
    Ok(refresh_microsoft_account(&account_id, true).await?.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms_account(expires_at: u64, refresh_token: &str, needs_relogin: bool) -> StoredAccount {
        StoredAccount {
            id: "msa:uuid-1".into(),
            kind: AccountKind::Microsoft,
            player_name: "Steve".into(),
            uuid: "uuid-1".into(),
            access_token: "tok".into(),
            refresh_token: refresh_token.into(),
            xuid: "xuid".into(),
            expires_at,
            needs_relogin,
        }
    }

    #[test]
    fn needs_relogin_view_logic() {
        let now = 10_000;
        // access token 過期但有 refresh token -> 僅 expired，不需要重新登入
        let expired_with_refresh = ms_account(now - 1, "rt", false).view_at(Some("msa:uuid-1"), now);
        assert!(expired_with_refresh.expired);
        assert!(!expired_with_refresh.needs_relogin);
        assert!(expired_with_refresh.selected);

        // 沒有 refresh token 且未過期 -> 不需要重新登入
        let valid_no_refresh = ms_account(now + 1000, "", false).view_at(None, now);
        assert!(!valid_no_refresh.expired);
        assert!(!valid_no_refresh.needs_relogin);

        // 沒有 refresh token 且已過期 -> 需要重新登入
        let expired_no_refresh = ms_account(now - 1, "", false).view_at(None, now);
        assert!(expired_no_refresh.expired);
        assert!(expired_no_refresh.needs_relogin);

        // 明確標記 needs_relogin -> 即使未過期也回報需要重新登入
        let flagged = ms_account(now + 1000, "rt", true).view_at(None, now);
        assert!(!flagged.expired);
        assert!(flagged.needs_relogin);

        // 離線帳號永遠不標記過期或需重新登入
        let offline = StoredAccount {
            id: "offline:alex".into(),
            kind: AccountKind::Offline,
            player_name: "Alex".into(),
            uuid: String::new(),
            access_token: String::new(),
            refresh_token: String::new(),
            xuid: String::new(),
            expires_at: 0,
            needs_relogin: true,
        }
        .view_at(None, now);
        assert!(!offline.expired);
        assert!(!offline.needs_relogin);
    }

    #[test]
    fn deserializes_old_accounts_json_without_needs_relogin() {
        let legacy = r#"{
            "accounts": [{
                "id": "msa:abc",
                "kind": "microsoft",
                "playerName": "Steve",
                "uuid": "abc",
                "accessToken": "at",
                "refreshToken": "rt",
                "xuid": "123",
                "expiresAt": 123456
            }],
            "selected": "msa:abc"
        }"#;
        let store: AccountStore = serde_json::from_str(legacy).unwrap();
        assert_eq!(store.accounts.len(), 1);
        assert!(!store.accounts[0].needs_relogin);
    }

    #[test]
    fn classifies_definitive_vs_transient_refresh_errors() {
        let definitive = [
            "Microsoft token refresh failed (400 Bad Request): invalid_grant",
            "Microsoft token refresh failed (400 Bad Request): interaction_required",
            "Microsoft token refresh failed (400 Bad Request): AADSTS700082: The refresh token has expired due to inactivity.",
            "Microsoft token refresh failed (400 Bad Request): AADSTS50173: The provided grant has expired due to it being revoked.",
            "Microsoft token refresh failed (401 Unauthorized): invalid_grant",
        ];
        for msg in definitive {
            assert!(
                is_definitive_refresh_rejection(&HexoError::AuthError(msg.into())),
                "expected definitive: {msg}"
            );
        }

        let non_definitive = [
            HexoError::AuthError("Microsoft token refresh failed (500 Internal Server Error): server_error".into()),
            HexoError::AuthError("Microsoft token refresh failed (503 Service Unavailable): invalid_grant".into()),
            HexoError::AuthError("Microsoft token refresh failed (429 Too Many Requests): too many requests".into()),
            HexoError::AuthError("Microsoft token refresh failed (400 Bad Request): invalid_client".into()),
            HexoError::AuthError("Xbox Live authentication failed (400 Bad Request): invalid_grant".into()),
            HexoError::AuthError("XSTS authorization failed (401 Unauthorized): 2148916233".into()),
            HexoError::AuthError("Minecraft authentication failed (500 Internal Server Error): upstream".into()),
            HexoError::Io(std::io::Error::new(std::io::ErrorKind::TimedOut, "timeout")),
        ];
        for err in non_definitive {
            assert!(
                !is_definitive_refresh_rejection(&err),
                "expected non-definitive: {err}"
            );
        }
    }

    #[test]
    fn refresh_store_update_preserves_selection_and_removals() {
        let mut store = AccountStore {
            accounts: vec![
                ms_account(100, "old-rt", true),
                StoredAccount {
                    id: "offline:alex".into(),
                    kind: AccountKind::Offline,
                    player_name: "Alex".into(),
                    uuid: String::new(),
                    access_token: String::new(),
                    refresh_token: String::new(),
                    xuid: String::new(),
                    expires_at: 0,
                    needs_relogin: false,
                },
            ],
            selected: Some("offline:alex".into()),
        };

        // 更新帳號不改變目前選取的帳號，且清除 needs_relogin
        let renewed = ms_account(9999, "new-rt", false);
        assert!(store.update_existing("msa:uuid-1", renewed));
        assert_eq!(store.selected.as_deref(), Some("offline:alex"));
        assert!(!store.accounts[0].needs_relogin);
        assert_eq!(store.accounts[0].refresh_token, "new-rt");

        // 帳號若在期間被移除，不可重新加回
        assert!(!store.update_existing("msa:removed", ms_account(9999, "rt", false)));
        assert_eq!(store.accounts.len(), 2);

        // 若 refresh_token 已被重新登入換成新的，舊的失敗不可回寫 needs_relogin
        assert!(!store.mark_needs_relogin("msa:uuid-1", "old-rt"));
        assert!(!store.accounts[0].needs_relogin);
        assert!(store.mark_needs_relogin("msa:uuid-1", "new-rt"));
        assert!(store.accounts[0].needs_relogin);
    }
}
