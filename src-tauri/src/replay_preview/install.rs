use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hexomc_lib::{
    dir_size, download_file, download_java_with_progress, install_with_loader, sha256_file,
    Browser, DownloadTask, FabricInstaller, InstanceConfig, ModLoader, Platform, ProgressFn,
    ProjectKind, VersionFilter,
};

use super::fsutil::{fs_error, retry_on_denied};
use super::spec::{
    bridge_download_url, bridge_override_path, IrisSpec, ModSpec, PreviewSpec,
    PREVIEW_INSTANCE_GROUP,
};
use crate::commands::java::{invalidate_java_scan, resolve_instance_java};
use crate::commands::{instance_dir, minecraft_dir, validate_file_name, LoaderKind};
use crate::error::{CmdError, CmdResult};
use crate::store::instance_meta::InstanceMeta;
use crate::store::launcher::LauncherConfig;
use crate::store::now_secs;

const BRIDGE_JAR_PREFIX: &str = "mc-replay-client-bridge-";
const FABRIC_API_JAR_PREFIX: &str = "fabric-api-";
const SODIUM_JAR_PREFIX: &str = "sodium-fabric-";

fn is_bridge_jar_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with(BRIDGE_JAR_PREFIX) && lower.ends_with(".jar")
}

/// Lists every `mc-replay-client-bridge-*.jar` in `mods_dir`.
fn bridge_jars_in(mods_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(mods_dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| is_bridge_jar_name(&e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

/// Reads the Fabric Loader version recorded in an instance's `instance_config.json` (the
/// `net.fabricmc:fabric-loader:<version>` library entry). `None` when missing or unreadable.
fn installed_loader_version(instance_dir: &Path) -> Option<String> {
    let raw = std::fs::read_to_string(InstanceConfig::save_path(instance_dir)).ok()?;
    let json: serde_json::Value = serde_json::from_str(&raw).ok()?;
    json.get("lib_list")?
        .as_array()?
        .iter()
        .filter_map(|lib| lib.get("name")?.as_str())
        .find_map(|name| name.strip_prefix("net.fabricmc:fabric-loader:"))
        .map(str::to_string)
}

/// Returns true when `spec` has a healthy Minecraft + Fabric install matching the spec's
/// pinned Fabric Loader, and the mods dir holds a bridge jar (any version), the pinned Fabric
/// API and Sodium jars, and the primary mod. The bridge jar's content is not checked here; see
/// [`ensure_bridge_current`]. A changed loader, Fabric API, or Sodium pin makes this false so
/// the install flow runs again and updates the instance in place.
pub fn is_spec_installed(base_dir: &Path, spec: &PreviewSpec) -> bool {
    let Ok(dir) = instance_dir(base_dir, spec.id) else {
        return false;
    };
    if !InstanceConfig::save_path(&dir).is_file() {
        return false;
    }
    if installed_loader_version(&dir).as_deref() != Some(spec.fabric_loader) {
        return false;
    }
    let Ok(mc_dir) = minecraft_dir(base_dir, spec.id) else {
        return false;
    };
    let mods_dir = mc_dir.join("mods");
    if bridge_jars_in(&mods_dir).is_empty() {
        return false;
    }
    if !mods_dir.join(spec.fabric_api_jar).is_file() {
        return false;
    }
    if !mods_dir.join(spec.sodium_jar).is_file() {
        return false;
    }
    // Primary mod + Fabric API + Sodium (any non-bridge jars) must be present alongside it.
    let other_jars = std::fs::read_dir(&mods_dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| {
                    let name = e.file_name().to_string_lossy().to_ascii_lowercase();
                    name.ends_with(".jar") && !is_bridge_jar_name(&name)
                })
                .count()
        })
        .unwrap_or(0);
    other_jars >= 3
}

/// Deletes every `<prefix>*.jar` in `mods_dir` other than the pinned `keep` file, so a
/// changed pin replaces the old jar instead of leaving two versions side by side.
fn remove_stale_mod_jars(mods_dir: &Path, prefix: &str, keep: &str, label: &str) -> CmdResult<()> {
    let Ok(entries) = std::fs::read_dir(mods_dir) else {
        return Ok(());
    };
    let prefix = prefix.to_ascii_lowercase();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if lower.starts_with(&prefix) && lower.ends_with(".jar") && name != keep {
            let path = entry.path();
            retry_on_denied(|| std::fs::remove_file(&path))
                .map_err(|e| fs_error(&format!("移除舊版 {label}"), &path, &e))?;
        }
    }
    Ok(())
}

fn local_bridge_jar(spec: &PreviewSpec) -> Option<PathBuf> {
    let debug = cfg!(debug_assertions);
    let dir = debug
        .then(|| std::env::var_os("HEXO_REPLAY_BRIDGE_DIR"))
        .flatten()
        .map(PathBuf::from);
    bridge_override_path(spec, debug, dir.as_deref())
}

/// True unless the mods dir holds only the bridge jar with the expected name and contents.
fn bridge_is_outdated_in(mods_dir: &Path, spec: &PreviewSpec, local: Option<&Path>) -> bool {
    let jars = bridge_jars_in(mods_dir);
    if jars.len() != 1 || jars[0].file_name() != Some(std::ffi::OsStr::new(spec.bridge_jar)) {
        return true;
    }
    let Ok(installed_hash) = sha256_file(&jars[0]) else {
        return true;
    };
    match local {
        Some(path) => sha256_file(path).map_or(true, |hash| hash != installed_hash),
        None => !installed_hash.eq_ignore_ascii_case(spec.bridge_sha256),
    }
}

/// True when the installed bridge differs from the configured local jar or release pin.
pub fn is_bridge_outdated(base_dir: &Path, spec: &PreviewSpec) -> bool {
    match minecraft_dir(base_dir, spec.id) {
        Ok(mc_dir) => bridge_is_outdated_in(
            &mc_dir.join("mods"),
            spec,
            local_bridge_jar(spec).as_deref(),
        ),
        Err(_) => false,
    }
}

/// Path-based core of [`ensure_bridge_current`]. Returns `Ok(true)` when the jar was replaced.
/// Must only be called while the instance's Java process is not running.
fn ensure_bridge_in_dir(mods_dir: &Path, source: &Path, spec: &PreviewSpec) -> CmdResult<bool> {
    if !bridge_is_outdated_in(mods_dir, spec, None) {
        return Ok(false);
    }
    std::fs::create_dir_all(mods_dir).map_err(|e| fs_error("建立 mods 目錄", mods_dir, &e))?;
    for old in bridge_jars_in(mods_dir) {
        retry_on_denied(|| std::fs::remove_file(&old))
            .map_err(|e| fs_error("移除舊版預覽橋接模組", &old, &e))?;
    }
    let dst = mods_dir.join(spec.bridge_jar);
    retry_on_denied(|| std::fs::copy(source, &dst).map(|_| ()))
        .map_err(|e| fs_error("複製預覽橋接模組", &dst, &e))?;
    let copied_hash = sha256_file(&dst)?;
    if !copied_hash.eq_ignore_ascii_case(spec.bridge_sha256) {
        let _ = std::fs::remove_file(&dst);
        return Err(CmdError::launcher(format!(
            "複製後的預覽橋接模組 {} 雜湊驗證失敗",
            spec.bridge_jar
        )));
    }
    Ok(true)
}

fn ensure_local_bridge_in_dir(
    mods_dir: &Path,
    source: &Path,
    spec: &PreviewSpec,
) -> CmdResult<bool> {
    if !bridge_is_outdated_in(mods_dir, spec, Some(source)) {
        return Ok(false);
    }
    std::fs::create_dir_all(mods_dir).map_err(|e| fs_error("建立 mods 目錄", mods_dir, &e))?;
    let dst = mods_dir.join(spec.bridge_jar);
    let staged = mods_dir.join(format!(".bridge-{}.tmp", uuid::Uuid::new_v4()));
    // Stage the copy before replacing the installed jar so a failed copy leaves it intact.
    let result = retry_on_denied(|| std::fs::copy(source, &staged))
        .map_err(|e| fs_error("複製本機橋接模組", source, &e))
        .and_then(|_| {
            retry_on_denied(|| std::fs::rename(&staged, &dst))
                .map_err(|e| fs_error("替換本機橋接模組", &dst, &e))
        });
    if result.is_err() {
        let _ = std::fs::remove_file(&staged);
    }
    result?;
    for old in bridge_jars_in(mods_dir)
        .into_iter()
        .filter(|old| old != &dst)
    {
        retry_on_denied(|| std::fs::remove_file(&old))
            .map_err(|e| fs_error("移除舊橋接模組", &old, &e))?;
    }
    eprintln!(
        "Using HEXO_REPLAY_BRIDGE_DIR for {}: {}",
        spec.id,
        source.display()
    );
    Ok(true)
}

/// Brings the instance's bridge jar up to date (removing any old-named
/// bridge jars) without touching the rest of the install. Call right before launch, after any
/// previous preview process has been stopped.
pub async fn ensure_bridge_current(base_dir: &Path, spec: &PreviewSpec) -> CmdResult<bool> {
    let mods_dir = minecraft_dir(base_dir, spec.id)?.join("mods");
    if let Some(local) = local_bridge_jar(spec) {
        return ensure_local_bridge_in_dir(&mods_dir, &local, spec);
    }
    if !bridge_is_outdated_in(&mods_dir, spec, None) {
        return Ok(false);
    }
    let cached = fetch_bridge_jar(base_dir, spec).await?;
    ensure_bridge_in_dir(&mods_dir, &cached, spec)
}

/// Returns total disk usage of a managed preview instance directory (excluding shared assets/libraries).
pub fn installed_disk_size(base_dir: &Path, spec: &PreviewSpec) -> u64 {
    let Ok(dir) = instance_dir(base_dir, spec.id) else {
        return 0;
    };
    if !dir.is_dir() {
        return 0;
    }
    dir_size(&dir)
}

/// Cache path for a downloaded bridge jar under `<base_dir>/cache/replay-bridge/<filename>`.
pub fn bridge_cache_path(base_dir: &Path, spec: &PreviewSpec) -> PathBuf {
    base_dir
        .join("cache")
        .join("replay-bridge")
        .join(spec.bridge_jar)
}

async fn fetch_bridge_jar_with<F, Fut>(
    base_dir: &Path,
    spec: &PreviewSpec,
    downloader: F,
) -> CmdResult<PathBuf>
where
    F: FnOnce(String, PathBuf, String) -> Fut,
    Fut: std::future::Future<Output = CmdResult<()>>,
{
    let cache_path = bridge_cache_path(base_dir, spec);
    if cache_path.is_file() {
        if let Ok(hash) = sha256_file(&cache_path) {
            if hash.eq_ignore_ascii_case(spec.bridge_sha256) {
                return Ok(cache_path);
            }
        }
    }

    let cache_dir = cache_path.parent().ok_or_else(|| {
        CmdError::launcher(format!("無效的預覽橋接快取路徑：{}", cache_path.display()))
    })?;
    tokio::fs::create_dir_all(cache_dir)
        .await
        .map_err(|e| fs_error("建立預覽橋接快取目錄", cache_dir, &e))?;

    let tmp_path = cache_dir.join(format!(".{}.tmp-{}", spec.bridge_jar, uuid::Uuid::new_v4()));
    let url = bridge_download_url(spec.bridge_jar);
    if let Err(err) = downloader(url, tmp_path.clone(), spec.bridge_sha256.to_string()).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err);
    }

    let actual = match sha256_file(&tmp_path) {
        Ok(hash) => hash,
        Err(err) => {
            let _ = tokio::fs::remove_file(&tmp_path).await;
            return Err(err.into());
        }
    };
    if !actual.eq_ignore_ascii_case(spec.bridge_sha256) {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(CmdError::launcher(format!(
            "下載的預覽橋接模組 {} 雜湊驗證失敗（預期 {}，實際 {}）",
            spec.bridge_jar, spec.bridge_sha256, actual
        )));
    }

    let cache_for_rename = cache_path.clone();
    let tmp_for_rename = tmp_path.clone();
    let rename_res = tokio::task::spawn_blocking(move || {
        if cache_for_rename.exists() {
            retry_on_denied(|| std::fs::remove_file(&cache_for_rename))
                .map_err(|e| fs_error("移除損毀的預覽橋接快取", &cache_for_rename, &e))?;
        }
        retry_on_denied(|| std::fs::rename(&tmp_for_rename, &cache_for_rename))
            .map_err(|e| fs_error("寫入預覽橋接快取", &cache_for_rename, &e))
    })
    .await
    .map_err(|e| CmdError::launcher(format!("寫入預覽橋接快取失敗：{e}")))?;
    if let Err(err) = rename_res {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(err);
    }

    Ok(cache_path)
}

/// Ensures the pinned bridge jar for `spec` is present in `<base_dir>/cache/replay-bridge/`
/// with a verified SHA-256, downloading it from GitHub Releases if missing or corrupted.
pub async fn fetch_bridge_jar(base_dir: &Path, spec: &PreviewSpec) -> CmdResult<PathBuf> {
    fetch_bridge_jar_with(base_dir, spec, |url, tmp, sha256| async move {
        let task = DownloadTask {
            url,
            path: tmp,
            sha1: None,
            sha256: Some(sha256),
        };
        download_file(&task).await.map_err(|e| {
            CmdError::launcher(format!(
                "下載預覽橋接模組 {} 失敗：{}",
                spec.bridge_jar, e
            ))
        })
    })
    .await
}

/// Installs a managed hidden replay preview instance:
/// 1. Ensures compatible Java runtime is present (reusing existing or downloading via hexomc-lib).
/// 2. Installs Minecraft + Fabric Loader into `<base_dir>/instance/<spec.id>`, sharing
///    `<base_dir>/{assets,libraries,java}` with normal instances.
/// 3. Downloads the primary replay mod (pinned Modrinth version) and all required dependencies
///    (plus `spec.extra_mods` such as Fabric API and Sodium) with SHA-1 verification.
/// 4. Downloads (or reuses cached) pinned bridge jar (verified by SHA-256) and installs it into `<mc_dir>/mods`.
/// 5. Saves `InstanceMeta` with `group = "__replay_preview__"`.
pub async fn install_preview_instance(
    base_dir: &Path,
    spec: &'static PreviewSpec,
    on_progress: Arc<dyn Fn(usize, usize, &str) + Send + Sync>,
) -> CmdResult<()> {
    let dir = instance_dir(base_dir, spec.id)?;
    let mc_dir = minecraft_dir(base_dir, spec.id)?;
    let mods_dir = mc_dir.join("mods");
    tokio::fs::create_dir_all(&mods_dir).await?;

    // 1. Write InstanceMeta under the managed preview group.
    let mut meta = InstanceMeta::load(&dir, spec.id).await?;
    meta.name = spec.display_name();
    meta.group = PREVIEW_INSTANCE_GROUP.to_string();
    meta.mc_version = spec.mc_version.to_string();
    meta.loader = LoaderKind::Fabric;
    meta.loader_version = spec.fabric_loader.to_string();
    if meta.created_at == 0 {
        meta.created_at = now_secs();
    }
    meta.save(&dir).await?;

    // 2. Ensure required Java version is available.
    let launcher = LauncherConfig::load().await?;
    if resolve_instance_java(spec.java_version, "", &launcher.java.path)
        .await?
        .is_none()
    {
        on_progress(0, 100, &format!("正在下載 Java {}…", spec.java_version));
        let cb = Arc::clone(&on_progress);
        let java_progress: ProgressFn = Arc::new(move |done, total, msg| {
            cb(done, total, msg);
        });
        download_java_with_progress(spec.java_version, base_dir, java_progress).await?;
        invalidate_java_scan();
    }

    // 3. Install Minecraft + Fabric Loader via launcher's shared hexomc_lib installer.
    on_progress(
        0,
        100,
        &format!(
            "正在安裝 Minecraft {} + Fabric {}…",
            spec.mc_version, spec.fabric_loader
        ),
    );
    let installer = FabricInstaller::new(spec.fabric_loader);
    let cb = Arc::clone(&on_progress);
    let mc_progress: ProgressFn = Arc::new(move |done, total, msg| {
        cb(done, total, msg);
    });
    install_with_loader(spec.mc_version, spec.id, base_dir, &installer, mc_progress).await?;

    // 4. Resolve and download Modrinth mods + required dependencies.
    on_progress(0, 100, "正在解析預覽模組與相依套件…");
    let browser = Browser::new();
    let mut downloaded_files: HashSet<String> = HashSet::new();

    install_mod_spec(
        &browser,
        &spec.primary_mod,
        spec.mc_version,
        &mods_dir,
        &mut downloaded_files,
        &on_progress,
    )
    .await?;

    remove_stale_mod_jars(&mods_dir, FABRIC_API_JAR_PREFIX, spec.fabric_api_jar, "Fabric API")?;
    remove_stale_mod_jars(&mods_dir, SODIUM_JAR_PREFIX, spec.sodium_jar, "Sodium")?;
    for extra in spec.extra_mods {
        install_mod_spec(
            &browser,
            extra,
            spec.mc_version,
            &mods_dir,
            &mut downloaded_files,
            &on_progress,
        )
        .await?;
    }

    if !mods_dir.join(spec.fabric_api_jar).is_file() {
        return Err(CmdError::launcher(format!(
            "下載後找不到固定版本的 Fabric API：{}",
            mods_dir.join(spec.fabric_api_jar).display()
        )));
    }
    if !mods_dir.join(spec.sodium_jar).is_file() {
        return Err(CmdError::launcher(format!(
            "下載後找不到固定版本的 Sodium：{}",
            mods_dir.join(spec.sodium_jar).display()
        )));
    }

    // 5. Install the local debug bridge or fetch and verify the pinned release jar.
    on_progress(95, 100, "正在下載並安裝預覽橋接模組…");
    if let Some(local) = local_bridge_jar(spec) {
        ensure_local_bridge_in_dir(&mods_dir, &local, spec)?;
    } else {
        let bridge_src = fetch_bridge_jar(base_dir, spec).await?;
        ensure_bridge_in_dir(&mods_dir, &bridge_src, spec)?;
    }

    on_progress(100, 100, "預覽實例安裝完成");
    Ok(())
}

async fn install_mod_spec(
    browser: &Browser,
    mod_spec: &ModSpec,
    mc_version: &str,
    mods_dir: &Path,
    downloaded_files: &mut HashSet<String>,
    on_progress: &Arc<dyn Fn(usize, usize, &str) + Send + Sync>,
) -> CmdResult<()> {
    let version_id = match mod_spec.pinned_version_id {
        Some(pinned) => pinned.to_string(),
        None => {
            let filter = VersionFilter {
                mc_version: Some(mc_version.to_string()),
                loader: Some(ModLoader::Fabric),
            };
            let versions = browser
                .versions(Platform::Modrinth, ProjectKind::Mod, mod_spec.project_id, &filter)
                .await?;
            versions
                .into_iter()
                .next()
                .map(|v| v.id)
                .ok_or_else(|| {
                    CmdError::launcher(format!(
                        "Modrinth 上找不到適用 Minecraft {mc_version} 的 {}（{}）",
                        mod_spec.display_name, mod_spec.slug
                    ))
                })?
        }
    };

    let resolved = browser
        .resolve_dependencies(
            Platform::Modrinth,
            mod_spec.project_id,
            &version_id,
            mc_version,
            &ModLoader::Fabric,
            false,
        )
        .await?;

    let total = resolved.len().max(1);
    for (idx, item) in resolved.into_iter().enumerate() {
        let file_name = item.file.file_name;
        validate_file_name(&file_name)?;
        let key = file_name.to_ascii_lowercase();
        if !downloaded_files.insert(key) {
            continue;
        }
        on_progress(
            idx + 1,
            total,
            &format!("正在下載 {}（{}）…", item.name, file_name),
        );
        let dest = mods_dir.join(&file_name);
        let mut task = DownloadTask::new(&item.file.url, &dest);
        if let Some(sha1) = item
            .file
            .sha1
            .as_deref()
            .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        {
            task = task.with_sha1(sha1);
        }
        download_file(&task).await?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------
// Iris (shader loader)
// ---------------------------------------------------------------------------

fn is_iris_jar_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    lower.starts_with("iris-") && lower.ends_with(".jar")
}

/// Lists every `iris-*.jar` in `mods_dir`.
fn iris_jars_in(mods_dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(mods_dir)
        .ok()
        .map(|entries| {
            entries
                .flatten()
                .filter(|e| is_iris_jar_name(&e.file_name().to_string_lossy()))
                .map(|e| e.path())
                .collect()
        })
        .unwrap_or_default()
}

fn sha512_hex(path: &Path) -> std::io::Result<String> {
    use sha2::{Digest, Sha512};
    let bytes = std::fs::read(path)?;
    Ok(format!("{:x}", Sha512::digest(&bytes)))
}

/// True when `mods_dir` holds exactly the pinned Iris jar (matching SHA-512) and no other Iris jar.
fn iris_current_in(mods_dir: &Path, iris: &IrisSpec) -> bool {
    let jars = iris_jars_in(mods_dir);
    if jars.len() != 1 || jars[0].file_name().map(|n| n != iris.file_name).unwrap_or(true) {
        return false;
    }
    sha512_hex(&jars[0]).is_ok_and(|h| h.eq_ignore_ascii_case(iris.sha512))
}

/// True when the instance's `mods/` folder holds the pinned Iris jar of `spec`.
pub fn is_iris_installed(base_dir: &Path, spec: &PreviewSpec) -> bool {
    let Some(iris) = spec.iris.as_ref() else {
        return false;
    };
    match minecraft_dir(base_dir, spec.id) {
        Ok(mc_dir) => mc_dir.join("mods").join(iris.file_name).is_file(),
        Err(_) => false,
    }
}

/// True when the instance's Iris state differs from `enabled` (so [`sync_iris`] has work to do).
pub fn iris_needs_sync(base_dir: &Path, spec: &PreviewSpec, enabled: bool) -> bool {
    let Ok(mc_dir) = minecraft_dir(base_dir, spec.id) else {
        return false;
    };
    let mods_dir = mc_dir.join("mods");
    match (enabled, spec.iris.as_ref()) {
        (true, Some(iris)) => !iris_current_in(&mods_dir, iris),
        (true, None) => false,
        (false, _) => !iris_jars_in(&mods_dir).is_empty(),
    }
}

/// Deletes every `iris-*.jar` in `mods_dir`; returns how many were removed.
fn remove_iris_jars(mods_dir: &Path) -> CmdResult<usize> {
    let mut removed = 0;
    for path in iris_jars_in(mods_dir) {
        retry_on_denied(|| std::fs::remove_file(&path))
            .map_err(|e| fs_error("移除 Iris", &path, &e))?;
        removed += 1;
    }
    Ok(removed)
}

/// Core of the Iris install: downloads the pinned jar through `downloader(url, tmp, sha1)`,
/// verifies its SHA-512, removes any other Iris jar and moves the verified jar into place.
/// Returns `Ok(false)` when the exact pinned jar was already there.
async fn install_iris_with<F, Fut>(
    mods_dir: &Path,
    iris: &IrisSpec,
    downloader: F,
) -> CmdResult<bool>
where
    F: FnOnce(String, PathBuf, String) -> Fut,
    Fut: std::future::Future<Output = CmdResult<()>>,
{
    validate_file_name(iris.file_name)?;
    if iris_current_in(mods_dir, iris) {
        return Ok(false);
    }
    tokio::fs::create_dir_all(mods_dir)
        .await
        .map_err(|e| fs_error("建立 mods 目錄", mods_dir, &e))?;
    let tmp = mods_dir.join(format!(".{}.tmp-{}", iris.file_name, uuid::Uuid::new_v4()));
    if let Err(err) = downloader(iris.url.to_string(), tmp.clone(), iris.sha1.to_string()).await {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }
    let actual = match sha512_hex(&tmp) {
        Ok(h) => h,
        Err(e) => {
            let _ = tokio::fs::remove_file(&tmp).await;
            return Err(fs_error("讀取下載的 Iris", &tmp, &e));
        }
    };
    if !actual.eq_ignore_ascii_case(iris.sha512) {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(CmdError::launcher(format!(
            "下載的 Iris {} 雜湊驗證失敗",
            iris.file_name
        )));
    }
    if let Err(err) = remove_iris_jars(mods_dir) {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(err);
    }
    let dst = mods_dir.join(iris.file_name);
    if let Err(e) = retry_on_denied(|| std::fs::rename(&tmp, &dst)) {
        let _ = tokio::fs::remove_file(&tmp).await;
        return Err(fs_error("安裝 Iris", &dst, &e));
    }
    Ok(true)
}

/// Brings the instance's Iris jar in line with `enabled`: installs (download + hash check) the
/// pinned build into `mods/` or removes every Iris jar. Returns `Ok(true)` when anything changed.
/// Must only be called while the instance's Java process is not running.
pub async fn sync_iris(base_dir: &Path, spec: &PreviewSpec, enabled: bool) -> CmdResult<bool> {
    let mods_dir = minecraft_dir(base_dir, spec.id)?.join("mods");
    match (enabled, spec.iris.as_ref()) {
        (true, Some(iris)) => {
            install_iris_with(&mods_dir, iris, |url, tmp, sha1| async move {
                let task = DownloadTask::new(&url, &tmp).with_sha1(&sha1);
                download_file(&task)
                    .await
                    .map_err(|e| CmdError::launcher(format!("下載 Iris 失敗：{e}")))
            })
            .await
        }
        (true, None) => Err(CmdError::launcher(format!(
            "{} 沒有可用的 Iris 版本",
            spec.display_name()
        ))),
        (false, _) => Ok(remove_iris_jars(&mods_dir)? > 0),
    }
}

// ---------------------------------------------------------------------------
// Shader pack import
// ---------------------------------------------------------------------------

/// Validated source for one shader pack import.
#[derive(Debug, PartialEq, Eq)]
enum PackSource {
    Zip(PathBuf),
    Dir(PathBuf),
}

/// Accepts only existing `.zip` files and directories (symlinks are rejected).
fn classify_shaderpack(path: &Path) -> CmdResult<PackSource> {
    let meta = std::fs::symlink_metadata(path)
        .map_err(|e| fs_error("讀取光影包", path, &e))?;
    if meta.file_type().is_symlink() {
        return Err(CmdError::launcher(format!(
            "不接受符號連結：{}",
            path.display()
        )));
    }
    if meta.is_dir() {
        return Ok(PackSource::Dir(path.to_path_buf()));
    }
    let is_zip = meta.is_file()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"));
    if is_zip {
        Ok(PackSource::Zip(path.to_path_buf()))
    } else {
        Err(CmdError::launcher(format!(
            "光影包必須是 .zip 檔或資料夾：{}",
            path.display()
        )))
    }
}

/// Picks `name`, or `stem (2).ext`, `stem (3).ext`… when it already exists in `dir`.
fn unique_name_in(dir: &Path, name: &str, is_dir: bool) -> String {
    if !dir.join(name).exists() {
        return name.to_string();
    }
    let (stem, ext) = match (is_dir, name.rsplit_once('.')) {
        (false, Some((stem, ext))) if !stem.is_empty() => (stem, format!(".{ext}")),
        _ => (name, String::new()),
    };
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|candidate| !dir.join(candidate).exists())
        .expect("unbounded counter always finds a free name")
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> CmdResult<()> {
    std::fs::create_dir_all(dst).map_err(|e| fs_error("建立光影包資料夾", dst, &e))?;
    for entry in std::fs::read_dir(src).map_err(|e| fs_error("讀取光影包資料夾", src, &e))? {
        let entry = entry.map_err(|e| fs_error("讀取光影包資料夾", src, &e))?;
        let from = entry.path();
        let to = dst.join(entry.file_name());
        let ty = entry
            .file_type()
            .map_err(|e| fs_error("讀取光影包檔案", &from, &e))?;
        if ty.is_symlink() {
            continue;
        }
        if ty.is_dir() {
            copy_dir_recursive(&from, &to)?;
        } else if ty.is_file() {
            std::fs::copy(&from, &to).map_err(|e| fs_error("複製光影包檔案", &from, &e))?;
        }
    }
    Ok(())
}

/// Copies the chosen shader packs (`.zip` files or folders) into `shaderpacks_dir`, creating it.
/// Every source is validated before anything is copied; an existing name is never overwritten
/// (a ` (2)` suffix is added instead). Returns the names written, in input order.
pub fn import_shaderpacks(shaderpacks_dir: &Path, sources: &[PathBuf]) -> CmdResult<Vec<String>> {
    if sources.is_empty() {
        return Err(CmdError::launcher("沒有選擇任何光影包"));
    }
    let mut validated = Vec::with_capacity(sources.len());
    for path in sources {
        let kind = classify_shaderpack(path)?;
        let name = path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .ok_or_else(|| CmdError::launcher(format!("無效的光影包路徑：{}", path.display())))?;
        validate_file_name(&name)?;
        if let PackSource::Dir(dir) = &kind {
            // Refuse to copy a folder into itself (e.g. the shaderpacks folder or one of its parents).
            if let (Ok(src), Ok(dst)) = (dir.canonicalize(), shaderpacks_dir.canonicalize()) {
                if dst.starts_with(&src) {
                    return Err(CmdError::launcher(format!(
                        "無法匯入包含目標資料夾的路徑：{}",
                        dir.display()
                    )));
                }
            }
        }
        validated.push((kind, name));
    }

    std::fs::create_dir_all(shaderpacks_dir)
        .map_err(|e| fs_error("建立 shaderpacks 資料夾", shaderpacks_dir, &e))?;
    let mut written = Vec::with_capacity(validated.len());
    for (kind, name) in validated {
        match kind {
            PackSource::Zip(src) => {
                let final_name = unique_name_in(shaderpacks_dir, &name, false);
                let dst = shaderpacks_dir.join(&final_name);
                std::fs::copy(&src, &dst).map_err(|e| fs_error("複製光影包", &src, &e))?;
                written.push(final_name);
            }
            PackSource::Dir(src) => {
                let final_name = unique_name_in(shaderpacks_dir, &name, true);
                copy_dir_recursive(&src, &shaderpacks_dir.join(&final_name))?;
                written.push(final_name);
            }
        }
    }
    Ok(written)
}

/// Removes an installed managed preview instance directory completely.
pub async fn remove_preview_instance(base_dir: &Path, spec: &PreviewSpec) -> CmdResult<()> {
    let dir = instance_dir(base_dir, spec.id)?;
    if dir.exists() {
        tokio::fs::remove_dir_all(&dir).await?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;
    use crate::commands::instance::list_instances;
    use crate::replay_preview::spec::spec_by_id;

    fn temp_base(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hexo-preview-inst-{}-{}-{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // Synthetic test bridge payload and its exact SHA-256, avoiding any bundled jar or network dependency.
    const TEST_BRIDGE_BYTES: &[u8] = b"synthetic-mc-replay-bridge-0.3.0-jar";
    const TEST_BRIDGE_SHA256: &str =
        "91a0a4077af5a59320d72b1d536b0baca31a6dd05e6a65f2287cc1cd7c8ca3ac";

    fn spec_with_test_sha(id: &str) -> PreviewSpec {
        let mut spec = *spec_by_id(id).unwrap();
        spec.bridge_sha256 = TEST_BRIDGE_SHA256;
        spec
    }

    fn write_test_source_jar(base: &Path) -> PathBuf {
        let src = base.join("source-bridge.jar");
        std::fs::write(&src, TEST_BRIDGE_BYTES).unwrap();
        assert_eq!(sha256_file(&src).unwrap(), TEST_BRIDGE_SHA256);
        src
    }

    fn write_config(dir: &Path, loader: &str) {
        let json = serde_json::json!({
            "version_id": "x",
            "lib_list": [
                {"name": format!("net.fabricmc:fabric-loader:{loader}"), "path": "a.jar", "sha1": ""},
                {"name": "net.fabricmc:intermediary:1.0", "path": "b.jar", "sha1": ""}
            ]
        });
        std::fs::write(InstanceConfig::save_path(dir), json.to_string()).unwrap();
    }

    fn setup_instance(base: &Path, spec: &PreviewSpec) -> PathBuf {
        let dir = instance_dir(base, spec.id).unwrap();
        let mods_dir = minecraft_dir(base, spec.id).unwrap().join("mods");
        std::fs::create_dir_all(&mods_dir).unwrap();
        write_config(&dir, spec.fabric_loader);
        std::fs::write(mods_dir.join("Flashback.jar"), b"fake").unwrap();
        std::fs::write(mods_dir.join(spec.fabric_api_jar), b"fake").unwrap();
        std::fs::write(mods_dir.join(spec.sodium_jar), b"fake").unwrap();
        mods_dir
    }

    fn test_iris(bytes: &[u8]) -> IrisSpec {
        use sha2::{Digest, Sha512};
        let sha512: &'static str = Box::leak(format!("{:x}", Sha512::digest(bytes)).into_boxed_str());
        IrisSpec {
            sha512,
            ..spec_by_id("replay-preview-flashback-26.1.2").unwrap().iris.unwrap()
        }
    }

    #[tokio::test]
    async fn iris_install_verifies_hash_and_replaces_stale_jars() {
        let base = temp_base("iris-install");
        let mods = base.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("iris-fabric-0.0.1+old.jar"), b"old").unwrap();
        std::fs::write(mods.join("sodium.jar"), b"keep").unwrap();
        let iris = test_iris(b"iris-bytes");

        let changed = install_iris_with(&mods, &iris, |_url, tmp, _sha1| async move {
            std::fs::write(&tmp, b"iris-bytes").unwrap();
            Ok(())
        })
        .await
        .unwrap();
        assert!(changed);
        assert_eq!(std::fs::read(mods.join(iris.file_name)).unwrap(), b"iris-bytes");
        assert!(!mods.join("iris-fabric-0.0.1+old.jar").exists());
        assert!(mods.join("sodium.jar").exists());
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 2, "no temp files left");

        // Already current: the downloader must not run.
        let again = install_iris_with(&mods, &iris, |_u, _t, _s| async move {
            panic!("must not download when the pinned jar is present")
        })
        .await
        .unwrap();
        assert!(!again);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn iris_install_rejects_bad_hash_and_keeps_existing_jars() {
        let base = temp_base("iris-badhash");
        let mods = base.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        std::fs::write(mods.join("iris-fabric-0.0.1+old.jar"), b"old").unwrap();
        let iris = test_iris(b"expected");

        let err = install_iris_with(&mods, &iris, |_u, tmp, _s| async move {
            std::fs::write(&tmp, b"tampered").unwrap();
            Ok(())
        })
        .await
        .unwrap_err();
        assert!(err.message.contains("雜湊驗證失敗"));
        assert!(mods.join("iris-fabric-0.0.1+old.jar").exists());
        assert!(!mods.join(iris.file_name).exists());
        assert_eq!(std::fs::read_dir(&mods).unwrap().count(), 1, "temp file cleaned up");

        let err = install_iris_with(&mods, &iris, |_u, _t, _s| async move {
            Err(CmdError::launcher("offline"))
        })
        .await
        .unwrap_err();
        assert_eq!(err.message, "offline");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn iris_removal_only_touches_iris_jars() {
        let base = temp_base("iris-remove");
        let mods = base.join("mods");
        std::fs::create_dir_all(&mods).unwrap();
        for name in ["iris-fabric-1.8.8+mc1.21.1.jar", "Iris-1.7.6.jar", "sodium-fabric.jar", "irisx.jar", "notes.txt"] {
            std::fs::write(mods.join(name), b"x").unwrap();
        }
        assert_eq!(remove_iris_jars(&mods).unwrap(), 2);
        let mut left: Vec<String> = std::fs::read_dir(&mods)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            .collect();
        left.sort();
        assert_eq!(left, ["irisx.jar", "notes.txt", "sodium-fabric.jar"]);
        assert_eq!(remove_iris_jars(&mods).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn iris_installed_flag_follows_pinned_file_name() {
        let base = temp_base("iris-flag");
        let spec = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        let mods_dir = setup_instance(&base, spec);
        assert!(!is_iris_installed(&base, spec));
        std::fs::write(mods_dir.join("iris-fabric-9.9.9+other.jar"), b"x").unwrap();
        assert!(!is_iris_installed(&base, spec));
        std::fs::write(mods_dir.join(spec.iris.unwrap().file_name), b"x").unwrap();
        assert!(is_iris_installed(&base, spec));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn shaderpack_import_copies_zips_and_folders_without_overwriting() {
        let base = temp_base("packs");
        let src = base.join("src");
        std::fs::create_dir_all(src.join("MyPack/shaders")).unwrap();
        std::fs::write(src.join("MyPack/shaders/final.fsh"), b"void main(){}").unwrap();
        std::fs::write(src.join("Fancy.zip"), b"zip-1").unwrap();
        std::fs::write(src.join("UPPER.ZIP"), b"zip-2").unwrap();
        let dst = base.join("inst/.minecraft/shaderpacks");

        let names = import_shaderpacks(
            &dst,
            &[src.join("Fancy.zip"), src.join("MyPack"), src.join("UPPER.ZIP")],
        )
        .unwrap();
        assert_eq!(names, ["Fancy.zip", "MyPack", "UPPER.ZIP"]);
        assert_eq!(std::fs::read(dst.join("Fancy.zip")).unwrap(), b"zip-1");
        assert_eq!(
            std::fs::read(dst.join("MyPack/shaders/final.fsh")).unwrap(),
            b"void main(){}"
        );

        // Second import never overwrites: suffixes instead.
        std::fs::write(src.join("Fancy.zip"), b"zip-new").unwrap();
        let names = import_shaderpacks(&dst, &[src.join("Fancy.zip"), src.join("MyPack")]).unwrap();
        assert_eq!(names, ["Fancy (2).zip", "MyPack (2)"]);
        assert_eq!(std::fs::read(dst.join("Fancy.zip")).unwrap(), b"zip-1");
        assert_eq!(std::fs::read(dst.join("Fancy (2).zip")).unwrap(), b"zip-new");
        let names = import_shaderpacks(&dst, &[src.join("Fancy.zip")]).unwrap();
        assert_eq!(names, ["Fancy (3).zip"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn shaderpack_import_refuses_other_files_and_copies_nothing() {
        let base = temp_base("packs-bad");
        let src = base.join("src");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("ok.zip"), b"zip").unwrap();
        std::fs::write(src.join("evil.jar"), b"jar").unwrap();
        std::fs::write(src.join("noext"), b"x").unwrap();
        let dst = base.join("shaderpacks");

        let err = import_shaderpacks(&dst, &[src.join("ok.zip"), src.join("evil.jar")]).unwrap_err();
        assert!(err.message.contains("evil.jar"));
        assert!(!dst.exists(), "nothing is created when validation fails");
        assert!(import_shaderpacks(&dst, &[src.join("noext")]).is_err());
        assert!(import_shaderpacks(&dst, &[src.join("missing.zip")]).is_err());
        assert!(import_shaderpacks(&dst, &[]).is_err());
        // A folder named like a zip is still a folder and is accepted.
        std::fs::create_dir_all(src.join("dir.jar")).unwrap();
        assert_eq!(import_shaderpacks(&dst, &[src.join("dir.jar")]).unwrap(), ["dir.jar"]);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn shaderpack_import_refuses_folder_containing_destination() {
        let base = temp_base("packs-self");
        let dst = base.join("inst/shaderpacks");
        std::fs::create_dir_all(&dst).unwrap();
        let err = import_shaderpacks(&dst, &[base.join("inst")]).unwrap_err();
        assert!(err.message.contains("包含目標資料夾"));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn is_spec_installed_needs_config_bridge_and_other_mods() {
        let base = temp_base("check");
        let spec = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        assert!(!is_spec_installed(&base, spec));

        let mods_dir = setup_instance(&base, spec);
        // No bridge jar yet -> not installed
        assert!(!is_spec_installed(&base, spec));

        // Outdated / old-named bridge jar still counts as installed
        std::fs::write(
            mods_dir.join("mc-replay-client-bridge-0.1.0+26.1.2.jar"),
            b"old",
        )
        .unwrap();
        assert!(is_spec_installed(&base, spec));
        assert!(is_bridge_outdated(&base, spec));
        assert!(installed_disk_size(&base, spec) > 0);

        // Missing primary mod -> not installed
        std::fs::remove_file(mods_dir.join("Flashback.jar")).unwrap();
        assert!(!is_spec_installed(&base, spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn loader_mismatch_makes_spec_not_installed() {
        let base = temp_base("loader-mismatch");
        let spec = spec_by_id("replay-preview-flashback-26.4").unwrap();
        let mods_dir = setup_instance(&base, spec);
        std::fs::write(mods_dir.join(spec.bridge_jar), TEST_BRIDGE_BYTES).unwrap();
        assert!(is_spec_installed(&base, spec));

        let dir = instance_dir(&base, spec.id).unwrap();
        write_config(&dir, "0.19.2");
        assert_eq!(installed_loader_version(&dir).as_deref(), Some("0.19.2"));
        assert!(!is_spec_installed(&base, spec));

        // A config with no fabric loader entry at all is also not installed.
        std::fs::write(InstanceConfig::save_path(&dir), b"{}").unwrap();
        assert_eq!(installed_loader_version(&dir), None);
        assert!(!is_spec_installed(&base, spec));

        write_config(&dir, spec.fabric_loader);
        assert!(is_spec_installed(&base, spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn missing_pinned_fabric_api_makes_spec_not_installed_and_stale_jars_are_removed() {
        let base = temp_base("fabric-api-pin");
        let spec = spec_by_id("replay-preview-flashback-26.4").unwrap();
        let mods_dir = setup_instance(&base, spec);
        std::fs::write(mods_dir.join(spec.bridge_jar), TEST_BRIDGE_BYTES).unwrap();
        assert!(is_spec_installed(&base, spec));

        // Only an older Fabric API build is present (3 non-bridge jars, but the wrong one).
        std::fs::remove_file(mods_dir.join(spec.fabric_api_jar)).unwrap();
        std::fs::write(mods_dir.join("fabric-api-0.100.0+26.4.jar"), b"old").unwrap();
        assert!(!is_spec_installed(&base, spec));

        remove_stale_mod_jars(&mods_dir, FABRIC_API_JAR_PREFIX, spec.fabric_api_jar, "Fabric API")
            .unwrap();
        assert!(!mods_dir.join("fabric-api-0.100.0+26.4.jar").exists());
        assert!(mods_dir.join("Flashback.jar").is_file());
        assert!(mods_dir.join(spec.sodium_jar).is_file());

        // Keeping the pinned jar leaves it alone.
        std::fs::write(mods_dir.join(spec.fabric_api_jar), b"new").unwrap();
        std::fs::write(mods_dir.join("fabric-api-0.169.3+26.4.1.jar"), b"old").unwrap();
        remove_stale_mod_jars(&mods_dir, FABRIC_API_JAR_PREFIX, spec.fabric_api_jar, "Fabric API")
            .unwrap();
        assert!(mods_dir.join(spec.fabric_api_jar).is_file());
        assert!(!mods_dir.join("fabric-api-0.169.3+26.4.1.jar").exists());
        assert!(is_spec_installed(&base, spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn old_sodium_jar_makes_spec_not_installed_and_stale_removal_keeps_pinned_and_unrelated() {
        let base = temp_base("sodium-pin");
        let spec = spec_by_id("replay-preview-replaymod-1.20.1").unwrap();
        let mods_dir = setup_instance(&base, spec);
        std::fs::write(mods_dir.join(spec.bridge_jar), TEST_BRIDGE_BYTES).unwrap();
        assert!(is_spec_installed(&base, spec));

        // Instance holding the old Sodium 0.5.3 jar instead of the pinned 0.5.13 jar.
        let old_sodium = "sodium-fabric-mc1.20.1-0.5.3.jar";
        std::fs::remove_file(mods_dir.join(spec.sodium_jar)).unwrap();
        std::fs::write(mods_dir.join(old_sodium), b"old").unwrap();
        assert!(!is_spec_installed(&base, spec));

        // Unrelated jars must survive stale Sodium removal.
        let iris_jar = spec.iris.unwrap().file_name;
        std::fs::write(mods_dir.join("sodium-extra-x.jar"), b"extra").unwrap();
        std::fs::write(mods_dir.join(iris_jar), b"iris").unwrap();

        remove_stale_mod_jars(&mods_dir, SODIUM_JAR_PREFIX, spec.sodium_jar, "Sodium").unwrap();
        assert!(!mods_dir.join(old_sodium).exists());
        assert!(mods_dir.join("sodium-extra-x.jar").is_file());
        assert!(mods_dir.join(iris_jar).is_file());
        assert!(mods_dir.join(spec.fabric_api_jar).is_file());
        assert!(mods_dir.join("Flashback.jar").is_file());

        // Keeping the pinned Sodium jar leaves it intact while removing stale ones.
        std::fs::write(mods_dir.join(spec.sodium_jar), b"new").unwrap();
        std::fs::write(mods_dir.join(old_sodium), b"old").unwrap();
        remove_stale_mod_jars(&mods_dir, SODIUM_JAR_PREFIX, spec.sodium_jar, "Sodium").unwrap();
        assert!(mods_dir.join(spec.sodium_jar).is_file());
        assert!(!mods_dir.join(old_sodium).exists());
        assert!(mods_dir.join("sodium-extra-x.jar").is_file());
        assert!(mods_dir.join(iris_jar).is_file());
        assert!(is_spec_installed(&base, spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_bridge_replaces_outdated_and_removes_old_named_jars() {
        let base = temp_base("ensure-old");
        let spec = spec_with_test_sha("replay-preview-flashback-26.1.2");
        let source = write_test_source_jar(&base);
        let mods_dir = setup_instance(&base, &spec);
        std::fs::write(mods_dir.join(spec.bridge_jar), b"corrupt").unwrap();
        std::fs::write(
            mods_dir.join("mc-replay-client-bridge-0.1.0+26.1.2.jar"),
            b"old",
        )
        .unwrap();

        let replaced = ensure_bridge_in_dir(&mods_dir, &source, &spec).unwrap();
        assert!(replaced);
        let jars = bridge_jars_in(&mods_dir);
        assert_eq!(jars.len(), 1);
        assert_eq!(jars[0].file_name().unwrap().to_string_lossy(), spec.bridge_jar);
        let hash = sha256_file(&jars[0]).unwrap();
        assert!(hash.eq_ignore_ascii_case(spec.bridge_sha256));
        assert!(!is_bridge_outdated(&base, &spec));
        assert!(mods_dir.join("Flashback.jar").is_file());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn debug_bridge_override_prefers_flat_jar_and_tracks_local_contents() {
        let base = temp_base("ensure-local");
        let spec = spec_with_test_sha("replay-preview-flashback-26.1.2");
        let mods_dir = setup_instance(&base, &spec);
        let installed = mods_dir.join(spec.bridge_jar);
        std::fs::write(&installed, TEST_BRIDGE_BYTES).unwrap();

        let nested = base.join("versions/26.1.2/build/libs").join(spec.bridge_jar);
        std::fs::create_dir_all(nested.parent().unwrap()).unwrap();
        std::fs::write(&nested, b"nested local build").unwrap();
        assert_eq!(bridge_override_path(&spec, true, Some(&base)), Some(nested));

        let flat = base.join(spec.bridge_jar);
        std::fs::write(&flat, b"flat local build").unwrap();
        assert_eq!(bridge_override_path(&spec, false, Some(&base)), None);
        assert_eq!(bridge_override_path(&spec, true, None), None);
        let local = bridge_override_path(&spec, true, Some(&base)).unwrap();
        assert_eq!(local, flat);
        assert!(bridge_is_outdated_in(&mods_dir, &spec, Some(&local)));
        assert!(ensure_local_bridge_in_dir(&mods_dir, &local, &spec).unwrap());
        assert_eq!(std::fs::read(&installed).unwrap(), b"flat local build");
        assert!(!bridge_is_outdated_in(&mods_dir, &spec, Some(&local)));
        assert!(!ensure_local_bridge_in_dir(&mods_dir, &local, &spec).unwrap());
        assert!(bridge_is_outdated_in(&mods_dir, &spec, None));

        std::fs::write(&local, b"rebuilt local bridge").unwrap();
        assert!(bridge_is_outdated_in(&mods_dir, &spec, Some(&local)));
        assert!(ensure_local_bridge_in_dir(&mods_dir, &local, &spec).unwrap());
        std::fs::remove_file(&local).unwrap();
        assert!(ensure_local_bridge_in_dir(&mods_dir, &local, &spec).is_err());
        assert_eq!(std::fs::read(&installed).unwrap(), b"rebuilt local bridge");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_bridge_leaves_current_jar_untouched() {
        let base = temp_base("ensure-current");
        let spec = spec_with_test_sha("replay-preview-flashback-26.1.2");
        let source = write_test_source_jar(&base);
        let mods_dir = setup_instance(&base, &spec);
        let jar = mods_dir.join(spec.bridge_jar);
        std::fs::copy(&source, &jar).unwrap();
        let mtime = std::fs::metadata(&jar).unwrap().modified().unwrap();

        std::thread::sleep(std::time::Duration::from_millis(30));
        let replaced = ensure_bridge_in_dir(&mods_dir, &source, &spec).unwrap();
        assert!(!replaced);
        assert_eq!(std::fs::metadata(&jar).unwrap().modified().unwrap(), mtime);
        assert!(is_spec_installed(&base, &spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_bridge_errors_when_source_hash_mismatches() {
        let base = temp_base("ensure-bad-src");
        let spec = spec_with_test_sha("replay-preview-flashback-26.1.2");
        let mods_dir = setup_instance(&base, &spec);
        let bad_src = base.join("bad.jar");
        std::fs::write(&bad_src, b"not the bridge").unwrap();
        assert!(ensure_bridge_in_dir(&mods_dir, &bad_src, &spec).is_err());
        assert!(bridge_jars_in(&mods_dir).is_empty());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn fetch_bridge_jar_reuses_valid_cached_jar_without_downloading() {
        let base = temp_base("fetch-cache-hit");
        let spec = spec_with_test_sha("replay-preview-flashback-26.1.2");
        let cache_path = bridge_cache_path(&base, &spec);
        std::fs::create_dir_all(cache_path.parent().unwrap()).unwrap();
        std::fs::write(&cache_path, TEST_BRIDGE_BYTES).unwrap();

        let called = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let called_clone = Arc::clone(&called);
        let resolved = fetch_bridge_jar_with(&base, &spec, move |_url, _tmp, _sha| async move {
            called_clone.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(CmdError::launcher("should not download when cache is valid"))
        })
        .await
        .unwrap();

        assert_eq!(resolved, cache_path);
        assert_eq!(called.load(std::sync::atomic::Ordering::SeqCst), 0);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn fetch_bridge_jar_replaces_corrupt_cache_and_rejects_bad_download() {
        let base = temp_base("fetch-cache-corrupt");
        let spec = spec_with_test_sha("replay-preview-flashback-26.1.2");
        let cache_path = bridge_cache_path(&base, &spec);
        let cache_dir = cache_path.parent().unwrap().to_path_buf();
        std::fs::create_dir_all(&cache_dir).unwrap();
        std::fs::write(&cache_path, b"corrupted-cached-bytes").unwrap();

        // 1. Corrupt download must fail and clean up its temp file without trusting bad bytes.
        let err = fetch_bridge_jar_with(&base, &spec, |_url, tmp, _sha| async move {
            tokio::fs::write(&tmp, b"tampered-download").await?;
            Ok(())
        })
        .await
        .unwrap_err();
        assert!(err.message.contains("雜湊驗證失敗"), "{}", err.message);
        let leftover_tmps: Vec<_> = std::fs::read_dir(&cache_dir)
            .unwrap()
            .flatten()
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftover_tmps.is_empty(), "temp file must be deleted on mismatch");

        // 2. Valid download replaces the corrupt cached jar atomically.
        let downloaded_url = Arc::new(std::sync::Mutex::new(String::new()));
        let url_capture = Arc::clone(&downloaded_url);
        let resolved = fetch_bridge_jar_with(&base, &spec, move |url, tmp, sha| async move {
            *url_capture.lock().unwrap() = url;
            assert_eq!(sha, TEST_BRIDGE_SHA256);
            tokio::fs::write(&tmp, TEST_BRIDGE_BYTES).await?;
            Ok(())
        })
        .await
        .unwrap();
        assert_eq!(resolved, cache_path);
        assert_eq!(
            *downloaded_url.lock().unwrap(),
            bridge_download_url(spec.bridge_jar)
        );
        assert_eq!(std::fs::read(&cache_path).unwrap(), TEST_BRIDGE_BYTES);

        let _ = std::fs::remove_dir_all(&base);
    }

    #[tokio::test]
    async fn preview_instances_are_excluded_from_player_instance_list_by_prefix() {
        let base = temp_base("isolation");
        // 1. Normal player instance
        let player_dir = instance_dir(&base, "MySurvival").unwrap();
        std::fs::create_dir_all(&player_dir).unwrap();
        let mut player_meta = InstanceMeta::default();
        player_meta.name = "My Survival".into();
        player_meta.save(&player_dir).await.unwrap();

        // 2. Managed preview instance (filtered by replay-preview- prefix without reading meta)
        let preview_dir = instance_dir(&base, "replay-preview-flashback-26.1.2").unwrap();
        std::fs::create_dir_all(&preview_dir).unwrap();
        let mut preview_meta = InstanceMeta::default();
        preview_meta.name = "Flashback 26.1.2".into();
        preview_meta.group = PREVIEW_INSTANCE_GROUP.into();
        preview_meta.save(&preview_dir).await.unwrap();

        let listed = list_instances(base.to_string_lossy().to_string())
            .await
            .unwrap();
        assert_eq!(listed.len(), 1);
        assert_eq!(listed[0].id, "MySurvival");

        let _ = std::fs::remove_dir_all(&base);
    }
}
