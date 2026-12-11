use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use hexomc_lib::{
    dir_size, download_file, download_java_with_progress, install_with_loader, sha256_file,
    Browser, DownloadTask, FabricInstaller, InstanceConfig, ModLoader, Platform, ProgressFn,
    ProjectKind, VersionFilter,
};
use tauri::path::BaseDirectory;
use tauri::{AppHandle, Manager};

use super::fsutil::{fs_error, retry_on_denied};
use super::spec::{ModSpec, PreviewSpec, PREVIEW_INSTANCE_GROUP};
use crate::commands::java::{invalidate_java_scan, resolve_instance_java};
use crate::commands::{instance_dir, minecraft_dir, validate_file_name, LoaderKind};
use crate::error::{CmdError, CmdResult};
use crate::store::instance_meta::InstanceMeta;
use crate::store::launcher::LauncherConfig;
use crate::store::now_secs;

const BRIDGE_JAR_PREFIX: &str = "mc-replay-client-bridge-";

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
/// API jar, the primary mod and Sodium. The bridge jar's content is not checked here; see
/// [`ensure_bridge_current`]. A changed loader or Fabric API pin makes this false so the
/// install flow runs again and updates the instance in place.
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

/// Deletes every `fabric-api-*.jar` in `mods_dir` other than the pinned `keep` file, so a
/// changed pin replaces the old jar instead of leaving two Fabric APIs side by side.
fn remove_stale_fabric_api(mods_dir: &Path, keep: &str) -> CmdResult<()> {
    let Ok(entries) = std::fs::read_dir(mods_dir) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        let lower = name.to_ascii_lowercase();
        if lower.starts_with("fabric-api-") && lower.ends_with(".jar") && name != keep {
            let path = entry.path();
            retry_on_denied(|| std::fs::remove_file(&path))
                .map_err(|e| fs_error("移除舊版 Fabric API", &path, &e))?;
        }
    }
    Ok(())
}

/// Path-based check: true when the mods dir lacks the exact bundled bridge jar, or holds any
/// other bridge jar.
fn bridge_is_outdated_in(mods_dir: &Path, spec: &PreviewSpec) -> bool {
    let jars = bridge_jars_in(mods_dir);
    if jars.len() != 1 || jars[0].file_name().map(|n| n != spec.bridge_jar).unwrap_or(true) {
        return true;
    }
    match sha256_file(&jars[0]) {
        Ok(hash) => !hash.eq_ignore_ascii_case(spec.bridge_sha256),
        Err(_) => true,
    }
}

/// True when the installed instance's bridge jar differs from the bundled one.
pub fn is_bridge_outdated(base_dir: &Path, spec: &PreviewSpec) -> bool {
    match minecraft_dir(base_dir, spec.id) {
        Ok(mc_dir) => bridge_is_outdated_in(&mc_dir.join("mods"), spec),
        Err(_) => false,
    }
}

/// Path-based core of [`ensure_bridge_current`]. Returns `Ok(true)` when the jar was replaced.
/// Must only be called while the instance's Java process is not running.
fn ensure_bridge_in_dir(mods_dir: &Path, bundled: &Path, spec: &PreviewSpec) -> CmdResult<bool> {
    if !bridge_is_outdated_in(mods_dir, spec) {
        return Ok(false);
    }
    std::fs::create_dir_all(mods_dir).map_err(|e| fs_error("建立 mods 目錄", mods_dir, &e))?;
    for old in bridge_jars_in(mods_dir) {
        retry_on_denied(|| std::fs::remove_file(&old))
            .map_err(|e| fs_error("移除舊版預覽橋接模組", &old, &e))?;
    }
    let dst = mods_dir.join(spec.bridge_jar);
    retry_on_denied(|| std::fs::copy(bundled, &dst).map(|_| ()))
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

/// Brings the instance's bridge jar up to the bundled version (removing any old-named bridge
/// jars) without touching the rest of the install. Call right before launch, after any previous
/// preview process has been stopped.
pub fn ensure_bridge_current(app: &AppHandle, base_dir: &Path, spec: &PreviewSpec) -> CmdResult<bool> {
    let mods_dir = minecraft_dir(base_dir, spec.id)?.join("mods");
    if !bridge_is_outdated_in(&mods_dir, spec) {
        return Ok(false);
    }
    let bundled = resolve_bridge_resource(app, spec)?;
    ensure_bridge_in_dir(&mods_dir, &bundled, spec)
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

/// Resolves the bundled bridge jar for `spec` from Tauri resources (falling back to
/// `CARGO_MANIFEST_DIR/resources/replay-bridge` in dev/test builds) and verifies its SHA-256.
pub fn resolve_bridge_resource(app: &AppHandle, spec: &PreviewSpec) -> CmdResult<PathBuf> {
    let rel = format!("resources/replay-bridge/{}", spec.bridge_jar);
    let mut candidates = Vec::new();
    if let Ok(path) = app.path().resolve(&rel, BaseDirectory::Resource) {
        candidates.push(path);
    }
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("replay-bridge")
            .join(spec.bridge_jar),
    );
    let found = candidates
        .into_iter()
        .find(|p| p.is_file())
        .ok_or_else(|| {
            CmdError::launcher(format!("找不到內建預覽橋接模組：{}", spec.bridge_jar))
        })?;
    let actual = sha256_file(&found)?;
    if !actual.eq_ignore_ascii_case(spec.bridge_sha256) {
        return Err(CmdError::launcher(format!(
            "預覽橋接模組 {} 雜湊驗證失敗（預期 {}，實際 {}）",
            spec.bridge_jar, spec.bridge_sha256, actual
        )));
    }
    Ok(found)
}

/// Installs a managed hidden replay preview instance:
/// 1. Ensures compatible Java runtime is present (reusing existing or downloading via hexomc-lib).
/// 2. Installs Minecraft + Fabric Loader into `<base_dir>/instance/<spec.id>`, sharing
///    `<base_dir>/{assets,libraries,java}` with normal instances.
/// 3. Downloads the primary replay mod (pinned Modrinth version) and all required dependencies
///    (plus `spec.extra_mods` such as Fabric API) with SHA-1 verification.
/// 4. Copies the bundled bridge jar (verified by SHA-256) into `<mc_dir>/mods`.
/// 5. Saves `InstanceMeta` with `hidden = true` and `group = "__replay_preview__"`.
pub async fn install_preview_instance(
    app: &AppHandle,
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

    remove_stale_fabric_api(&mods_dir, spec.fabric_api_jar)?;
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

    // 5. Copy bundled bridge jar and verify SHA-256.
    on_progress(95, 100, "正在安裝預覽橋接模組…");
    let bridge_src = resolve_bridge_resource(app, spec)?;
    ensure_bridge_in_dir(&mods_dir, &bridge_src, spec)?;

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

    fn bundled_jar(spec: &PreviewSpec) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources")
            .join("replay-bridge")
            .join(spec.bridge_jar)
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
        std::fs::write(mods_dir.join("sodium.jar"), b"fake").unwrap();
        mods_dir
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
        std::fs::copy(bundled_jar(spec), mods_dir.join(spec.bridge_jar)).unwrap();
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
        std::fs::copy(bundled_jar(spec), mods_dir.join(spec.bridge_jar)).unwrap();
        assert!(is_spec_installed(&base, spec));

        // Only an older Fabric API build is present (3 non-bridge jars, but the wrong one).
        std::fs::remove_file(mods_dir.join(spec.fabric_api_jar)).unwrap();
        std::fs::write(mods_dir.join("fabric-api-0.100.0+26.4.jar"), b"old").unwrap();
        assert!(!is_spec_installed(&base, spec));

        remove_stale_fabric_api(&mods_dir, spec.fabric_api_jar).unwrap();
        assert!(!mods_dir.join("fabric-api-0.100.0+26.4.jar").exists());
        assert!(mods_dir.join("Flashback.jar").is_file());
        assert!(mods_dir.join("sodium.jar").is_file());

        // Keeping the pinned jar leaves it alone.
        std::fs::write(mods_dir.join(spec.fabric_api_jar), b"new").unwrap();
        std::fs::write(mods_dir.join("fabric-api-0.169.3+26.4.1.jar"), b"old").unwrap();
        remove_stale_fabric_api(&mods_dir, spec.fabric_api_jar).unwrap();
        assert!(mods_dir.join(spec.fabric_api_jar).is_file());
        assert!(!mods_dir.join("fabric-api-0.169.3+26.4.1.jar").exists());
        assert!(is_spec_installed(&base, spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_bridge_replaces_outdated_and_removes_old_named_jars() {
        let base = temp_base("ensure-old");
        let spec = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        let mods_dir = setup_instance(&base, spec);
        std::fs::write(mods_dir.join(spec.bridge_jar), b"corrupt").unwrap();
        std::fs::write(
            mods_dir.join("mc-replay-client-bridge-0.1.0+26.1.2.jar"),
            b"old",
        )
        .unwrap();

        let replaced = ensure_bridge_in_dir(&mods_dir, &bundled_jar(spec), spec).unwrap();
        assert!(replaced);
        let jars = bridge_jars_in(&mods_dir);
        assert_eq!(jars.len(), 1);
        assert_eq!(jars[0].file_name().unwrap().to_string_lossy(), spec.bridge_jar);
        let hash = sha256_file(&jars[0]).unwrap();
        assert!(hash.eq_ignore_ascii_case(spec.bridge_sha256));
        assert!(!is_bridge_outdated(&base, spec));
        assert!(mods_dir.join("Flashback.jar").is_file());

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_bridge_leaves_current_jar_untouched() {
        let base = temp_base("ensure-current");
        let spec = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        let mods_dir = setup_instance(&base, spec);
        let jar = mods_dir.join(spec.bridge_jar);
        std::fs::copy(bundled_jar(spec), &jar).unwrap();
        let mtime = std::fs::metadata(&jar).unwrap().modified().unwrap();

        std::thread::sleep(std::time::Duration::from_millis(30));
        let replaced = ensure_bridge_in_dir(&mods_dir, &bundled_jar(spec), spec).unwrap();
        assert!(!replaced);
        assert_eq!(std::fs::metadata(&jar).unwrap().modified().unwrap(), mtime);
        assert!(is_spec_installed(&base, spec));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn ensure_bridge_errors_when_bundled_source_hash_mismatches() {
        let base = temp_base("ensure-bad-src");
        let spec = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        let mods_dir = setup_instance(&base, spec);
        let bad_src = base.join("bad.jar");
        std::fs::write(&bad_src, b"not the bridge").unwrap();
        assert!(ensure_bridge_in_dir(&mods_dir, &bad_src, spec).is_err());
        assert!(bridge_jars_in(&mods_dir).is_empty());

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
