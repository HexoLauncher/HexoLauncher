pub mod config;
pub mod fsutil;
pub mod idle;
pub mod install;
pub mod orphan;
pub mod spec;

use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use hexomc_lib::{launch_with_output, GameProcess, LaunchOptions, OutputFn, OutputKind, OutputLine};
use mc_replay_lib::editor_server::{PreviewProvider, PreviewRegistry};
use mc_replay_lib::preview_clients::{self, PreviewClient, PreviewNeed};
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager};
use tokio::sync::watch;

use crate::commands::instance::load_config;
use crate::commands::java::{java_not_found, resolve_instance_java};
use crate::commands::launch::{tuned_jvm_args, windowless_java};
use crate::commands::{minecraft_dir, process};
use crate::error::{CmdError, CmdResult};
use crate::store::launcher::{LauncherConfig, ManualPreviewClient, ReplayPreviewConfig, ReplayPreviewMode};
use crate::store::now_secs;

use self::config::{offline_uuid, pick_free_port, write_bridge_properties, PREVIEW_PLAYER_NAME, RESERVED_MANUAL_PORTS};
use self::idle::{IdleTimer, SystemClock};
use self::install::{
    ensure_bridge_current, import_shaderpacks, install_preview_instance, iris_needs_sync,
    is_spec_installed, remove_preview_instance, sync_iris,
};
use self::orphan::{clear_orphan_record, clear_orphan_record_sync, save_orphan_record, OrphanRecord};
use self::spec::{
    effective_memory_mb, resolve_spec, spec_by_id, supported_versions_summary, PreviewSpec,
    PreviewSpecInfo, BRIDGE_API_VERSION, SPECS,
};

/// Emitted whenever the managed replay preview lifecycle changes (install prompt, progress,
/// starting, ready, unsupported, error, idle).
pub const EVENT_REPLAY_PREVIEW_STATE: &str = "nolauncher://replay-preview-state";

/// Window label of the standalone replay editor window.
pub const REPLAY_EDITOR_WINDOW_LABEL: &str = "replay-editor";

/// Default readiness timeout waiting for the preview client bridge HTTP server to report ready.
const READY_TIMEOUT: Duration = Duration::from_secs(180);
const READY_POLL_INTERVAL: Duration = Duration::from_millis(500);
const MAX_PREVIEW_LOG_LINES: usize = 300;
const ERROR_LOG_TAIL_LINES: usize = 30;
/// How long stopping a preview waits for the killed JVM to really exit.
const STOP_EXIT_TIMEOUT: Duration = Duration::from_secs(15);
const STOP_EXIT_POLL: Duration = Duration::from_millis(25);

#[derive(Debug, Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum ReplayPreviewPhase {
    Idle,
    #[serde(rename_all = "camelCase")]
    InstallRequired {
        spec_id: String,
        backend: String,
        mc_version: String,
        display_name: String,
        estimated_download_mb: u32,
    },
    #[serde(rename_all = "camelCase")]
    Installing {
        spec_id: String,
        done: usize,
        total: usize,
        message: String,
    },
    #[serde(rename_all = "camelCase")]
    Starting {
        spec_id: String,
        message: String,
    },
    #[serde(rename_all = "camelCase")]
    Ready {
        spec_id: String,
        address: String,
        port: u16,
    },
    #[serde(rename_all = "camelCase")]
    Unsupported {
        backend: String,
        minecraft: Option<String>,
        reason: String,
    },
    #[serde(rename_all = "camelCase")]
    Error {
        spec_id: Option<String>,
        message: String,
        log_tail: Vec<String>,
    },
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ReplayPreviewStatusDto {
    pub mode: ReplayPreviewMode,
    pub idle_timeout_minutes: u32,
    pub phase: ReplayPreviewPhase,
    pub active_spec_id: Option<String>,
    pub specs: Vec<PreviewSpecInfo>,
}

struct RunningPreview {
    spec: &'static PreviewSpec,
    port: u16,
    pid: u32,
    proc_start: u64,
    process: GameProcess,
    log_tail: Arc<Mutex<VecDeque<String>>>,
}

impl RunningPreview {
    fn is_running(&mut self) -> bool {
        match self.process.try_wait() {
            Ok(None) => true,
            Ok(Some(_)) | Err(_) => false,
        }
    }

    fn kill_now(&mut self) {
        let _ = self.process.child_mut().start_kill();
        if self.pid > 0 {
            let _ = process::kill(self.pid, self.proc_start);
        }
    }

    /// True once the process has really exited (or can no longer be queried).
    fn has_exited(&mut self) -> bool {
        !self.is_running()
    }

    fn tail_lines(&self, count: usize) -> Vec<String> {
        let guard = self.log_tail.lock().unwrap_or_else(|e| e.into_inner());
        let start = guard.len().saturating_sub(count);
        guard.iter().skip(start).cloned().collect()
    }
}

struct ManagerInner {
    mode: ReplayPreviewMode,
    idle_timeout_minutes: u32,
    running: Option<RunningPreview>,
    starting_spec: Option<&'static str>,
    installing_spec: Option<&'static str>,
    cancel_tx: Option<watch::Sender<bool>>,
    pending_need: Option<PreviewNeed>,
    phase: ReplayPreviewPhase,
    idle: IdleTimer<SystemClock>,
    registry: Option<PreviewRegistry>,
    /// Last applied `ReplayPreviewConfig::install_iris`, to detect changes on config save.
    iris_enabled: bool,
}

impl Default for ManagerInner {
    fn default() -> Self {
        Self {
            mode: ReplayPreviewMode::Auto,
            idle_timeout_minutes: 5,
            running: None,
            starting_spec: None,
            installing_spec: None,
            cancel_tx: None,
            pending_need: None,
            phase: ReplayPreviewPhase::Idle,
            idle: IdleTimer::new(SystemClock),
            registry: None,
            iris_enabled: false,
        }
    }
}

/// Manages on-demand preview instances completely isolated from `AppState::running`
/// (player games, playtime tracking, pre/post hooks, crash analysis, and in-game UI).
#[derive(Default)]
pub struct ReplayPreviewManager {
    inner: Mutex<ManagerInner>,
}

impl ReplayPreviewManager {
    /// Attaches an `editor_server` registry and configures it according to `config`.
    pub fn attach_registry(
        &self,
        app: &AppHandle,
        registry: PreviewRegistry,
        config: &ReplayPreviewConfig,
    ) {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.registry = Some(registry.clone());
            inner.mode = config.mode;
            inner.idle_timeout_minutes = config.idle_timeout_minutes;
            inner.iris_enabled = config.install_iris;
        }
        self.apply_config(app, config);
    }

    /// Applies updated `ReplayPreviewConfig` immediately (switching Auto <-> Manual or
    /// updating idle shutdown minutes).
    pub fn apply_config(&self, app: &AppHandle, config: &ReplayPreviewConfig) {
        let (registry, should_stop, idle_rearm, iris_changed) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let prev_mode = inner.mode;
            let iris_changed = inner.iris_enabled != config.install_iris;
            inner.iris_enabled = config.install_iris;
            inner.mode = config.mode;
            inner.idle_timeout_minutes = config.idle_timeout_minutes;

            let should_stop = prev_mode == ReplayPreviewMode::Auto
                && config.mode == ReplayPreviewMode::Manual;
            let idle_rearm = if config.mode == ReplayPreviewMode::Auto && inner.running.is_some() {
                inner
                    .idle
                    .update_timeout(Duration::from_secs(u64::from(config.idle_timeout_minutes) * 60))
            } else {
                None
            };
            (inner.registry.clone(), should_stop, idle_rearm, iris_changed)
        };

        if iris_changed {
            // Add or remove the Iris jar of every installed instance (restarting a running one).
            let app = app.clone();
            tauri::async_runtime::spawn(async move {
                app.state::<ReplayPreviewManager>().apply_iris_all(&app).await;
            });
        }

        if should_stop {
            self.stop_running_sync(app);
        }

        if let Some(registry) = registry {
            match config.mode {
                ReplayPreviewMode::Auto => {
                    let active_client = {
                        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                        if let Some(running) = inner.running.as_mut() {
                            if running.is_running() {
                                Some(running.spec.to_preview_client(format!(
                                    "127.0.0.1:{}",
                                    running.port
                                )))
                            } else {
                                inner.running = None;
                                clear_orphan_record_sync();
                                None
                            }
                        } else {
                            None
                        }
                    };
                    registry.set_clients(active_client.into_iter().collect());
                    registry.set_provider(Some(self.build_provider(app.clone(), registry.clone())));
                }
                ReplayPreviewMode::Manual => {
                    registry.set_provider(None);
                    registry.clear_all_starting();
                    registry.set_clients(manual_clients_table(&config.manual_clients));
                    self.set_phase(app, ReplayPreviewPhase::Idle);
                }
            }
        }

        if let Some((generation, deadline)) = idle_rearm {
            spawn_idle_watchdog(app.clone(), generation, deadline);
        }
    }

    fn build_provider(&self, app: AppHandle, registry: PreviewRegistry) -> PreviewProvider {
        Arc::new(move |need: PreviewNeed| {
            let app_handle = app.clone();
            let reg = registry.clone();
            tauri::async_runtime::spawn(async move {
                app_handle
                    .state::<ReplayPreviewManager>()
                    .handle_provider_need(app_handle.clone(), reg, need)
                    .await;
            });
        })
    }

    /// Invoked by the `editor_server` provider hook whenever the open recording needs a
    /// preview client that is not currently registered or reachable.
    async fn handle_provider_need(
        &self,
        app: AppHandle,
        registry: PreviewRegistry,
        need: PreviewNeed,
    ) {
        let mode = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.mode
        };
        if mode != ReplayPreviewMode::Auto {
            return;
        }

        let Some(spec) = resolve_spec(&need) else {
            let reason = format!(
                "目前自動預覽僅支援 {}，不支援 {} {}",
                supported_versions_summary(),
                need.backend,
                need.minecraft.as_deref().unwrap_or("未知版本")
            );
            registry.clear_starting(&need);
            self.set_phase(
                &app,
                ReplayPreviewPhase::Unsupported {
                    backend: need.backend.clone(),
                    minecraft: need.minecraft.clone(),
                    reason,
                },
            );
            return;
        };

        // If this exact spec is already running and alive, just re-register its address.
        let already_running = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.pending_need = Some(need.clone());
            if let Some(running) = inner.running.as_mut() {
                if running.spec.id == spec.id && running.is_running() {
                    Some((running.spec, running.port))
                } else {
                    None
                }
            } else {
                None
            }
        };
        if let Some((running_spec, port)) = already_running {
            let addr = format!("127.0.0.1:{port}");
            registry.upsert_client(running_spec.to_preview_client(addr.clone()));
            self.set_phase(
                &app,
                ReplayPreviewPhase::Ready {
                    spec_id: running_spec.id.to_string(),
                    address: addr,
                    port,
                },
            );
            return;
        }

        // Avoid duplicate launches/installs if the same spec is already installing or starting.
        {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.installing_spec == Some(spec.id) || inner.starting_spec == Some(spec.id) {
                return;
            }
        }

        let base_dir = match LauncherConfig::load().await.and_then(|c| c.base_dir()) {
            Ok(dir) => dir,
            Err(err) => {
                registry.clear_starting(&need);
                self.set_phase(
                    &app,
                    ReplayPreviewPhase::Error {
                        spec_id: Some(spec.id.to_string()),
                        message: err.message,
                        log_tail: Vec::new(),
                    },
                );
                return;
            }
        };

        if !is_spec_installed(&base_dir, spec) {
            // Do not auto-download without user consent: emit InstallRequired to editor window.
            registry.clear_starting(&need);
            self.set_phase(
                &app,
                ReplayPreviewPhase::InstallRequired {
                    spec_id: spec.id.to_string(),
                    backend: spec.backend.to_string(),
                    mc_version: spec.mc_version.to_string(),
                    display_name: spec.display_name(),
                    estimated_download_mb: spec.estimated_download_mb,
                },
            );
            return;
        }

        // Installed: start immediately in background!
        let _ = self.start_spec(&app, registry, spec, need).await;
    }

    /// Installs `spec_id` on user request, emitting install progress events, and then
    /// automatically starts it if Auto mode is active.
    pub async fn install_spec(&self, app: &AppHandle, spec_id: &str) -> CmdResult<()> {
        let spec = spec_by_id(spec_id)
            .ok_or_else(|| CmdError::launcher(format!("未知的預覽客戶端規格：{spec_id}")))?;
        let base_dir = LauncherConfig::load().await?.base_dir()?;

        let (registry, pending_need) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.installing_spec.is_some() {
                return Err(CmdError::launcher("另一個預覽客戶端正在安裝中"));
            }
            inner.installing_spec = Some(spec.id);
            (inner.registry.clone(), inner.pending_need.clone())
        };

        let need = pending_need.unwrap_or_else(|| spec.as_need());
        if let Some(reg) = registry.as_ref() {
            reg.set_starting(
                need.clone(),
                Some(format!("正在安裝 {} 預覽客戶端…", spec.display_name())),
            );
        }

        let app_for_progress = app.clone();
        let reg_for_progress = registry.clone();
        let need_for_progress = need.clone();
        let spec_id_owned = spec.id.to_string();
        let progress_cb: Arc<dyn Fn(usize, usize, &str) + Send + Sync> =
            Arc::new(move |done, total, msg| {
                if let Some(reg) = reg_for_progress.as_ref() {
                    reg.set_starting(need_for_progress.clone(), Some(msg.to_string()));
                }
                let mgr = app_for_progress.state::<ReplayPreviewManager>();
                mgr.set_phase(
                    &app_for_progress,
                    ReplayPreviewPhase::Installing {
                        spec_id: spec_id_owned.clone(),
                        done,
                        total,
                        message: msg.to_string(),
                    },
                );
            });

        // Already installed and matching the spec (loader, pinned Fabric API, mods): skip the
        // slow re-verification pass and just report a finished install to the frontend.
        let result = if is_spec_installed(&base_dir, spec) {
            progress_cb(100, 100, "預覽實例已安裝且為最新版本");
            Ok(())
        } else {
            install_preview_instance(&base_dir, spec, progress_cb).await
        };

        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.installing_spec = None;
        }

        match result {
            Ok(()) => {
                let should_auto_start = {
                    let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    inner.mode == ReplayPreviewMode::Auto
                };
                if should_auto_start {
                    if let Some(reg) = registry {
                        return self.start_spec(app, reg, spec, need).await;
                    }
                }
                self.set_phase(app, ReplayPreviewPhase::Idle);
                Ok(())
            }
            Err(err) => {
                if let Some(reg) = registry.as_ref() {
                    reg.clear_starting(&need);
                }
                self.set_phase(
                    app,
                    ReplayPreviewPhase::Error {
                        spec_id: Some(spec.id.to_string()),
                        message: format!("安裝失敗：{}", err.message),
                        log_tail: Vec::new(),
                    },
                );
                Err(err)
            }
        }
    }

    /// Starts (or switches to) an installed preview spec, waiting until the bridge HTTP API
    /// reports `ready: true`, then registers its address in `editor_server`.
    pub async fn start_spec(
        &self,
        app: &AppHandle,
        registry: PreviewRegistry,
        spec: &'static PreviewSpec,
        need: PreviewNeed,
    ) -> CmdResult<()> {
        let launcher = LauncherConfig::load().await?;
        let base_dir = launcher.base_dir()?;
        if !is_spec_installed(&base_dir, spec) {
            return Err(CmdError::launcher(format!(
                "預覽實例 {} 尚未安裝",
                spec.display_name()
            )));
        }

        // Stop any existing preview process (enforce at most 1 running preview instance) and
        // cancel any previous startup task before starting the new version.
        self.stop_running_and_wait(app).await;

        // Refresh the configured bridge jar only after the previous preview process has stopped.
        ensure_bridge_current(&base_dir, spec).await?;

        // Same for Iris: add or drop it according to the user setting. A failed download only
        // costs the shader support, never the preview itself.
        let want_iris = launcher.replay_preview.install_iris && spec.iris.is_some();
        if let Err(err) = sync_iris(&base_dir, spec, want_iris).await {
            eprintln!("預覽客戶端 Iris 設定失敗（{}）：{}", spec.id, err.message);
        }

        let (cancel_tx, mut cancel_rx) = watch::channel(false);
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.starting_spec = Some(spec.id);
            inner.cancel_tx = Some(cancel_tx);
            inner.pending_need = Some(need.clone());
        }

        let start_msg = format!("正在啟動 {} 預覽客戶端…", spec.display_name());
        registry.set_starting(need.clone(), Some(start_msg.clone()));
        self.set_phase(
            app,
            ReplayPreviewPhase::Starting {
                spec_id: spec.id.to_string(),
                message: start_msg,
            },
        );

        let launch_result = self
            .spawn_and_wait_ready(app, &base_dir, &registry, spec, &need, &mut cancel_rx)
            .await;

        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.starting_spec == Some(spec.id) {
                inner.starting_spec = None;
                inner.cancel_tx = None;
            }
        }

        match launch_result {
            Ok(port) => {
                let addr = format!("127.0.0.1:{port}");
                registry.upsert_client(spec.to_preview_client(addr.clone()));
                self.set_phase(
                    app,
                    ReplayPreviewPhase::Ready {
                        spec_id: spec.id.to_string(),
                        address: addr,
                        port,
                    },
                );
                // If editor window closed while we were starting up, arm the idle timer now.
                let idle_arm = {
                    let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                    if !inner.idle.is_editor_open() {
                        let timeout = Duration::from_secs(u64::from(inner.idle_timeout_minutes) * 60);
                        Some(inner.idle.on_editor_closed(timeout))
                    } else {
                        None
                    }
                };
                if let Some((generation, deadline)) = idle_arm {
                    spawn_idle_watchdog(app.clone(), generation, deadline);
                }
                Ok(())
            }
            Err(StartFailure::Cancelled) => {
                registry.clear_starting(&need);
                Ok(())
            }
            Err(StartFailure::Failed { message, log_tail }) => {
                self.stop_running_and_wait(app).await;
                registry.clear_starting(&need);
                self.set_phase(
                    app,
                    ReplayPreviewPhase::Error {
                        spec_id: Some(spec.id.to_string()),
                        message: message.clone(),
                        log_tail,
                    },
                );
                Err(CmdError::launcher(message))
            }
        }
    }

    async fn spawn_and_wait_ready(
        &self,
        app: &AppHandle,
        base_dir: &Path,
        registry: &PreviewRegistry,
        spec: &'static PreviewSpec,
        need: &PreviewNeed,
        cancel_rx: &mut watch::Receiver<bool>,
    ) -> Result<u16, StartFailure> {
        let port = pick_free_port(RESERVED_MANUAL_PORTS).map_err(|e| StartFailure::Failed {
            message: e.message,
            log_tail: Vec::new(),
        })?;
        let mc_dir = minecraft_dir(base_dir, spec.id).map_err(|e| StartFailure::Failed {
            message: e.message,
            log_tail: Vec::new(),
        })?;
        write_bridge_properties(&mc_dir, port, true).map_err(|e| StartFailure::Failed {
            message: format!("寫入預覽設定檔失敗：{e}（{}）", mc_dir.display()),
            log_tail: Vec::new(),
        })?;

        let inst_config = load_config(base_dir, spec.id)
            .await
            .map_err(|e| StartFailure::Failed {
                message: e.message,
                log_tail: Vec::new(),
            })?;
        let launcher = LauncherConfig::load()
            .await
            .map_err(|e| StartFailure::Failed {
                message: e.message,
                log_tail: Vec::new(),
            })?;
        let java = resolve_instance_java(inst_config.java_version, "", &launcher.java.path)
            .await
            .map_err(|e| StartFailure::Failed {
                message: e.message,
                log_tail: Vec::new(),
            })?
            .ok_or_else(|| StartFailure::Failed {
                message: java_not_found(inst_config.java_version).message,
                log_tail: Vec::new(),
            })?;

        if *cancel_rx.borrow() {
            return Err(StartFailure::Cancelled);
        }

        let jvm_args = preview_jvm_args(spec, java.version);
        let options = LaunchOptions {
            instance_id: spec.id.to_string(),
            java_path: windowless_java(&java.path),
            player_name: PREVIEW_PLAYER_NAME.to_string(),
            auth_token: None,
            auth_uuid: Some(offline_uuid(PREVIEW_PLAYER_NAME)),
            xuid: None,
            jvm_extra_args: jvm_args,
        };

        let log_tail: Arc<Mutex<VecDeque<String>>> = Arc::new(Mutex::new(VecDeque::new()));
        let log_sink_buf = Arc::clone(&log_tail);
        let output_sink: OutputFn = Arc::new(move |OutputLine { kind, line }| {
            let prefix = match kind {
                OutputKind::Stdout => "[OUT]",
                OutputKind::Stderr => "[ERR]",
            };
            let mut guard = log_sink_buf.lock().unwrap_or_else(|e| e.into_inner());
            guard.push_back(format!("{prefix} {line}"));
            while guard.len() > MAX_PREVIEW_LOG_LINES {
                guard.pop_front();
            }
        });

        // hexomc-lib wipes `<instance>/natives` at launch with an unnamed error. Do it here
        // first, retrying while Windows still reports files as locked, so a failure names the
        // path and a leftover lock from the previous process or a scanner does not abort start.
        let natives_dir = base_dir.join("instance").join(spec.id).join("natives");
        let natives_for_task = natives_dir.clone();
        tokio::task::spawn_blocking(move || fsutil::remove_dir_all_retry(&natives_for_task))
            .await
            .map_err(|e| StartFailure::Failed {
                message: format!("清除 natives 目錄失敗：{e}"),
                log_tail: Vec::new(),
            })?
            .map_err(|e| StartFailure::Failed {
                message: e.message,
                log_tail: Vec::new(),
            })?;

        let process = launch_with_output(&options, base_dir, output_sink)
            .await
            .map_err(|e| StartFailure::Failed {
                message: format!(
                    "啟動預覽客戶端失敗：{e}（實例目錄 {}）",
                    base_dir.join("instance").join(spec.id).display()
                ),
                log_tail: Vec::new(),
            })?;
        let pid = process.id().unwrap_or_default();
        let started_at = now_secs();
        let proc_start = process::start_time(pid).unwrap_or(started_at);

        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.running = Some(RunningPreview {
                spec,
                port,
                pid,
                proc_start,
                process,
                log_tail: Arc::clone(&log_tail),
            });
        }
        save_orphan_record(&OrphanRecord {
            spec_id: spec.id.to_string(),
            pid,
            proc_start,
            port,
            started_at,
        })
        .await;

        // Poll bridge HTTP /status until ok && ready == true (or process exits / timeout / cancel).
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(2))
            .build()
            .map_err(|e| StartFailure::Failed {
                message: format!("建立 HTTP 客戶端失敗：{e}"),
                log_tail: Vec::new(),
            })?;
        let url = format!("http://127.0.0.1:{port}/status");
        let deadline = Instant::now() + READY_TIMEOUT;
        let mut saw_bridge_http = false;

        loop {
            if *cancel_rx.borrow() {
                return Err(StartFailure::Cancelled);
            }

            // Detect early JVM exit so crashes fail immediately instead of waiting 180s.
            let exited = {
                let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
                match inner.running.as_mut() {
                    Some(running) if running.port == port => match running.process.try_wait() {
                        Ok(Some(status)) => Some((status.code(), running.tail_lines(ERROR_LOG_TAIL_LINES))),
                        Ok(None) => None,
                        Err(_) => Some((None, running.tail_lines(ERROR_LOG_TAIL_LINES))),
                    },
                    _ => return Err(StartFailure::Cancelled),
                }
            };
            if let Some((code, tail)) = exited {
                let code_str = code
                    .map(|c| c.to_string())
                    .unwrap_or_else(|| "未知".to_string());
                return Err(StartFailure::Failed {
                    message: format!("預覽客戶端在就緒前異常結束（結束碼 {code_str}）"),
                    log_tail: tail,
                });
            }

            if let Ok(resp) = client.get(&url).send().await {
                if resp.status().is_success() {
                    if let Ok(json) = resp.json::<serde_json::Value>().await {
                        match evaluate_bridge_status(&json) {
                            Some(BridgeStatusCheck::Ready) => return Ok(port),
                            Some(BridgeStatusCheck::Incompatible(message)) => {
                                let tail = {
                                    let guard = log_tail.lock().unwrap_or_else(|e| e.into_inner());
                                    let start = guard.len().saturating_sub(ERROR_LOG_TAIL_LINES);
                                    guard.iter().skip(start).cloned().collect()
                                };
                                return Err(StartFailure::Failed {
                                    message,
                                    log_tail: tail,
                                });
                            }
                            Some(BridgeStatusCheck::NotReady) if !saw_bridge_http => {
                                saw_bridge_http = true;
                                let msg = format!(
                                    "{} 正在載入遊戲與模組…",
                                    spec.display_name()
                                );
                                registry.set_starting(need.clone(), Some(msg.clone()));
                                self.set_phase(
                                    app,
                                    ReplayPreviewPhase::Starting {
                                        spec_id: spec.id.to_string(),
                                        message: msg,
                                    },
                                );
                            }
                            Some(BridgeStatusCheck::NotReady) | None => {}
                        }
                    }
                }
            }

            if Instant::now() >= deadline {
                let tail = {
                    let guard = log_tail.lock().unwrap_or_else(|e| e.into_inner());
                    let start = guard.len().saturating_sub(ERROR_LOG_TAIL_LINES);
                    guard.iter().skip(start).cloned().collect()
                };
                return Err(StartFailure::Failed {
                    message: format!(
                        "等待預覽客戶端就緒逾時（{} 秒）",
                        READY_TIMEOUT.as_secs()
                    ),
                    log_tail: tail,
                });
            }

            tokio::select! {
                _ = tokio::time::sleep(READY_POLL_INTERVAL) => {}
                _ = cancel_rx.changed() => {
                    if *cancel_rx.borrow() {
                        return Err(StartFailure::Cancelled);
                    }
                }
            }
        }
    }

    /// Cancels in-flight startup and kills the running preview process, without waiting for it
    /// to exit. Returns the killed process so the caller can wait for the exit.
    fn stop_running_detach(&self, app: &AppHandle) -> Option<RunningPreview> {
        let (registry, killed) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(tx) = inner.cancel_tx.take() {
                let _ = tx.send(true);
            }
            inner.starting_spec = None;
            inner.idle.clear_deadline();
            let killed = inner.running.take().map(|mut running| {
                running.kill_now();
                running
            });
            (inner.registry.clone(), killed)
        };

        clear_orphan_record_sync();
        if let (Some(reg), Some(running)) = (registry, killed.as_ref()) {
            reg.remove_client(running.spec.id);
            reg.clear_all_starting();
        }
        self.set_phase(app, ReplayPreviewPhase::Idle);
        killed
    }

    /// Stops any currently running preview client and cancels in-flight startup, blocking
    /// (bounded by [`STOP_EXIT_TIMEOUT`]) until the killed process has really exited so its
    /// file locks (natives DLLs, mods, logs) are released.
    pub fn stop_running_sync(&self, app: &AppHandle) {
        if let Some(mut killed) = self.stop_running_detach(app) {
            let deadline = Instant::now() + STOP_EXIT_TIMEOUT;
            while !killed.has_exited() && Instant::now() < deadline {
                std::thread::sleep(STOP_EXIT_POLL);
            }
        }
    }

    /// Async variant of [`Self::stop_running_sync`] for use inside the start/install flows.
    pub async fn stop_running_and_wait(&self, app: &AppHandle) {
        if let Some(mut killed) = self.stop_running_detach(app) {
            let deadline = Instant::now() + STOP_EXIT_TIMEOUT;
            while !killed.has_exited() && Instant::now() < deadline {
                tokio::time::sleep(STOP_EXIT_POLL).await;
            }
        }
    }

    /// Brings Iris of one installed instance in line with the `install_iris` setting. A running
    /// client is stopped for the file change and started again afterwards. Returns whether the
    /// instance's mods folder changed.
    async fn apply_iris_spec(&self, app: &AppHandle, spec: &'static PreviewSpec) -> CmdResult<bool> {
        let launcher = LauncherConfig::load().await?;
        let base_dir = launcher.base_dir()?;
        let enabled = launcher.replay_preview.install_iris;
        if !is_spec_installed(&base_dir, spec) {
            return Err(CmdError::launcher(format!(
                "預覽實例 {} 尚未安裝",
                spec.display_name()
            )));
        }
        if !iris_needs_sync(&base_dir, spec, enabled) {
            return Ok(false);
        }
        let (was_active, registry, need) = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if inner.installing_spec == Some(spec.id) {
                return Err(CmdError::launcher("預覽客戶端正在安裝中，請稍後再試"));
            }
            let active = inner.running.as_ref().is_some_and(|r| r.spec.id == spec.id)
                || inner.starting_spec == Some(spec.id);
            (active, inner.registry.clone(), inner.pending_need.clone())
        };
        if was_active {
            self.stop_running_and_wait(app).await;
        }
        let result = sync_iris(&base_dir, spec, enabled && spec.iris.is_some()).await;
        if was_active && launcher.replay_preview.mode == ReplayPreviewMode::Auto {
            if let Some(registry) = registry {
                let need = need.unwrap_or_else(|| spec.as_need());
                let _ = self.start_spec(app, registry, spec, need).await;
            }
        }
        result
    }

    /// Applies the `install_iris` setting to every installed preview instance.
    async fn apply_iris_all(&self, app: &AppHandle) {
        for spec in SPECS {
            if let Err(err) = self.apply_iris_spec(app, spec).await {
                eprintln!("預覽客戶端 Iris 更新失敗（{}）：{}", spec.id, err.message);
            }
        }
    }

    /// Turns shader support on: persists the setting, then downloads Iris into the already
    /// installed instance `spec_id` and restarts its client if it is running.
    pub async fn install_shaders(&self, app: &AppHandle, spec_id: &str) -> CmdResult<()> {
        let spec = spec_by_id(spec_id)
            .ok_or_else(|| CmdError::launcher(format!("未知的預覽客戶端規格：{spec_id}")))?;
        if spec.iris.is_none() {
            return Err(CmdError::launcher(format!(
                "{} 沒有可用的 Iris 版本",
                spec.display_name()
            )));
        }
        let mut launcher = LauncherConfig::load().await?;
        if !launcher.replay_preview.install_iris {
            launcher.replay_preview.install_iris = true;
            launcher.save().await?;
        }
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.iris_enabled = true;
        }
        self.apply_iris_spec(app, spec).await?;
        Ok(())
    }

    /// Removes an installed preview instance (stopping it first if active).
    pub async fn remove_spec(&self, app: &AppHandle, spec_id: &str) -> CmdResult<()> {
        let spec = spec_by_id(spec_id)
            .ok_or_else(|| CmdError::launcher(format!("未知的預覽客戶端規格：{spec_id}")))?;
        let is_active = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.running.as_ref().is_some_and(|r| r.spec.id == spec.id)
                || inner.starting_spec == Some(spec.id)
        };
        if is_active {
            self.stop_running_sync(app);
        }
        let base_dir = LauncherConfig::load().await?.base_dir()?;
        remove_preview_instance(&base_dir, spec).await?;
        clear_orphan_record().await;
        Ok(())
    }

    /// Marks the replay editor window as open, cancelling any pending idle shutdown timer.
    pub fn on_editor_opened(&self) {
        let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        inner.idle.on_editor_opened();
    }

    /// Marks the replay editor window as closed and arms the configured idle shutdown timer.
    pub fn on_editor_closed(&self, app: &AppHandle) {
        let armed = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let timeout = Duration::from_secs(u64::from(inner.idle_timeout_minutes) * 60);
            let (generation, deadline) = inner.idle.on_editor_closed(timeout);
            let has_work = inner.running.is_some() || inner.starting_spec.is_some();
            has_work.then_some((generation, deadline))
        };
        if let Some((generation, deadline)) = armed {
            spawn_idle_watchdog(app.clone(), generation, deadline);
        }
    }

    /// Called on launcher exit: unconditionally terminates any running preview client.
    pub fn shutdown(&self) {
        let registry = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(tx) = inner.cancel_tx.take() {
                let _ = tx.send(true);
            }
            inner.starting_spec = None;
            inner.idle.clear_deadline();
            if let Some(mut running) = inner.running.take() {
                running.kill_now();
            }
            inner.registry.clone()
        };
        clear_orphan_record_sync();
        if let Some(reg) = registry {
            reg.set_provider(None);
            reg.clear_all_starting();
        }
    }

    pub fn registry(&self) -> Option<PreviewRegistry> {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .registry
            .clone()
    }

    pub fn status_dto(&self, base_dir: &Path, config: &ReplayPreviewConfig) -> ReplayPreviewStatusDto {
        let (phase, active_spec_id) = {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            let active = if let Some(running) = inner.running.as_mut() {
                if running.is_running() {
                    Some(running.spec.id.to_string())
                } else {
                    inner.running = None;
                    clear_orphan_record_sync();
                    None
                }
            } else {
                None
            };
            (inner.phase.clone(), active)
        };
        let specs = SPECS
            .iter()
            .map(|spec| PreviewSpecInfo::from_spec(spec, base_dir, active_spec_id.as_deref()))
            .collect();
        ReplayPreviewStatusDto {
            mode: config.mode,
            idle_timeout_minutes: config.idle_timeout_minutes,
            phase,
            active_spec_id,
            specs,
        }
    }

    fn set_phase(&self, app: &AppHandle, phase: ReplayPreviewPhase) {
        {
            let mut inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.phase = phase.clone();
        }
        let _ = app.emit(EVENT_REPLAY_PREVIEW_STATE, phase);
    }

    fn stop_if_idle_expired(&self, app: &AppHandle, expected_generation: u64) {
        let should_stop = {
            let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
            inner.idle.generation() == expected_generation && inner.idle.is_expired()
        };
        if should_stop {
            self.stop_running_sync(app);
        }
    }
}

enum StartFailure {
    Cancelled,
    Failed {
        message: String,
        log_tail: Vec<String>,
    },
}

#[derive(Debug, PartialEq, Eq)]
enum BridgeStatusCheck {
    NotReady,
    Ready,
    Incompatible(String),
}

fn evaluate_bridge_status(json: &serde_json::Value) -> Option<BridgeStatusCheck> {
    if json["ok"].as_bool() != Some(true) {
        return None;
    }
    match json.get("api_version").and_then(|v| v.as_u64()) {
        Some(v) if v == u64::from(BRIDGE_API_VERSION) => {}
        Some(v) => {
            return Some(BridgeStatusCheck::Incompatible(format!(
                "預覽橋接模組 API 版本不相容（需要 {}，實際 {}），請更新啟動器或重新安裝預覽實例",
                BRIDGE_API_VERSION, v
            )));
        }
        None => {
            return Some(BridgeStatusCheck::Incompatible(format!(
                "預覽橋接模組缺少 api_version 欄位（需要 {}），可能為過舊版本，請重新安裝預覽實例",
                BRIDGE_API_VERSION
            )));
        }
    }
    if json["ready"].as_bool() == Some(true) {
        Some(BridgeStatusCheck::Ready)
    } else {
        Some(BridgeStatusCheck::NotReady)
    }
}

fn spawn_idle_watchdog(app: AppHandle, generation: u64, deadline: Instant) {
    tauri::async_runtime::spawn(async move {
        let now = Instant::now();
        if deadline > now {
            tokio::time::sleep(deadline - now).await;
        }
        app.state::<ReplayPreviewManager>()
            .stop_if_idle_expired(&app, generation);
    });
}

fn manual_clients_table(configured: &[ManualPreviewClient]) -> Vec<PreviewClient> {
    if !configured.is_empty() {
        return configured
            .iter()
            .map(|c| PreviewClient {
                backend: c.backend.clone(),
                minecraft: c.minecraft.clone(),
                protocol: c.protocol,
                instance: c.instance.clone(),
                address: c.address.clone(),
            })
            .collect();
    }
    preview_clients::default_clients()
}

fn total_system_memory_mb() -> u64 {
    let mut system = sysinfo::System::new();
    system.refresh_memory();
    system.total_memory() / 1024 / 1024
}

fn preview_jvm_args(spec: &PreviewSpec, java_version: u32) -> Vec<String> {
    let total_mb = total_system_memory_mb();
    let (min_mb, max_mb) = effective_memory_mb(spec, total_mb);
    let mut args = vec![
        format!("-Xmx{max_mb}M"),
        format!("-Xms{min_mb}M"),
        "-Dfile.encoding=UTF-8".to_string(),
        "-Dstdout.encoding=UTF-8".to_string(),
        "-Dstderr.encoding=UTF-8".to_string(),
    ];
    // Replay Mod allocates native zlib memory (Deflater/Inflater, ViaVersion conversion) that is
    // only freed once Cleaner runs after GC; with ZGC on a mostly idle heap that grew without
    // bound, so Replay Mod stays on the JVM default (G1). Flashback keeps ZGC.
    let zgc = spec.backend != "replaymod" && max_mb >= 4096 && total_mb >= 15 * 1024;
    args.extend(tuned_jvm_args(java_version, zgc, ""));
    args
}

/// Helper invoked on launcher exit (`RunEvent::Exit`).
pub fn shutdown(app: &AppHandle) {
    if let Some(mgr) = app.try_state::<ReplayPreviewManager>() {
        mgr.shutdown();
    }
}

/// Helper invoked when the replay-editor window is destroyed.
pub fn on_editor_window_destroyed(app: &AppHandle) {
    if let Some(mgr) = app.try_state::<ReplayPreviewManager>() {
        mgr.on_editor_closed(app);
    }
}

/// Helper invoked when `LauncherConfig` is saved so Auto/Manual mode & idle timeout apply live.
pub fn on_config_saved(app: &AppHandle, config: &ReplayPreviewConfig) {
    if let Some(mgr) = app.try_state::<ReplayPreviewManager>() {
        mgr.apply_config(app, config);
    }
}

// ---------------------------------------------------------------------------
// Tauri commands
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn replay_preview_status(
    state: tauri::State<'_, ReplayPreviewManager>,
) -> CmdResult<ReplayPreviewStatusDto> {
    let launcher = LauncherConfig::load().await?;
    let base_dir = launcher.base_dir()?;
    Ok(state.status_dto(&base_dir, &launcher.replay_preview))
}

#[tauri::command]
pub async fn replay_preview_install(
    app: AppHandle,
    state: tauri::State<'_, ReplayPreviewManager>,
    spec_id: String,
) -> CmdResult<()> {
    state.install_spec(&app, &spec_id).await
}

#[tauri::command]
pub async fn replay_preview_start(
    app: AppHandle,
    state: tauri::State<'_, ReplayPreviewManager>,
    spec_id: String,
) -> CmdResult<()> {
    let spec = spec_by_id(&spec_id)
        .ok_or_else(|| CmdError::launcher(format!("未知的預覽客戶端規格：{spec_id}")))?;
    let registry = state
        .registry()
        .ok_or_else(|| CmdError::launcher("錄影編輯器後端尚未啟動"))?;
    state.start_spec(&app, registry, spec, spec.as_need()).await
}

#[tauri::command]
pub fn replay_preview_stop(
    app: AppHandle,
    state: tauri::State<'_, ReplayPreviewManager>,
) -> CmdResult<()> {
    state.stop_running_sync(&app);
    Ok(())
}

#[tauri::command]
pub async fn replay_preview_remove(
    app: AppHandle,
    state: tauri::State<'_, ReplayPreviewManager>,
    spec_id: String,
) -> CmdResult<()> {
    state.remove_spec(&app, &spec_id).await
}

#[tauri::command]
pub async fn replay_preview_install_shaders(
    app: AppHandle,
    state: tauri::State<'_, ReplayPreviewManager>,
    spec_id: String,
) -> CmdResult<()> {
    state.install_shaders(&app, &spec_id).await
}

/// Copies shader pack zips / folders into the instance's `shaderpacks` folder; returns the
/// names written (a ` (2)` style suffix is added instead of overwriting).
#[tauri::command]
pub async fn replay_preview_import_shaderpacks(
    spec_id: String,
    paths: Vec<String>,
) -> CmdResult<Vec<String>> {
    let spec = spec_by_id(&spec_id)
        .ok_or_else(|| CmdError::launcher(format!("未知的預覽客戶端規格：{spec_id}")))?;
    let base_dir = LauncherConfig::load().await?.base_dir()?;
    if !is_spec_installed(&base_dir, spec) {
        return Err(CmdError::launcher(format!(
            "預覽實例 {} 尚未安裝",
            spec.display_name()
        )));
    }
    let dir = minecraft_dir(&base_dir, spec.id)?.join("shaderpacks");
    let sources: Vec<std::path::PathBuf> = paths.into_iter().map(Into::into).collect();
    tokio::task::spawn_blocking(move || import_shaderpacks(&dir, &sources))
        .await
        .map_err(|e| CmdError::launcher(format!("匯入光影包失敗：{e}")))?
}

/// Builds the raw `/select,"<path>"` argument for Explorer. The path is quoted by hand because
/// Rust's normal argument quoting leaves `/select,C:\a b` split at the space, so Explorer
/// would ignore it and open its default folder.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn explorer_select_arg(path: &Path) -> String {
    format!("/select,\"{}\"", path.display())
}

/// Shows `path` in the OS file manager (selecting it when it is a file).
#[tauri::command]
pub fn replay_reveal_path(path: String) -> CmdResult<()> {
    let target = std::path::PathBuf::from(&path);
    if !target.exists() {
        return Err(CmdError::launcher(format!("找不到路徑：{path}")));
    }
    #[cfg(target_os = "windows")]
    if target.is_file() {
        use std::os::windows::process::CommandExt;
        std::process::Command::new("explorer")
            .raw_arg(explorer_select_arg(&target))
            .spawn()
            .map_err(|e| CmdError::launcher(format!("無法開啟檔案總管：{e}")))?;
        return Ok(());
    }
    #[cfg(target_os = "macos")]
    if target.is_file() {
        std::process::Command::new("open")
            .arg("-R")
            .arg(&target)
            .spawn()
            .map_err(|e| CmdError::launcher(format!("無法開啟 Finder：{e}")))?;
        return Ok(());
    }
    let dir = if target.is_file() {
        target.parent().map(Path::to_path_buf).unwrap_or(target)
    } else {
        target
    };
    open::that(&dir).map_err(|e| CmdError::launcher(format!("無法開啟資料夾：{e}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explorer_select_arg_quotes_paths_with_spaces() {
        let arg = explorer_select_arg(Path::new(r"C:\Users\My Name\Videos\my clip.mp4"));
        assert_eq!(arg, r#"/select,"C:\Users\My Name\Videos\my clip.mp4""#);
        assert_eq!(
            explorer_select_arg(Path::new(r"D:\out\clip.mp4")),
            r#"/select,"D:\out\clip.mp4""#
        );
    }

    #[test]
    fn manual_clients_table_prefers_custom_and_falls_back_to_defaults() {
        let defaults = manual_clients_table(&[]);
        assert_eq!(defaults.len(), preview_clients::default_clients().len());

        let custom = vec![ManualPreviewClient {
            backend: "flashback".into(),
            minecraft: "26.1.2".into(),
            protocol: Some(775),
            instance: "custom-fb".into(),
            address: "127.0.0.1:9999".into(),
        }];
        let resolved = manual_clients_table(&custom);
        assert_eq!(resolved.len(), 1);
        assert_eq!(resolved[0].address, "127.0.0.1:9999");
        assert_eq!(resolved[0].instance, "custom-fb");
    }

    #[test]
    fn replaymod_previews_never_use_zgc() {
        for id in [
            "replay-preview-replaymod-1.21.11",
            "replay-preview-replaymod-26.3",
        ] {
            let spec = spec_by_id(id).unwrap();
            let args = preview_jvm_args(spec, spec.java_version);
            assert!(!args.iter().any(|a| a.contains("ZGC")), "{id}: {args:?}");
        }
    }

    #[test]
    fn preview_jvm_args_uses_spec_memory_and_utf8_encoding() {
        let spec = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        let args = preview_jvm_args(spec, 25);
        assert!(args.iter().any(|a| a.starts_with("-Xmx")));
        assert!(args.iter().any(|a| a.starts_with("-Xms")));
        assert!(args.contains(&"-Dfile.encoding=UTF-8".to_string()));
        assert!(args.contains(&"-XX:+UseCompactObjectHeaders".to_string()));
    }

    #[test]
    fn evaluate_bridge_status_checks_api_version() {
        let ok_ready = serde_json::json!({"ok": true, "api_version": 1, "ready": true});
        assert_eq!(evaluate_bridge_status(&ok_ready), Some(BridgeStatusCheck::Ready));

        let ok_loading = serde_json::json!({"ok": true, "api_version": 1, "ready": false});
        assert_eq!(evaluate_bridge_status(&ok_loading), Some(BridgeStatusCheck::NotReady));

        let missing = serde_json::json!({"ok": true, "ready": true});
        assert!(matches!(
            evaluate_bridge_status(&missing),
            Some(BridgeStatusCheck::Incompatible(msg)) if msg.contains("api_version")
        ));

        let wrong_version = serde_json::json!({"ok": true, "api_version": 2, "ready": true});
        assert!(matches!(
            evaluate_bridge_status(&wrong_version),
            Some(BridgeStatusCheck::Incompatible(msg)) if msg.contains("2")
        ));

        let not_ok = serde_json::json!({"ok": false, "api_version": 1, "ready": false});
        assert_eq!(evaluate_bridge_status(&not_ok), None);
    }
}
