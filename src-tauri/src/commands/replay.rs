use std::path::{Path, PathBuf};
use std::sync::Mutex;

use hexomc_lib::dir_size;
use mc_replay_lib::editor_server::{self, EditorServerConfig, EditorServerHandle, PreviewRegistry};
use serde::Serialize;
use tauri::{AppHandle, Manager, State};

use super::{instance_dir, minecraft_dir, path_string};
use crate::error::{CmdError, CmdResult};
use crate::replay_preview::ReplayPreviewManager;
use crate::store::launcher::LauncherConfig;

#[derive(Default)]
pub struct ReplayEditorServer(Mutex<Option<EditorServerHandle>>);

impl ReplayEditorServer {
    #[cfg(test)]
    pub fn ensure_port(&self) -> CmdResult<u16> {
        Ok(self.ensure_started()?.0)
    }

    /// Starts the embedded editor server if not yet running and returns `(port, registry, freshly_spawned)`.
    pub fn ensure_started(&self) -> CmdResult<(u16, PreviewRegistry, bool)> {
        let mut slot = self.0.lock().map_err(|_| {
            CmdError::launcher_code("state_poisoned", &[("what", &"replayEditor")])
        })?;
        if let Some(server) = slot.as_ref() {
            return Ok((server.port(), server.preview_registry(), false));
        }
        let server = editor_server::spawn(EditorServerConfig {
            port: 0,
            static_root: None,
            demo_root: None,
            preview_clients: Some(Vec::new()),
            ..EditorServerConfig::default()
        })?;
        let port = server.port();
        let registry = server.preview_registry();
        *slot = Some(server);
        Ok((port, registry, true))
    }

    pub fn stop(&self) {
        let running = self.0.lock().ok().and_then(|mut slot| slot.take());
        if let Some(mut server) = running {
            let _ = server.stop();
        }
    }
}

#[tauri::command]
pub async fn replay_editor_port(
    app: AppHandle,
    state: State<'_, ReplayEditorServer>,
    preview: State<'_, ReplayPreviewManager>,
) -> CmdResult<u16> {
    let (port, registry, spawned) = state.inner().ensure_started()?;
    preview.on_editor_opened();
    if spawned || preview.registry().is_none() {
        let config = LauncherConfig::load().await.unwrap_or_default();
        preview.attach_registry(&app, registry, &config.replay_preview);
    }
    Ok(port)
}

pub fn stop_replay_editor(app: &AppHandle) {
    if let Some(state) = app.try_state::<ReplayEditorServer>() {
        state.inner().stop();
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ReplayKind {
    Flashback,
    ReplayMod,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayEntry {
    pub name: String,
    pub path: String,
    pub kind: ReplayKind,
    pub size: u64,
    pub modified: u64,
}

fn modified_secs(meta: &std::fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or_default()
}

fn absolute_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        path.to_path_buf()
    } else {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    }
}

fn scan_replays_in_mc(mc_dir: &Path) -> Vec<ReplayEntry> {
    let mut entries = Vec::new();

    // Flashback: .minecraft/flashback/replays/*.zip (and unpacked folders containing metadata.json)
    let flashback_dir = mc_dir.join("flashback").join("replays");
    if let Ok(read_dir) = std::fs::read_dir(&flashback_dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_file() && name.to_ascii_lowercase().ends_with(".zip") {
                entries.push(ReplayEntry {
                    name,
                    path: path_string(&absolute_path(&path)),
                    kind: ReplayKind::Flashback,
                    size: meta.len(),
                    modified: modified_secs(&meta),
                });
            } else if meta.is_dir() && path.join("metadata.json").is_file() {
                entries.push(ReplayEntry {
                    name,
                    path: path_string(&absolute_path(&path)),
                    kind: ReplayKind::Flashback,
                    size: dir_size(&path),
                    modified: modified_secs(&meta),
                });
            }
        }
    }

    // Replay Mod: .minecraft/replay_recordings/*.mcpr
    let replaymod_dir = mc_dir.join("replay_recordings");
    if let Ok(read_dir) = std::fs::read_dir(&replaymod_dir) {
        for entry in read_dir.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_string();
            if !name.to_ascii_lowercase().ends_with(".mcpr") {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            entries.push(ReplayEntry {
                name,
                path: path_string(&absolute_path(&path)),
                kind: ReplayKind::ReplayMod,
                size: meta.len(),
                modified: modified_secs(&meta),
            });
        }
    }

    entries.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.name.cmp(&b.name)));
    entries
}

fn list_replays_sync(base_dir: &Path, instance_name: &str) -> CmdResult<Vec<ReplayEntry>> {
    let inst_dir = instance_dir(base_dir, instance_name)?;
    if !inst_dir.is_dir() {
        return Err(CmdError::instance_not_found(instance_name));
    }
    let mc_dir = minecraft_dir(base_dir, instance_name)?;
    Ok(scan_replays_in_mc(&mc_dir))
}

#[tauri::command]
pub async fn list_instance_replays(
    base_dir: String,
    instance_name: String,
) -> CmdResult<Vec<ReplayEntry>> {
    let base = PathBuf::from(&base_dir);
    // Validate early before spawning blocking work.
    let _ = instance_dir(&base, &instance_name)?;
    tokio::task::spawn_blocking(move || list_replays_sync(&base, &instance_name))
        .await
        .map_err(|e| CmdError::launcher(e.to_string()))?
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::time::{Duration, SystemTime};

    use super::*;

    fn temp_base(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hexo-replay-{}-{}-{}",
            label,
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_file_with_mtime(path: &Path, bytes: &[u8], secs_ago: u64) {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        let file = std::fs::File::create(path).unwrap();
        let mut file = file;
        file.write_all(bytes).unwrap();
        let ts = SystemTime::now()
            .checked_sub(Duration::from_secs(secs_ago))
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let _ = file.set_modified(ts);
    }

    #[test]
    fn list_replays_scans_both_formats_and_sorts_newest_first() {
        let base = temp_base("scan");
        let mc = base.join("instance").join("MyPack").join(".minecraft");

        let old_mcpr = mc.join("replay_recordings").join("old_clip.mcpr");
        let mid_fb_zip = mc.join("flashback").join("replays").join("mid_session.zip");
        let new_mcpr = mc.join("replay_recordings").join("newest.mcpr");
        let ignored_txt = mc.join("flashback").join("replays").join("notes.txt");
        let ignored_dir = mc.join("flashback").join("replays").join("cache");
        let unpacked_fb = mc
            .join("flashback")
            .join("replays")
            .join("unpacked_clip")
            .join("metadata.json");

        write_file_with_mtime(&old_mcpr, b"1234", 300);
        write_file_with_mtime(&mid_fb_zip, b"12345678", 120);
        write_file_with_mtime(&new_mcpr, b"12", 10);
        write_file_with_mtime(&ignored_txt, b"ignore", 5);
        std::fs::create_dir_all(&ignored_dir).unwrap();
        write_file_with_mtime(&unpacked_fb, b"{}", 60);

        let list = list_replays_sync(&base, "MyPack").unwrap();
        assert_eq!(list.len(), 4);

        // Verify Flashback unpacked folder + zip + ReplayMod mcpr are detected and non-replays ignored.
        assert!(list.iter().all(|e| Path::new(&e.path).is_absolute()));
        assert!(!list.iter().any(|e| e.name == "notes.txt" || e.name == "cache"));

        // Verify descending modified time order.
        for pair in list.windows(2) {
            assert!(
                pair[0].modified >= pair[1].modified,
                "expected newest-first sort: {:?} before {:?}",
                pair[0],
                pair[1]
            );
        }

        let by_name: std::collections::HashMap<_, _> =
            list.iter().map(|e| (e.name.as_str(), e)).collect();
        assert_eq!(by_name["newest.mcpr"].kind, ReplayKind::ReplayMod);
        assert_eq!(by_name["newest.mcpr"].size, 2);
        assert_eq!(by_name["mid_session.zip"].kind, ReplayKind::Flashback);
        assert_eq!(by_name["mid_session.zip"].size, 8);
        assert_eq!(by_name["old_clip.mcpr"].kind, ReplayKind::ReplayMod);
        assert_eq!(by_name["old_clip.mcpr"].size, 4);
        assert_eq!(by_name["unpacked_clip"].kind, ReplayKind::Flashback);
        assert_eq!(by_name["unpacked_clip"].size, 2);

        // Verify serde serializes kind as "flashback" / "replaymod"
        let json = serde_json::to_value(&by_name["mid_session.zip"]).unwrap();
        assert_eq!(json["kind"], "flashback");
        let json_rm = serde_json::to_value(&by_name["newest.mcpr"]).unwrap();
        assert_eq!(json_rm["kind"], "replaymod");

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn list_replays_returns_empty_when_replay_dirs_absent() {
        let base = temp_base("empty");
        std::fs::create_dir_all(base.join("instance").join("Fresh").join(".minecraft")).unwrap();
        let list = list_replays_sync(&base, "Fresh").unwrap();
        assert!(list.is_empty());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn list_replays_rejects_invalid_and_missing_instances() {
        let base = temp_base("errors");

        let bad = list_replays_sync(&base, "../escape").unwrap_err();
        assert_eq!(bad.kind, "launcher");
        assert_eq!(bad.code.as_deref(), Some("invalid_instance_name"));

        let missing = list_replays_sync(&base, "DoesNotExist").unwrap_err();
        assert_eq!(missing.kind, "instanceNotFound");
        assert_eq!(missing.code.as_deref(), Some("instance_not_found"));

        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn replay_editor_server_reuses_port_allows_tauri_cors_and_stops() {
        let state = ReplayEditorServer::default();
        let port1 = state.ensure_port().unwrap();
        assert!(port1 > 0);
        let port2 = state.ensure_port().unwrap();
        assert_eq!(port1, port2);

        // Probe GET /api/status with https://tauri.localhost Origin header
        let mut stream = TcpStream::connect(("127.0.0.1", port1)).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        stream
            .write_all(
                b"GET /api/status HTTP/1.1\r\nHost: 127.0.0.1\r\nOrigin: https://tauri.localhost\r\nConnection: close\r\n\r\n",
            )
            .unwrap();
        let mut resp = String::new();
        stream.read_to_string(&mut resp).unwrap();
        assert!(
            resp.starts_with("HTTP/1.1 200 OK"),
            "unexpected HTTP status: {resp}"
        );
        assert!(
            resp.to_ascii_lowercase()
                .contains("access-control-allow-origin: https://tauri.localhost"),
            "missing tauri.localhost CORS header: {resp}"
        );

        // Stopping must close the listening port.
        state.stop();
        assert!(TcpStream::connect_timeout(
            &std::net::SocketAddr::from(([127, 0, 0, 1], port1)),
            Duration::from_millis(200),
        )
        .is_err());
    }
}
