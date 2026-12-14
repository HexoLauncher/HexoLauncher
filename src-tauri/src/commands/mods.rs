use std::collections::HashMap;
use std::path::Path;

use base64::Engine;
use hexomc_lib::{
    check_updates, file_curseforge_fingerprint, inspect_mod_dependencies, read_mod_icon,
    read_mod_info, update_mod, CurseForgeClient, DependencyKind, ModDependencyReport, ModInfo,
    ModLoader, ModUpdate, ModrinthClient, Platform, UpdateSource,
};
use serde::Serialize;

use super::instance::load_config;
use super::{instance_dir, minecraft_dir, path_string, validate_file_name, LoaderKind};
use crate::error::{CmdError, CmdResult};
use crate::state::AppState;
use crate::store::instance_meta::InstanceMeta;
use crate::store::mod_cache::{fingerprint, scan_mods};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDto {
    pub file_name: String,
    pub file_path: String,
    pub mod_id: String,
    pub name: String,
    pub version: String,

    pub loader: String,
    pub description: Option<String>,

    pub enabled: bool,
}

impl ModDto {
    fn from_info(info: ModInfo) -> Self {
        let enabled = !info.file_name.ends_with(DISABLED_SUFFIX);
        let (name, version) = if info.loader == ModLoader::Unknown {
            let jar_name = info.file_name.trim_end_matches(DISABLED_SUFFIX);
            (jar_name.trim_end_matches(".jar").to_string(), String::new())
        } else {
            (info.name, info.version)
        };

        Self {
            file_path: path_string(&info.file_path),
            mod_id: info.mod_id,
            loader: loader_label(&info.loader).to_string(),
            description: info.description,
            file_name: info.file_name,
            name,
            version,
            enabled,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDependencyDto {
    pub mod_id: String,
    pub version: Option<String>,
    /// "required" | "optional" | "incompatible"
    pub kind: DependencyKind,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModDetailsDto {
    #[serde(flatten)]
    pub summary: ModDto,
    pub size: u64,
    pub modified: u64,
    pub authors: Vec<String>,
    pub license: Option<String>,
    pub homepage: Option<String>,
    pub sources: Option<String>,
    pub issues: Option<String>,
    /// data URL
    pub icon: Option<String>,
    pub dependencies: Vec<ModDependencyDto>,
}

const MAX_ICON_BYTES: u64 = 4 * 1024 * 1024;

fn icon_data_url(jar: &Path, icon: &str) -> Option<String> {
    let mime = match icon.rsplit('.').next()?.to_ascii_lowercase().as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        _ => return None,
    };
    let bytes = read_mod_icon(jar, icon, MAX_ICON_BYTES)?;
    Some(format!(
        "data:{};base64,{}",
        mime,
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

const DISABLED_SUFFIX: &str = ".disabled";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModUpdateDto {
    pub id: String,
    pub mod_id: String,
    pub name: String,
    pub current_version: String,
    pub new_version: String,
    pub new_file_name: Option<String>,

    pub source: String,
}

fn loader_label(loader: &ModLoader) -> &'static str {
    match loader {
        ModLoader::Fabric => "fabric",
        ModLoader::Forge => "forge",
        ModLoader::NeoForge => "neoforge",
        ModLoader::Quilt => "quilt",
        ModLoader::Unknown => "unknown",
    }
}

fn source_label(source: &UpdateSource) -> &'static str {
    match source {
        UpdateSource::Modrinth(_) => "modrinth",
        UpdateSource::CurseForge { .. } => "curseforge",
    }
}

fn to_update_dto(id: String, update: &ModUpdate) -> ModUpdateDto {
    ModUpdateDto {
        id,
        mod_id: update.current.mod_id.clone(),
        name: update.current.name.clone(),
        current_version: update.current.version.clone(),
        new_version: update.version_name().to_string(),
        new_file_name: update.file_name().map(|s| s.to_string()),
        source: source_label(&update.source).to_string(),
    }
}

/// Mod IDs the game and its loader provide without a jar in the mods folder.
pub(crate) fn runtime_mod_ids(loader: LoaderKind) -> Vec<&'static str> {
    let mut ids = vec!["minecraft", "java"];
    match loader {
        LoaderKind::Vanilla => {}
        LoaderKind::Fabric => ids.push("fabricloader"),
        LoaderKind::Forge => ids.extend(["forge", "fml"]),
        LoaderKind::NeoForge => ids.extend(["neoforge", "fml"]),
    }
    ids
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModSourceDto {
    pub platform: Platform,
    pub project_id: String,
    pub version_id: String,
}

/// Find where an installed mod was published, by file hash on Modrinth and by
/// fingerprint on CurseForge.
#[tauri::command]
pub async fn identify_mod(
    base_dir: String,
    instance_name: String,
    file_name: String,
) -> CmdResult<Option<ModSourceDto>> {
    let path = mods_dir(&base_dir, &instance_name, &file_name)?.join(&file_name);
    if !path.is_file() {
        return Err(CmdError::launcher_code("mod_not_found", &[("name", &file_name)]));
    }
    let hash_path = path.clone();
    let sha1 = tokio::task::spawn_blocking(move || -> std::io::Result<String> {
        use sha1::{Digest, Sha1};
        let mut file = std::fs::File::open(hash_path)?;
        let mut hasher = Sha1::new();
        std::io::copy(&mut file, &mut hasher)?;
        Ok(hex_string(&hasher.finalize()))
    })
    .await
    .map_err(|e| CmdError::launcher(e.to_string()))??;

    if let Ok(Some(version)) = ModrinthClient::new().get_version_by_hash(&sha1).await {
        return Ok(Some(ModSourceDto {
            platform: Platform::Modrinth,
            project_id: version.project_id,
            version_id: version.id,
        }));
    }

    let Some(key) = crate::store::launcher::LauncherConfig::load()
        .await?
        .api
        .curseforge_key()
    else {
        return Ok(None);
    };
    let fingerprint = file_curseforge_fingerprint(&path).await?;
    let matches = CurseForgeClient::new(key)
        .match_fingerprints(&[fingerprint])
        .await
        .unwrap_or_default();
    Ok(matches.into_iter().next().map(|found| ModSourceDto {
        platform: Platform::CurseForge,
        project_id: found.mod_id.to_string(),
        version_id: found.file.id.to_string(),
    }))
}

fn hex_string(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[tauri::command]
pub async fn list_mods(base_dir: String, instance_name: String) -> CmdResult<Vec<ModDto>> {
    let mods_dir = minecraft_dir(Path::new(&base_dir), &instance_name)?.join("mods");

    let mut mods = tokio::task::spawn_blocking(move || {
        scan_mods(&mods_dir)
            .into_iter()
            .map(ModDto::from_info)
            .collect::<Vec<_>>()
    })
    .await
    .map_err(|e| CmdError::launcher(e.to_string()))?;

    mods.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    Ok(mods)
}

#[tauri::command]
pub async fn check_mod_dependencies(
    state: tauri::State<'_, AppState>,
    base_dir: String,
    instance_name: String,
) -> CmdResult<ModDependencyReport> {
    let base = Path::new(&base_dir);
    let dir = instance_dir(base, &instance_name)?;
    let mods = minecraft_dir(base, &instance_name)?.join("mods");
    let meta = InstanceMeta::load(&dir, &instance_name).await?;
    let runtime: Vec<String> = runtime_mod_ids(meta.loader)
        .into_iter()
        .map(String::from)
        .collect();

    let dir = mods.clone();
    let stamps = tokio::task::spawn_blocking(move || fingerprint(&dir))
        .await
        .map_err(|error| CmdError::launcher(error.to_string()))?;
    if let Some(report) = state.dependency_report(&mods, &stamps, &runtime)? {
        return Ok(report);
    }

    let (dir, ids) = (mods.clone(), runtime.clone());
    let report = tokio::task::spawn_blocking(move || {
        let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
        inspect_mod_dependencies(&dir, &ids)
    })
    .await
    .map_err(|error| CmdError::launcher(error.to_string()))??;
    state.set_dependency_report(mods, stamps, runtime, &report)?;
    Ok(report)
}

#[tauri::command]
pub async fn mod_details(
    base_dir: String,
    instance_name: String,
    file_name: String,
) -> CmdResult<ModDetailsDto> {
    let path = mods_dir(&base_dir, &instance_name, &file_name)?.join(&file_name);

    tokio::task::spawn_blocking(move || {
        let not_found = || CmdError::launcher_code("mod_not_found", &[("name", &file_name)]);
        let file_meta = std::fs::metadata(&path).map_err(|_| not_found())?;
        let info = read_mod_info(&path).ok_or_else(not_found)?;

        Ok(ModDetailsDto {
            size: file_meta.len(),
            modified: file_meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs())
                .unwrap_or(0),
            authors: info.authors.clone(),
            license: info.license.clone(),
            homepage: info.homepage.clone(),
            sources: info.sources.clone(),
            issues: info.issues.clone(),
            icon: info
                .icon
                .as_deref()
                .and_then(|icon| icon_data_url(&path, icon))
                .or_else(|| icon_data_url(&path, "pack.png")),
            dependencies: info
                .dependencies
                .iter()
                .map(|d| ModDependencyDto {
                    mod_id: d.mod_id.clone(),
                    version: d.version.clone(),
                    kind: d.kind,
                })
                .collect(),
            summary: ModDto::from_info(info),
        })
    })
    .await
    .map_err(|e| CmdError::launcher(e.to_string()))?
}

#[tauri::command]
pub async fn set_mod_enabled(
    base_dir: String,
    instance_name: String,
    file_name: String,
    enabled: bool,
) -> CmdResult<()> {
    let mods_dir = mods_dir(&base_dir, &instance_name, &file_name)?;
    let from = mods_dir.join(&file_name);
    if !from.exists() {
        return Err(CmdError::launcher_code(
            "mod_not_found",
            &[("name", &file_name)],
        ));
    }

    let target = if enabled {
        file_name.trim_end_matches(DISABLED_SUFFIX).to_string()
    } else if file_name.ends_with(DISABLED_SUFFIX) {
        return Ok(());
    } else {
        format!("{}{}", file_name, DISABLED_SUFFIX)
    };

    if target == file_name {
        return Ok(());
    }
    tokio::fs::rename(&from, mods_dir.join(target)).await?;
    Ok(())
}

fn mods_dir(base_dir: &str, instance_name: &str, file_name: &str) -> CmdResult<std::path::PathBuf> {
    validate_file_name(file_name)?;
    Ok(minecraft_dir(Path::new(base_dir), instance_name)?.join("mods"))
}

#[tauri::command]
pub async fn check_mod_updates(
    state: tauri::State<'_, AppState>,
    base_dir: String,
    instance_name: String,
    mc_version: Option<String>,
    curseforge_api_key: Option<String>,
    mod_id_map: Option<HashMap<String, u64>>,
) -> CmdResult<Vec<ModUpdateDto>> {
    let base = Path::new(&base_dir);
    let config = load_config(base, &instance_name).await?;

    let loader = LoaderKind::from(&config.loader_type).mod_loader();
    if loader == ModLoader::Unknown {
        return Err(CmdError::coded("unsupportedLoader", "vanilla_no_mods", &[]));
    }

    let mods_dir = minecraft_dir(base, &instance_name)?.join("mods");
    let mc_version = mc_version.unwrap_or(config.version_id);

    let modrinth = ModrinthClient::new();
    let api_key = match curseforge_api_key.filter(|k| !k.trim().is_empty()) {
        Some(key) => Some(key.trim().to_string()),
        None => crate::store::launcher::LauncherConfig::load()
            .await?
            .api
            .curseforge_key(),
    };
    let curseforge = api_key.map(CurseForgeClient::new);
    let id_map = mod_id_map.unwrap_or_default();

    let updates = check_updates(
        &mods_dir,
        &mc_version,
        &loader,
        &modrinth,
        curseforge.as_ref(),
        &id_map,
    )
    .await?;

    Ok(state
        .set_mod_updates(&instance_name, updates)?
        .iter()
        .map(|(id, update)| to_update_dto(id.clone(), update))
        .collect())
}

#[tauri::command]
pub async fn apply_mod_update(
    state: tauri::State<'_, AppState>,
    base_dir: String,
    instance_name: String,
    update_id: String,
) -> CmdResult<()> {
    if state.is_running(&instance_name)? {
        return Err(CmdError::launcher_code("game_running_close_first", &[]));
    }
    let update = state
        .get_mod_update(&update_id)?
        .ok_or_else(|| CmdError::launcher_code("update_item_missing", &[]))?;

    let mods_dir = minecraft_dir(Path::new(&base_dir), &instance_name)?.join("mods");
    update_mod(&update, &mods_dir).await?;
    state.remove_mod_update(&update_id)?;
    Ok(())
}

#[tauri::command]
pub async fn delete_mod(
    base_dir: String,
    instance_name: String,
    file_name: String,
) -> CmdResult<()> {
    let path = mods_dir(&base_dir, &instance_name, &file_name)?.join(&file_name);
    if !path.exists() {
        return Err(CmdError::launcher_code(
            "mod_not_found",
            &[("name", &file_name)],
        ));
    }
    tokio::fs::remove_file(&path).await?;
    Ok(())
}
