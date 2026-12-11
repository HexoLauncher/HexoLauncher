use std::io;
use std::path::Path;
use std::time::Duration;

use crate::error::CmdError;

/// Backoff between attempts of [`retry_on_denied`]; total wait is about 1.5 s.
const RETRY_DELAYS_MS: [u64; 5] = [50, 100, 200, 400, 800];

/// Windows reports a file that is still mapped or open by a dying process as "access denied"
/// (5) or "sharing violation" (32). Both clear up within a moment once the process is gone.
fn is_transient_lock_error(err: &io::Error) -> bool {
    err.kind() == io::ErrorKind::PermissionDenied || matches!(err.raw_os_error(), Some(5) | Some(32))
}

/// Runs `op`, retrying with a short backoff while it fails with a transient file-lock error.
pub fn retry_on_denied<T>(mut op: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retry_with_delays(&mut op, &RETRY_DELAYS_MS)
}

fn retry_with_delays<T>(
    op: &mut dyn FnMut() -> io::Result<T>,
    delays_ms: &[u64],
) -> io::Result<T> {
    let mut attempt = 0;
    loop {
        match op() {
            Err(err) if is_transient_lock_error(&err) && attempt < delays_ms.len() => {
                std::thread::sleep(Duration::from_millis(delays_ms[attempt]));
                attempt += 1;
            }
            other => return other,
        }
    }
}

/// Builds an error that names the operation and the path that failed.
pub fn fs_error(action: &str, path: &Path, err: &io::Error) -> CmdError {
    CmdError::launcher(format!("{action}失敗：{}（{err}）", path.display()))
}

/// Removes `dir` recursively (a missing dir is fine), retrying while another process still
/// holds files inside it. Errors name the directory.
pub fn remove_dir_all_retry(dir: &Path) -> Result<(), CmdError> {
    let result = retry_on_denied(|| match std::fs::remove_dir_all(dir) {
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
        other => other,
    });
    result.map_err(|e| fs_error("清除目錄", dir, &e))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn denied() -> io::Error {
        io::Error::from_raw_os_error(5)
    }

    #[test]
    fn retries_denied_until_success() {
        let mut calls = 0;
        let result = retry_with_delays(
            &mut || {
                calls += 1;
                if calls < 3 {
                    Err(denied())
                } else {
                    Ok(calls)
                }
            },
            &[1, 1, 1, 1],
        );
        assert_eq!(result.unwrap(), 3);
    }

    #[test]
    fn gives_up_after_the_last_delay_and_skips_other_errors() {
        let mut calls = 0;
        let result: io::Result<()> = retry_with_delays(
            &mut || {
                calls += 1;
                Err(denied())
            },
            &[1, 1],
        );
        assert!(result.is_err());
        assert_eq!(calls, 3);

        let mut calls = 0;
        let result: io::Result<()> = retry_with_delays(
            &mut || {
                calls += 1;
                Err(io::Error::from(io::ErrorKind::NotFound))
            },
            &[1, 1],
        );
        assert!(result.is_err());
        assert_eq!(calls, 1);
    }

    #[test]
    fn errors_name_the_failing_path() {
        let path = Path::new("C:/x/instance/natives");
        let err = fs_error("清除目錄", path, &denied());
        assert!(err.message.contains("natives"), "{}", err.message);
        assert!(err.message.contains("os error 5") || err.message.contains("拒"), "{}", err.message);
    }

    #[test]
    fn remove_dir_all_retry_ignores_missing_dir() {
        let dir = std::env::temp_dir().join(format!("hexo-fsutil-missing-{}", std::process::id()));
        assert!(remove_dir_all_retry(&dir).is_ok());
    }
}
