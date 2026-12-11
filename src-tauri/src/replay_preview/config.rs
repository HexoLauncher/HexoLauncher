use std::io;
use std::net::TcpListener;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::error::{CmdError, CmdResult};

/// Fixed ports traditionally used by manual Prism preview instances; auto-managed
/// preview instances avoid these so they never conflict with manual setups.
pub const RESERVED_MANUAL_PORTS: &[u16] = &[7879, 7880, 7881];

pub const BRIDGE_PROPERTIES_FILE: &str = "mc_replay_bridge.properties";

/// Offline player name used by managed preview clients.
pub const PREVIEW_PLAYER_NAME: &str = "ReplayPreview";

/// Picks an ephemeral free TCP port on `127.0.0.1` that is not in `excluded`.
pub fn pick_free_port(excluded: &[u16]) -> CmdResult<u16> {
    for _ in 0..32 {
        let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|e| {
            CmdError::launcher(format!("無法配置預覽客戶端通訊埠：{e}"))
        })?;
        let port = listener
            .local_addr()
            .map_err(|e| CmdError::launcher(format!("無法取得預覽客戶端通訊埠：{e}")))?
            .port();
        drop(listener);
        if port != 0 && !excluded.contains(&port) {
            return Ok(port);
        }
    }
    Err(CmdError::launcher("無法找到可用的預覽客戶端通訊埠"))
}

/// Writes `<minecraft_dir>/config/mc_replay_bridge.properties` with the bridge `port`
/// and `hidden` flags before launching Minecraft (hexomc-lib's `LaunchOptions` does not
/// carry custom environment variables).
pub fn write_bridge_properties(
    minecraft_dir: &Path,
    port: u16,
    hidden: bool,
) -> io::Result<PathBuf> {
    let config_dir = minecraft_dir.join("config");
    std::fs::create_dir_all(&config_dir)?;
    let path = config_dir.join(BRIDGE_PROPERTIES_FILE);
    let content = format!(
        "# Managed by HexoLauncher replay preview\nport={port}\nhidden={hidden}\n"
    );
    let tmp = config_dir.join(format!("{BRIDGE_PROPERTIES_FILE}.tmp"));
    let with_path = |target: &Path, e: io::Error| {
        io::Error::new(e.kind(), format!("{}（{e}）", target.display()))
    };
    super::fsutil::retry_on_denied(|| std::fs::write(&tmp, content.as_bytes()))
        .map_err(|e| with_path(&tmp, e))?;
    super::fsutil::retry_on_denied(|| std::fs::rename(&tmp, &path))
        .map_err(|e| with_path(&path, e))?;
    Ok(path)
}

/// Parses `<minecraft_dir>/config/mc_replay_bridge.properties` into `(port, hidden)` if present.
#[cfg(test)]
pub fn read_bridge_properties(minecraft_dir: &Path) -> io::Result<Option<(u16, bool)>> {
    let path = minecraft_dir.join("config").join(BRIDGE_PROPERTIES_FILE);
    let raw = match std::fs::read_to_string(&path) {
        Ok(raw) => raw,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut port = None;
    let mut hidden = false;
    for line in raw.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') || trimmed.starts_with('!') {
            continue;
        }
        let Some((key, val)) = trimmed.split_once('=') else {
            continue;
        };
        match key.trim() {
            "port" => {
                if let Ok(p) = val.trim().parse::<u16>() {
                    port = Some(p);
                }
            }
            "hidden" => {
                let v = val.trim();
                hidden = v == "1" || v.eq_ignore_ascii_case("true");
            }
            _ => {}
        }
    }
    Ok(port.map(|p| (p, hidden)))
}

/// Deterministic offline UUID string (32 lowercase hex digits with dashes) for `player_name`.
pub fn offline_uuid(player_name: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(b"OfflinePlayer:");
    hasher.update(player_name.as_bytes());
    let digest = hasher.finalize();
    let mut bytes = [0u8; 16];
    bytes.copy_from_slice(&digest[..16]);
    // Set RFC 4122 version 3 & variant bits
    bytes[6] = (bytes[6] & 0x0f) | 0x30;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    uuid::Uuid::from_bytes(bytes).to_string()
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    fn temp_mc_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "hexo-preview-cfg-{}-{}-{}",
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

    #[test]
    fn writes_and_reads_bridge_properties_overwriting_previous_values() {
        let mc_dir = temp_mc_dir("props");
        assert_eq!(read_bridge_properties(&mc_dir).unwrap(), None);

        let path = write_bridge_properties(&mc_dir, 49152, true).unwrap();
        assert!(path.is_file());
        assert_eq!(read_bridge_properties(&mc_dir).unwrap(), Some((49152, true)));

        // Overwrite with new port & hidden=false
        write_bridge_properties(&mc_dir, 51234, false).unwrap();
        assert_eq!(
            read_bridge_properties(&mc_dir).unwrap(),
            Some((51234, false))
        );

        let _ = std::fs::remove_dir_all(&mc_dir);
    }

    #[test]
    fn picks_free_port_avoiding_reserved_manual_ports() {
        let port = pick_free_port(RESERVED_MANUAL_PORTS).unwrap();
        assert!(port > 0);
        assert!(!RESERVED_MANUAL_PORTS.contains(&port));
        // Returned port should be bindable immediately
        let listener = TcpListener::bind(("127.0.0.1", port)).unwrap();
        drop(listener);
    }

    #[test]
    fn generates_stable_offline_uuid() {
        let a = offline_uuid(PREVIEW_PLAYER_NAME);
        let b = offline_uuid(PREVIEW_PLAYER_NAME);
        assert_eq!(a, b);
        assert!(uuid::Uuid::parse_str(&a).is_ok());
    }
}
