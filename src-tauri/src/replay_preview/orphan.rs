use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::commands::process;
use crate::store::{read_json, store_file, write_json};

const ORPHAN_FILE: &str = "replay-preview-running.json";

/// Persisted separately from `running.json` so preview processes are NEVER adopted as
/// player games and are always cleaned up if the launcher exits abnormally.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrphanRecord {
    pub spec_id: String,
    pub pid: u32,
    pub proc_start: u64,
    pub port: u16,
    pub started_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrphanAction {
    Kill { pid: u32, proc_start: u64 },
    AlreadyDead,
}

/// Pure decision function for unit testing orphan cleanup without touching real OS processes.
pub fn decide_orphan_action(
    record: &OrphanRecord,
    is_alive: impl FnOnce(u32, u64) -> bool,
) -> OrphanAction {
    if record.pid > 0 && is_alive(record.pid, record.proc_start) {
        OrphanAction::Kill {
            pid: record.pid,
            proc_start: record.proc_start,
        }
    } else {
        OrphanAction::AlreadyDead
    }
}

pub fn orphan_file_path() -> Option<PathBuf> {
    store_file(ORPHAN_FILE).ok()
}

pub async fn save_orphan_record(record: &OrphanRecord) {
    if let Some(path) = orphan_file_path() {
        let _ = write_json(&path, record).await;
    }
}

pub fn clear_orphan_record_sync() {
    if let Some(path) = orphan_file_path() {
        let _ = std::fs::remove_file(path);
    }
}

pub async fn clear_orphan_record() {
    if let Some(path) = orphan_file_path() {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// Cleans up any leftover preview process recorded in `path` using the supplied callbacks.
pub async fn cleanup_orphan_at(
    path: &Path,
    is_alive: impl FnOnce(u32, u64) -> bool,
    kill_fn: impl FnOnce(u32, u64) -> bool,
) -> Option<OrphanAction> {
    let record: Option<OrphanRecord> = read_json(path).await.ok().flatten();
    let record = record?;
    let action = decide_orphan_action(&record, is_alive);
    if let OrphanAction::Kill { pid, proc_start } = action {
        let _ = kill_fn(pid, proc_start);
    }
    let _ = tokio::fs::remove_file(path).await;
    Some(action)
}

/// Called once during launcher startup to terminate any preview JVM left behind by a crash.
pub async fn cleanup_orphans() {
    let Some(path) = orphan_file_path() else {
        return;
    };
    let _ = cleanup_orphan_at(&path, process::is_alive, process::kill).await;
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn sample_record(pid: u32, proc_start: u64) -> OrphanRecord {
        OrphanRecord {
            spec_id: "replay-preview-flashback-26.1.2".into(),
            pid,
            proc_start,
            port: 51000,
            started_at: 1_700_000_000,
        }
    }

    #[test]
    fn decides_kill_only_when_pid_and_start_time_match_live_process() {
        let rec = sample_record(4242, 123456);
        assert_eq!(
            decide_orphan_action(&rec, |pid, start| pid == 4242 && start == 123456),
            OrphanAction::Kill {
                pid: 4242,
                proc_start: 123456,
            }
        );
        assert_eq!(
            decide_orphan_action(&rec, |_, _| false),
            OrphanAction::AlreadyDead
        );
        // PID 0 is never killed
        assert_eq!(
            decide_orphan_action(&sample_record(0, 123456), |_, _| true),
            OrphanAction::AlreadyDead
        );
    }

    #[tokio::test]
    async fn cleanup_orphan_at_kills_live_and_removes_record_file() {
        let dir = std::env::temp_dir().join(format!(
            "hexo-orphan-test-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("replay-preview-running.json");

        // Live orphan -> killed & file removed
        write_json(&file, &sample_record(9999, 777)).await.unwrap();
        let killed = AtomicBool::new(false);
        let action = cleanup_orphan_at(
            &file,
            |pid, start| pid == 9999 && start == 777,
            |pid, start| {
                assert_eq!((pid, start), (9999, 777));
                killed.store(true, Ordering::SeqCst);
                true
            },
        )
        .await;
        assert_eq!(
            action,
            Some(OrphanAction::Kill {
                pid: 9999,
                proc_start: 777,
            })
        );
        assert!(killed.load(Ordering::SeqCst));
        assert!(!file.exists());

        // Stale / dead orphan -> not killed & file still removed
        write_json(&file, &sample_record(8888, 555)).await.unwrap();
        let killed2 = AtomicBool::new(false);
        let action2 = cleanup_orphan_at(
            &file,
            |_, _| false,
            |_, _| {
                killed2.store(true, Ordering::SeqCst);
                true
            },
        )
        .await;
        assert_eq!(action2, Some(OrphanAction::AlreadyDead));
        assert!(!killed2.load(Ordering::SeqCst));
        assert!(!file.exists());

        // Missing file -> None
        assert_eq!(cleanup_orphan_at(&file, |_, _| true, |_, _| true).await, None);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
