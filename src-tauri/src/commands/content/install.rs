use super::*;
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use hexomc_lib::{
    jar_dependencies, read_mod_info, scan_local_mods, sha256_file, Browser, DependencyKind,
    JarDependencies, LocalMod, ModLoader, ReleaseType, ResolvedMod,
};

use crate::commands::instance::load_config;
use crate::commands::mods::runtime_mod_ids;
use crate::commands::validate_file_name;
use crate::state::AppState;

const MAX_PROVIDER_LOOKUPS: usize = 24;
const CANDIDATES_PER_PLATFORM: usize = 3;

fn problem(message: impl Into<String>) -> CmdError {
    CmdError::new("modInstall", message)
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PlanItem {
    name: String,
    file_name: String,
    version: String,
    dependency: bool,
    installed: bool,
    conflict: Option<String>,
    replaces: Vec<String>,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MissingDependency {
    mod_id: String,
    required: bool,
    needed_by: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstallPlan {
    id: String,
    items: Vec<PlanItem>,
    missing: Vec<MissingDependency>,
}

struct Staging(PathBuf);
impl Drop for Staging {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

struct PreparedInstall {
    stage: Staging,
    base_dir: String,
    instance: String,
    mc: String,
    loader: LoaderKind,
    items: Vec<PlanItem>,
    digests: Vec<String>,
    locals: Vec<LocalMod>,
    created: Instant,
}

static PLANS: OnceLock<Mutex<HashMap<String, PreparedInstall>>> = OnceLock::new();
static COMMIT: Mutex<()> = Mutex::new(());

fn plans() -> CmdResult<std::sync::MutexGuard<'static, HashMap<String, PreparedInstall>>> {
    PLANS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| problem("Installation plan lock is unavailable."))
}

struct Staged {
    project: String,
    file_name: String,
    mod_id: String,
    name: String,
    version: String,
    jar: JarDependencies,
}

impl Staged {
    fn provides(&self, mod_id: &str) -> bool {
        self.mod_id.eq_ignore_ascii_case(mod_id)
            || self.jar.provided.iter().any(|id| id.eq_ignore_ascii_case(mod_id))
    }
}

fn project_key(platform: Platform, project_id: &str) -> String {
    format!("{platform:?}:{project_id}")
}

fn is_disabled(file_name: &str) -> bool {
    file_name.to_ascii_lowercase().ends_with(".disabled")
}

async fn stage_file(stage: &Path, platform: Platform, item: &ResolvedMod) -> CmdResult<Staged> {
    let file_name = item.file.file_name.clone();
    validate_file_name(&file_name)?;
    if !file_name.to_ascii_lowercase().ends_with(".jar") {
        return Err(problem(format!("Invalid mod filename: {file_name}")));
    }
    let sha1 = item
        .file
        .sha1
        .as_ref()
        .filter(|s| s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        .ok_or_else(|| problem(format!("{}: no valid download checksum.", item.name)))?;
    let path = stage.join(&file_name);
    download_file(&DownloadTask::new(&item.file.url, &path).with_sha1(sha1)).await?;
    let inspect = path.clone();
    let (info, jar) = tokio::task::spawn_blocking(move || {
        let info = read_mod_info(&inspect)
            .filter(|m| m.loader != ModLoader::Unknown && !m.mod_id.is_empty());
        (info, jar_dependencies(&inspect).unwrap_or_default())
    })
    .await
    .map_err(|e| problem(e.to_string()))?;
    let Some(info) = info else {
        let _ = tokio::fs::remove_file(&path).await;
        return Err(problem(format!(
            "{file_name}: unable to identify the downloaded mod."
        )));
    };
    Ok(Staged {
        project: project_key(platform, &item.project_id),
        file_name,
        mod_id: info.mod_id,
        name: info.name,
        version: info.version,
        jar,
    })
}

fn file_taken(staged: &[Staged], file_name: &str) -> bool {
    staged
        .iter()
        .any(|s| s.file_name.eq_ignore_ascii_case(file_name))
}

async fn latest_version(
    browser: &Browser,
    platform: Platform,
    project: &str,
    mc: &str,
    loader: &ModLoader,
) -> Option<String> {
    let filter = VersionFilter {
        mc_version: Some(mc.to_string()),
        loader: Some(loader.clone()),
    };
    let mut versions = browser
        .versions(platform, ProjectKind::Mod, project, &filter)
        .await
        .ok()?;
    versions.sort_by(|a, b| {
        (b.release_type == ReleaseType::Release)
            .cmp(&(a.release_type == ReleaseType::Release))
            .then(b.published.cmp(&a.published))
    });
    versions.into_iter().find(|v| v.downloadable).map(|v| v.id)
}

fn normalized(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn mod_id_queries(mod_id: &str) -> Vec<String> {
    let mut queries = vec![mod_id.to_string()];
    let stem = mod_id
        .trim_end_matches(|c: char| c.is_ascii_digit())
        .trim_end_matches(['_', '-']);
    if !stem.is_empty() && stem != mod_id {
        queries.push(stem.to_string());
    }
    let spaced = mod_id.replace(['_', '-'], " ");
    if spaced != mod_id {
        queries.push(spaced);
    }
    queries
}

async fn provider_candidates(
    browser: &Browser,
    platform: Platform,
    mod_id: &str,
    mc: &str,
    loader: &ModLoader,
) -> Vec<String> {
    let queries = mod_id_queries(mod_id);
    let key = normalized(queries.get(1).unwrap_or(&queries[0]));
    let mut ranked: Vec<(bool, String)> = Vec::new();
    if platform == Platform::Modrinth {
        ranked.push((true, mod_id.to_string()));
    }
    for text in &queries {
        let query = SearchQuery {
            platform,
            kind: ProjectKind::Mod,
            query: text.clone(),
            sort: SortBy::Relevance,
            mc_version: Some(mc.to_string()),
            loader: Some(loader.clone()),
            offset: 0,
        };
        let Ok(page) = browser.search(&query).await else {
            continue;
        };
        for hit in page.hits.into_iter().take(5) {
            if ranked.iter().all(|(_, id)| *id != hit.id) {
                ranked.push((normalized(&hit.name).contains(&key), hit.id));
            }
        }
    }
    ranked.sort_by_key(|(close, _)| !close);
    ranked.into_iter().map(|(_, id)| id).collect()
}

async fn find_provider(
    browser: &Browser,
    root: Platform,
    mod_id: &str,
    mc: &str,
    loader: &ModLoader,
    stage: &Path,
    staged: &mut Vec<Staged>,
) -> bool {
    let platforms = match root {
        Platform::CurseForge => [Platform::CurseForge, Platform::Modrinth],
        _ => [Platform::Modrinth, Platform::CurseForge],
    };
    for platform in platforms {
        let candidates = provider_candidates(browser, platform, mod_id, mc, loader).await;
        for project in candidates.into_iter().take(CANDIDATES_PER_PLATFORM) {
            if staged.iter().any(|s| s.project == project_key(platform, &project)) {
                continue;
            }
            let Some(version) = latest_version(browser, platform, &project, mc, loader).await
            else {
                continue;
            };
            let Ok(resolved) = browser
                .resolve_dependencies(platform, &project, &version, mc, loader, false)
                .await
            else {
                continue;
            };
            let Some(first) = resolved.first() else {
                continue;
            };
            if staged.iter().any(|s| s.project == project_key(platform, &first.project_id))
                || file_taken(staged, &first.file.file_name)
            {
                continue;
            }
            let Ok(main) = stage_file(stage, platform, first).await else {
                continue;
            };
            if !main.provides(mod_id) || staged.iter().any(|s| s.mod_id == main.mod_id) {
                let _ = tokio::fs::remove_file(stage.join(&main.file_name)).await;
                continue;
            }
            staged.push(main);
            for item in &resolved[1..] {
                if staged.iter().any(|s| s.project == project_key(platform, &item.project_id))
                    || file_taken(staged, &item.file.file_name)
                {
                    continue;
                }
                let Ok(dependency) = stage_file(stage, platform, item).await else {
                    continue;
                };
                if staged.iter().any(|s| s.mod_id == dependency.mod_id) {
                    let _ = tokio::fs::remove_file(stage.join(&dependency.file_name)).await;
                    continue;
                }
                staged.push(dependency);
            }
            return true;
        }
    }
    false
}

fn unmet_dependencies(
    staged: &[Staged],
    provided: &HashSet<String>,
    include_optional: bool,
) -> Vec<MissingDependency> {
    let mut unmet: Vec<MissingDependency> = Vec::new();
    for (index, item) in staged.iter().enumerate() {
        let optional_wanted = include_optional && index == 0;
        for dependency in &item.jar.dependencies {
            let required = dependency.kind == DependencyKind::Required;
            if !(required || optional_wanted && dependency.kind == DependencyKind::Optional) {
                continue;
            }
            let id = dependency.mod_id.to_ascii_lowercase();
            if provided.contains(&id) || staged.iter().any(|s| s.provides(&id)) {
                continue;
            }
            match unmet.iter_mut().find(|m| m.mod_id == id) {
                Some(existing) => existing.required |= required,
                None => unmet.push(MissingDependency {
                    mod_id: id,
                    required,
                    needed_by: item.name.clone(),
                }),
            }
        }
    }
    unmet.sort_by_key(|m| !m.required);
    unmet
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn prepare_mod_install(
    base_dir: String,
    instance_name: String,
    platform: Platform,
    project_id: String,
    version_id: String,
    include_optional: bool,
    replace_file: Option<String>,
) -> CmdResult<InstallPlan> {
    if let Some(file) = &replace_file {
        validate_file_name(file)?;
    }
    let config = load_config(Path::new(&base_dir), &instance_name).await?;
    let loader = LoaderKind::from(&config.loader_type);
    let mod_loader = loader.mod_loader();
    let browser = browser().await?;
    let resolved = browser
        .resolve_dependencies(
            platform,
            &project_id,
            &version_id,
            &config.version_id,
            &mod_loader,
            include_optional,
        )
        .await?;
    let mc = minecraft_dir(Path::new(&base_dir), &instance_name)?;
    let mods_dir = mc.join("mods");
    let id = uuid::Uuid::new_v4().to_string();
    let stage_path = mc.join(format!(".mod-install-{id}"));
    tokio::fs::create_dir(&stage_path).await?;
    let stage = Staging(stage_path);

    let scan_dir = mods_dir.clone();
    let (locals, local_provided) = tokio::task::spawn_blocking(move || -> CmdResult<_> {
        let locals = scan_local_mods(&scan_dir)?;
        let provided: Vec<(String, Vec<String>)> = locals
            .iter()
            .filter(|local| !is_disabled(&local.file_name))
            .map(|local| {
                let jar = jar_dependencies(&scan_dir.join(&local.file_name)).unwrap_or_default();
                (local.file_name.clone(), jar.provided)
            })
            .collect();
        Ok((locals, provided))
    })
    .await
    .map_err(|e| problem(e.to_string()))??;
    if let Some(file) = &replace_file {
        if !locals.iter().any(|local| local.file_name == *file) {
            return Err(CmdError::launcher_code("mod_not_found", &[("name", file)]));
        }
    }

    let mut staged: Vec<Staged> = Vec::new();
    for item in &resolved {
        if file_taken(&staged, &item.file.file_name) {
            return Err(problem(format!(
                "Invalid or duplicate mod filename: {}",
                item.file.file_name
            )));
        }
        let next = stage_file(&stage.0, platform, item).await?;
        if staged.iter().any(|s| s.mod_id == next.mod_id) {
            return Err(problem(format!("Duplicate mod ID: {}", next.mod_id)));
        }
        staged.push(next);
    }

    let main_id = staged[0].mod_id.clone();
    let main_hash = {
        let path = stage.0.join(&staged[0].file_name);
        tokio::task::spawn_blocking(move || sha256_file(&path))
            .await
            .map_err(|e| problem(e.to_string()))??
    };
    let replaces = replaced_files(&locals, &main_id, &main_hash, replace_file.as_deref());

    let runtime = runtime_mod_ids(loader);
    let mut provided: HashSet<String> = runtime.iter().map(|id| id.to_string()).collect();
    for (file, ids) in &local_provided {
        if !replaces.contains(file) {
            provided.extend(ids.iter().map(|id| id.to_ascii_lowercase()));
        }
    }
    let mut attempted = HashSet::new();
    let mut missing = Vec::new();
    loop {
        let unmet: Vec<MissingDependency> =
            unmet_dependencies(&staged, &provided, include_optional)
                .into_iter()
                .filter(|m| !attempted.contains(&m.mod_id))
                .collect();
        if unmet.is_empty() {
            break;
        }
        for dependency in unmet {
            attempted.insert(dependency.mod_id.clone());
            if staged.iter().any(|s| s.provides(&dependency.mod_id)) {
                continue;
            }
            let found = attempted.len() <= MAX_PROVIDER_LOOKUPS
                && find_provider(
                    &browser,
                    platform,
                    &dependency.mod_id,
                    &config.version_id,
                    &mod_loader,
                    &stage.0,
                    &mut staged,
                )
                .await;
            if !found {
                missing.push(dependency);
            }
        }
    }
    missing.sort_by_key(|m| !m.required);

    let stage_dir = stage.0.clone();
    let prepared = tokio::task::spawn_blocking(move || -> CmdResult<PreparedInstall> {
        let mut items = Vec::new();
        let mut digests = Vec::new();
        for (index, item) in staged.into_iter().enumerate() {
            let hash = sha256_file(&stage_dir.join(&item.file_name))?;
            let main = index == 0;
            let (installed, conflict) = if main {
                main_state(&item.file_name, &hash, &item.mod_id, &locals, &replaces)
            } else {
                local_state(&item.file_name, &hash, &item.mod_id, &locals)
            };
            items.push(PlanItem {
                name: item.name,
                version: item.version,
                file_name: item.file_name,
                dependency: !main,
                installed,
                conflict,
                replaces: if main { replaces.clone() } else { Vec::new() },
            });
            digests.push(hash);
        }
        Ok(PreparedInstall {
            stage,
            base_dir,
            instance: instance_name,
            mc: config.version_id,
            loader,
            items,
            digests,
            locals,
            created: Instant::now(),
        })
    })
    .await
    .map_err(|e| problem(e.to_string()))??;
    let result = InstallPlan {
        id: id.clone(),
        items: prepared.items.clone(),
        missing,
    };
    let mut store = plans()?;
    store.retain(|_, plan| plan.created.elapsed() < Duration::from_secs(1800));
    if store.len() >= 8 {
        if let Some(oldest) = store
            .iter()
            .min_by_key(|(_, p)| p.created)
            .map(|(key, _)| key.clone())
        {
            store.remove(&oldest);
        }
    }
    store.insert(id, prepared);
    Ok(result)
}

/// Installed files the selected mod supersedes: every copy with its mod ID, and the file
/// being updated. An enabled copy identical to the download stays.
fn replaced_files(
    locals: &[LocalMod],
    mod_id: &str,
    hash: &str,
    replace_file: Option<&str>,
) -> Vec<String> {
    let mut files: Vec<String> = locals
        .iter()
        .filter(|local| {
            local.mod_id.as_deref() == Some(mod_id) || Some(local.file_name.as_str()) == replace_file
        })
        .filter(|local| local.sha256 != hash || is_disabled(&local.file_name))
        .map(|local| local.file_name.clone())
        .collect();
    files.sort();
    files
}

fn main_state(
    file_name: &str,
    hash: &str,
    mod_id: &str,
    locals: &[LocalMod],
    replaces: &[String],
) -> (bool, Option<String>) {
    let installed = locals.iter().any(|local| {
        local.sha256 == hash
            && local.mod_id.as_deref() == Some(mod_id)
            && !is_disabled(&local.file_name)
    });
    let conflict = locals
        .iter()
        .filter(|local| !replaces.contains(&local.file_name))
        .find(|local| {
            local.sha256 != hash
                && (local.file_name.eq_ignore_ascii_case(file_name)
                    || local.file_name.eq_ignore_ascii_case(&format!("{file_name}.disabled")))
        })
        .map(|local| local.file_name.clone());
    (installed, conflict)
}

fn local_state(
    file_name: &str,
    hash: &str,
    mod_id: &str,
    locals: &[LocalMod],
) -> (bool, Option<String>) {
    match hexomc_lib::match_local(file_name, hash, mod_id, locals) {
        hexomc_lib::LocalMatch::NotInstalled => (false, None),
        hexomc_lib::LocalMatch::Installed => (true, None),
        hexomc_lib::LocalMatch::Conflict(_)
            if locals.iter().any(|local| {
                local.mod_id.as_deref() == Some(mod_id) && !is_disabled(&local.file_name)
            }) =>
        {
            (true, None)
        }
        hexomc_lib::LocalMatch::Conflict(file) => (false, Some(file)),
    }
}

#[tauri::command]
pub fn discard_mod_install(plan_id: String) -> CmdResult<()> {
    plans()?.remove(&plan_id);
    Ok(())
}

fn commit(plan: &PreparedInstall, dir: &Path) -> CmdResult<InstalledContent> {
    commit_with(plan, dir, |source, dest| std::fs::hard_link(source, dest))
}

fn commit_with(
    plan: &PreparedInstall,
    dir: &Path,
    mut link: impl FnMut(&Path, &Path) -> std::io::Result<()>,
) -> CmdResult<InstalledContent> {
    let _lock = COMMIT
        .lock()
        .map_err(|_| problem("Installation lock is unavailable."))?;
    if scan_local_mods(dir)? != plan.locals {
        return Err(problem(
            "The installed mods changed. Prepare the installation again.",
        ));
    }
    if plan.items.iter().any(|item| item.conflict.is_some()) {
        return Err(problem(
            "Resolve the listed mod conflicts before installing.",
        ));
    }
    for (item, hash) in plan.items.iter().zip(&plan.digests) {
        if sha256_file(&plan.stage.0.join(&item.file_name))? != *hash {
            return Err(problem(
                "A prepared file changed. Prepare the installation again.",
            ));
        }
    }
    std::fs::create_dir_all(dir)?;
    let aside = plan.stage.0.join(".replaced");
    let mut moved: Vec<String> = Vec::new();
    let mut created: Vec<PathBuf> = Vec::new();
    let result = (|| -> std::io::Result<()> {
        for file in plan.items.iter().flat_map(|item| &item.replaces) {
            std::fs::create_dir_all(&aside)?;
            std::fs::rename(dir.join(file), aside.join(file))?;
            moved.push(file.clone());
        }
        for item in plan.items.iter().filter(|item| !item.installed) {
            let dest = dir.join(&item.file_name);
            link(&plan.stage.0.join(&item.file_name), &dest)?;
            created.push(dest);
        }
        Ok(())
    })();
    if let Err(error) = result {
        let mut rollback_errors = Vec::new();
        for path in created {
            if let Err(e) = std::fs::remove_file(&path) {
                rollback_errors.push(format!("{}: {e}", path_string(&path)));
            }
        }
        for file in moved {
            if let Err(e) = std::fs::rename(aside.join(&file), dir.join(&file)) {
                rollback_errors.push(format!("{file}: {e}"));
            }
        }
        return Err(problem(format!(
            "Installation failed: {error}. {}",
            rollback_errors.join("; ")
        )));
    }
    let main = &plan.items[0];
    let file_name = if main.installed {
        plan.locals
            .iter()
            .find(|item| item.sha256 == plan.digests[0] && !is_disabled(&item.file_name))
            .map(|item| item.file_name.clone())
            .unwrap_or_else(|| main.file_name.clone())
    } else {
        main.file_name.clone()
    };
    Ok(InstalledContent {
        path: path_string(&dir.join(&file_name)),
        file_name,
    })
}

#[tauri::command]
pub async fn commit_mod_install(
    state: tauri::State<'_, AppState>,
    plan_id: String,
) -> CmdResult<InstalledContent> {
    let plan = plans()?
        .remove(&plan_id)
        .ok_or_else(|| problem("Installation plan expired. Prepare it again."))?;
    if plan.created.elapsed() >= Duration::from_secs(1800) {
        return Err(problem("Installation plan expired. Prepare it again."));
    }
    if state.is_running(&plan.instance)? {
        return Err(problem("Close the game before installing mods."));
    }
    let config = load_config(Path::new(&plan.base_dir), &plan.instance).await?;
    if config.version_id != plan.mc || LoaderKind::from(&config.loader_type) != plan.loader {
        return Err(problem(
            "The instance version changed. Prepare the installation again.",
        ));
    }
    let dir = minecraft_dir(Path::new(&plan.base_dir), &plan.instance)?.join("mods");
    tokio::task::spawn_blocking(move || commit(&plan, &dir))
        .await
        .map_err(|e| problem(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use super::*;

    fn prepared() -> (Staging, PreparedInstall, PathBuf) {
        let root = Staging(
            std::env::temp_dir().join(format!("hexo-install-test-{}", uuid::Uuid::new_v4())),
        );
        std::fs::create_dir(&root.0).unwrap();
        let stage = Staging(root.0.join("stage"));
        std::fs::create_dir(&stage.0).unwrap();
        let mut items = Vec::new();
        let mut digests = Vec::new();
        for name in ["main.jar", "lib.jar"] {
            std::fs::write(stage.0.join(name), name).unwrap();
            digests.push(sha256_file(&stage.0.join(name)).unwrap());
            items.push(PlanItem {
                name: name.into(),
                file_name: name.into(),
                version: "1".into(),
                dependency: name != "main.jar",
                installed: false,
                conflict: None,
                replaces: Vec::new(),
            });
        }
        let dir = root.0.join("mods");
        let plan = PreparedInstall {
            stage,
            base_dir: String::new(),
            instance: String::new(),
            mc: String::new(),
            loader: LoaderKind::Fabric,
            items,
            digests,
            locals: vec![],
            created: Instant::now(),
        };
        (root, plan, dir)
    }

    fn local(file_name: &str, sha256: &str, mod_id: &str) -> LocalMod {
        LocalMod {
            file_name: file_name.into(),
            sha256: sha256.into(),
            mod_id: Some(mod_id.into()),
        }
    }

    #[test]
    fn an_installed_dependency_version_is_kept() {
        let enabled = [local("fabric-api-0.100.jar", "old", "fabric-api")];
        assert_eq!(
            local_state("fabric-api-0.110.jar", "new", "fabric-api", &enabled),
            (true, None)
        );
        let disabled = [local("fabric-api-0.100.jar.disabled", "old", "fabric-api")];
        assert_eq!(
            local_state("fabric-api-0.110.jar", "new", "fabric-api", &disabled),
            (false, Some("fabric-api-0.100.jar.disabled".into()))
        );
    }

    #[test]
    fn a_selected_mod_replaces_its_other_versions() {
        let locals = [
            local("sodium-0.5.jar", "old", "sodium"),
            local("sodium-0.4.jar.disabled", "older", "sodium"),
            local("other.jar", "x", "other"),
        ];
        let replaces = replaced_files(&locals, "sodium", "new", None);
        assert_eq!(replaces, ["sodium-0.4.jar.disabled", "sodium-0.5.jar"]);
        assert_eq!(
            main_state("sodium-0.6.jar", "new", "sodium", &locals, &replaces),
            (false, None)
        );

        let same = [local("sodium-0.6.jar", "new", "sodium")];
        assert!(replaced_files(&same, "sodium", "new", None).is_empty());
        assert_eq!(main_state("sodium-0.6.jar", "new", "sodium", &same, &[]), (true, None));

        let renamed = [local("custom-name.jar", "old", "renamed")];
        assert_eq!(
            replaced_files(&renamed, "sodium", "new", Some("custom-name.jar")),
            ["custom-name.jar"]
        );

        let clash = [local("sodium-0.6.jar", "other", "unrelated")];
        assert_eq!(
            main_state("sodium-0.6.jar", "new", "sodium", &clash, &[]),
            (false, Some("sodium-0.6.jar".into()))
        );
    }

    #[test]
    fn commit_replaces_old_versions_and_restores_them_on_failure() {
        let (_root, mut plan, dir) = prepared();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("main-old.jar"), b"old").unwrap();
        std::fs::write(dir.join("main.jar.disabled"), b"older").unwrap();
        plan.locals = scan_local_mods(&dir).unwrap();
        plan.items[0].replaces = vec!["main-old.jar".into(), "main.jar.disabled".into()];

        let failed = commit_with(&plan, &dir, |source, dest| {
            if dest.ends_with("lib.jar") {
                return Err(std::io::Error::other("disk full"));
            }
            std::fs::hard_link(source, dest)
        });
        assert!(failed.is_err());
        assert_eq!(std::fs::read(dir.join("main-old.jar")).unwrap(), b"old");
        assert_eq!(std::fs::read(dir.join("main.jar.disabled")).unwrap(), b"older");
        assert!(!dir.join("main.jar").exists());

        commit(&plan, &dir).unwrap();
        assert!(!dir.join("main-old.jar").exists());
        assert!(!dir.join("main.jar.disabled").exists());
        assert_eq!(std::fs::read(dir.join("main.jar")).unwrap(), b"main.jar");
        assert_eq!(std::fs::read(dir.join("lib.jar")).unwrap(), b"lib.jar");
    }

    #[test]
    fn missing_jar_dependencies_skip_provided_ids_and_keep_the_strongest_need() {
        let staged = |name: &str, provided: &[&str], needs: &[(&str, DependencyKind)]| Staged {
            project: name.into(),
            file_name: format!("{name}.jar"),
            mod_id: name.into(),
            name: name.into(),
            version: "1".into(),
            jar: JarDependencies {
                provided: provided.iter().map(|id| id.to_string()).collect(),
                dependencies: needs
                    .iter()
                    .map(|(id, kind)| hexomc_lib::ModDependency {
                        mod_id: id.to_string(),
                        version: None,
                        kind: *kind,
                    })
                    .collect(),
            },
        };
        let items = [
            staged(
                "addon",
                &["addon", "twinstar"],
                &[
                    ("ldlib2", DependencyKind::Optional),
                    ("ae2", DependencyKind::Required),
                    ("ae2wtlib", DependencyKind::Optional),
                    ("minecraft", DependencyKind::Required),
                    ("gone", DependencyKind::Incompatible),
                ],
            ),
            staged(
                "engine",
                &["engine"],
                &[("LDLib2", DependencyKind::Required), ("viewer", DependencyKind::Optional)],
            ),
            staged("ae2", &["ae2"], &[]),
        ];
        let provided = HashSet::from(["minecraft".to_string()]);

        let unmet = unmet_dependencies(&items, &provided, false);
        assert_eq!(unmet.len(), 1);
        assert_eq!(unmet[0].mod_id, "ldlib2");
        assert!(unmet[0].required);

        let unmet = unmet_dependencies(&items, &provided, true);
        let ids: Vec<_> = unmet.iter().map(|m| (m.mod_id.as_str(), m.required)).collect();
        assert_eq!(ids, [("ldlib2", true), ("ae2wtlib", false)]);
    }

    #[test]
    fn mod_id_queries_try_the_stem_and_spaced_forms() {
        assert_eq!(mod_id_queries("ldlib2"), ["ldlib2", "ldlib"]);
        assert_eq!(mod_id_queries("lumina_multiblock"), ["lumina_multiblock", "lumina multiblock"]);
        assert_eq!(mod_id_queries("jei"), ["jei"]);
    }

    #[test]
    fn commit_installs_all_files_and_rejects_a_changed_mods_folder() {
        let (_root, plan, dir) = prepared();
        commit(&plan, &dir).unwrap();
        assert_eq!(std::fs::read(dir.join("main.jar")).unwrap(), b"main.jar");
        assert_eq!(std::fs::read(dir.join("lib.jar")).unwrap(), b"lib.jar");
        assert!(commit(&plan, &dir).is_err());
    }

    #[test]
    fn changed_staged_files_never_reach_the_mods_folder() {
        let (_root, plan, dir) = prepared();
        std::fs::write(plan.stage.0.join("lib.jar"), b"changed").unwrap();
        assert!(commit(&plan, &dir).is_err());
        assert!(!dir.exists());
    }

    #[test]
    fn failed_commit_rolls_back_only_new_files() {
        let (_root, plan, dir) = prepared();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("keep.txt"), b"keep").unwrap();
        let result = commit_with(&plan, &dir, |source, dest| {
            if dest.ends_with("lib.jar") {
                std::fs::write(dest, b"external change")?;
            }
            std::fs::hard_link(source, dest)
        });
        assert!(result.is_err());
        assert!(!dir.join("main.jar").exists());
        assert_eq!(
            std::fs::read(dir.join("lib.jar")).unwrap(),
            b"external change"
        );
        assert_eq!(std::fs::read(dir.join("keep.txt")).unwrap(), b"keep");
    }
}
