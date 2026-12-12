use std::path::Path;

use mc_replay_lib::preview_clients::{self, PreviewClient, PreviewNeed, RecordingVersion};
use serde::Serialize;

/// Naming prefix shared by all launcher-managed replay preview instances.
pub const PREVIEW_INSTANCE_PREFIX: &str = "replay-preview-";

/// Hidden group assigned to managed replay preview instances.
pub const PREVIEW_INSTANCE_GROUP: &str = "__replay_preview__";

/// Published `HexoLauncher/mc-replay-bridge` release tag whose jars are pinned in [`SPECS`].
pub const BRIDGE_RELEASE: &str = "v0.4.0";

/// Required bridge<->launcher HTTP contract version in `GET /status` (`api_version`).
pub const BRIDGE_API_VERSION: u32 = 1;

/// Builds the GitHub Release download URL for a pinned bridge jar file name.
pub fn bridge_download_url(jar: &str) -> String {
    format!(
        "https://github.com/HexoLauncher/mc-replay-bridge/releases/download/{BRIDGE_RELEASE}/{jar}"
    )
}

/// Modrinth project requirement for a preview instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ModSpec {
    pub slug: &'static str,
    pub project_id: &'static str,
    /// When `Some`, pins the exact Modrinth version ID (used for Replay Mod / Flashback so
    /// client-mod mixins never break on upstream refactors). When `None`, resolves the latest
    /// Fabric version compatible with `mc_version` at install time.
    pub pinned_version_id: Option<&'static str>,
    pub display_name: &'static str,
}

/// Complete specification for one managed replay preview instance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PreviewSpec {
    pub id: &'static str,
    pub backend: &'static str,
    pub mc_version: &'static str,
    pub protocol: u32,
    pub fabric_loader: &'static str,
    pub java_version: u32,
    pub min_memory_mb: u32,
    pub max_memory_mb: u32,
    pub primary_mod: ModSpec,
    /// Extra required Fabric mods that must be installed even if Modrinth dependency metadata
    /// omits them (e.g. Replay Mod lists `deps=[]` on Modrinth, while Fabric Replay Mod &
    /// our bridge rely on Fabric API).
    pub extra_mods: &'static [ModSpec],
    /// File name of the pinned Fabric API jar (from `extra_mods`) that must sit in `mods/`.
    pub fabric_api_jar: &'static str,
    pub bridge_jar: &'static str,
    pub bridge_sha256: &'static str,
    /// Conservative first-time download estimate in MB (MC + assets + libraries + mods).
    pub estimated_download_mb: u32,
}

const FABRIC_API_1_20_1: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.92.13+1.20.1
    pinned_version_id: Some("yrEIcolH"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_1: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.116.19+1.21.1
    pinned_version_id: Some("xAFIszFy"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_4: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.119.4+1.21.4
    pinned_version_id: Some("p96k10UR"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_5: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.128.2+1.21.5
    pinned_version_id: Some("kKEGlsne"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_6: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.128.2+1.21.6
    pinned_version_id: Some("F5TVHWcE"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_8: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.136.1+1.21.8
    pinned_version_id: Some("g58ofrov"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_10: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.138.4+1.21.10
    pinned_version_id: Some("tV4Gc0Zo"),
    display_name: "Fabric API",
};

const FABRIC_API_1_21_11: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.141.7+1.21.11
    pinned_version_id: Some("aBAd8A8F"),
    display_name: "Fabric API",
};

const FABRIC_API_26_1_2: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.155.4+26.1.2
    pinned_version_id: Some("1Tj1Vv5F"),
    display_name: "Fabric API",
};

const FABRIC_API_26_2: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.161.1+26.2
    pinned_version_id: Some("cSTVVyPF"),
    display_name: "Fabric API",
};

const FABRIC_API_26_3: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.169.0+26.3
    pinned_version_id: Some("nhe4QKNC"),
    display_name: "Fabric API",
};

const FABRIC_API_26_4: ModSpec = ModSpec {
    slug: "fabric-api",
    project_id: "P7dR8mSH",
    // Fabric API 0.169.3+26.4
    pinned_version_id: Some("QTMtwM7B"),
    display_name: "Fabric API",
};

const SODIUM_1_20_1: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.20.1-0.5.3 (matches Prism mc-replay-preview)
    pinned_version_id: Some("4OZL6q9h"),
    display_name: "Sodium",
};

const SODIUM_1_21_1: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.21.1-0.6.13-fabric (matches Prism mc-replay-preview-1.21.1)
    pinned_version_id: Some("u1OEbNKx"),
    display_name: "Sodium",
};

const SODIUM_26_1_2: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc26.1.2-0.8.10-fabric (matches Prism mc-replay-preview-26.1.2)
    pinned_version_id: Some("SIrB5bCM"),
    display_name: "Sodium",
};

const SODIUM_1_21_4: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.21.4-0.6.13
    pinned_version_id: Some("c3YkZvne"),
    display_name: "Sodium",
};

const SODIUM_1_21_5: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.21.5-0.6.13 (beta; intended)
    pinned_version_id: Some("DA250htH"),
    display_name: "Sodium",
};

const SODIUM_1_21_8: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.21.8-0.7.3 (shared by 1.21.6 and 1.21.8)
    pinned_version_id: Some("7pwil2dy"),
    display_name: "Sodium",
};

const SODIUM_1_21_10: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.21.10-0.7.3
    pinned_version_id: Some("sFfidWgd"),
    display_name: "Sodium",
};

const SODIUM_1_21_11: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc1.21.11-0.8.15
    pinned_version_id: Some("YDluZZCl"),
    display_name: "Sodium",
};

const SODIUM_26_2: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc26.2-0.9.4
    pinned_version_id: Some("ptevCkYt"),
    display_name: "Sodium",
};

const SODIUM_26_3: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc26.3-0.9.4
    pinned_version_id: Some("WpLMZKBh"),
    display_name: "Sodium",
};

const SODIUM_26_4: ModSpec = ModSpec {
    slug: "sodium",
    project_id: "AANobbMI",
    // Sodium mc26.4-0.9.4
    pinned_version_id: Some("Q5eO2uNw"),
    display_name: "Sodium",
};

/// Supported preview instance specifications matching `HexoLauncher/mc-replay-bridge`.
pub const SPECS: &[PreviewSpec] = &[
    PreviewSpec {
        id: "replay-preview-replaymod-1.20.1",
        backend: "replaymod",
        mc_version: "1.20.1",
        protocol: 763,
        fabric_loader: "0.16.14",
        java_version: 17,
        min_memory_mb: 512,
        max_memory_mb: 8192,
        primary_mod: ModSpec {
            slug: "replaymod",
            project_id: "Nv2fQJo5",
            // Replay Mod 1.20.1-2.6.13 (matches client-mod/versions/1.20.1/gradle.properties)
            pinned_version_id: Some("akFkhrL8"),
            display_name: "Replay Mod",
        },
        extra_mods: &[FABRIC_API_1_20_1, SODIUM_1_20_1],
        fabric_api_jar: "fabric-api-0.92.13+1.20.1.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.20.1.jar",
        bridge_sha256: "d4ecfb5b47afecb1dd38a5b7fc7ae6a80d3ce221a961aa6c0ff00642e0de320c",
        estimated_download_mb: 280,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.1",
        backend: "flashback",
        mc_version: "1.21.1",
        protocol: 767,
        fabric_loader: "0.16.14",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.5 for MC 1.21.1 (matches client-mod/versions/1.21.1/gradle.properties)
            pinned_version_id: Some("hQbuC4pZ"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_1, SODIUM_1_21_1],
        fabric_api_jar: "fabric-api-0.116.19+1.21.1.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.1.jar",
        bridge_sha256: "e63fd794bce10d7265c06b7b29109b197ee6be9c7d71dcd643050387b86031b4",
        estimated_download_mb: 490,
    },
    PreviewSpec {
        id: "replay-preview-flashback-26.1.2",
        backend: "flashback",
        mc_version: "26.1.2",
        protocol: 775,
        fabric_loader: "0.19.2",
        java_version: 25,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.40.0 for MC 26.1 (matches client-mod/versions/26.1.2/gradle.properties)
            pinned_version_id: Some("XRtfepgi"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_26_1_2, SODIUM_26_1_2],
        fabric_api_jar: "fabric-api-0.155.4+26.1.2.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+26.1.2.jar",
        bridge_sha256: "d6bcfce3428ea391eff3d71803e7a24f6b47d4a532d333a41af6834fdcf994a6",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.4",
        backend: "flashback",
        mc_version: "1.21.4",
        protocol: 769,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.10 for MC 1.21.4
            pinned_version_id: Some("ifmZXBGO"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_4, SODIUM_1_21_4],
        fabric_api_jar: "fabric-api-0.119.4+1.21.4.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.4.jar",
        bridge_sha256: "42814e06132ffe69ac448a0725d6c74ecb2bb07c4f0b6789135efe636a16a708",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.5",
        backend: "flashback",
        mc_version: "1.21.5",
        protocol: 770,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.10 for MC 1.21.5
            pinned_version_id: Some("ZK2cfl5y"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_5, SODIUM_1_21_5],
        fabric_api_jar: "fabric-api-0.128.2+1.21.5.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.5.jar",
        bridge_sha256: "b598b9ad732e34780360fe8835f0dd5378b3de36fd43f7e874429a582da89846",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.6",
        backend: "flashback",
        mc_version: "1.21.6",
        protocol: 771,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.10 for MC 1.21.6
            pinned_version_id: Some("FHcUcr9a"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_6, SODIUM_1_21_8],
        fabric_api_jar: "fabric-api-0.128.2+1.21.6.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.6.jar",
        bridge_sha256: "adf655efe0550b5d9cda27c289c9396556201aae0ddbc8f2f53cb6e0134e4d09",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.8",
        backend: "flashback",
        mc_version: "1.21.8",
        protocol: 772,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.10 for MC 1.21.8
            pinned_version_id: Some("FHcUcr9a"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_8, SODIUM_1_21_8],
        fabric_api_jar: "fabric-api-0.136.1+1.21.8.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.8.jar",
        bridge_sha256: "dc267ad897ec9853a67debe5263719f075cdcf0ae303a0b97959bcaffeb16e73",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.10",
        backend: "flashback",
        mc_version: "1.21.10",
        protocol: 773,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.10 for MC 1.21.10
            pinned_version_id: Some("bogJfMGT"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_10, SODIUM_1_21_10],
        fabric_api_jar: "fabric-api-0.138.4+1.21.10.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.10.jar",
        bridge_sha256: "386fdc942d9715242f3d9429d3765b665a4d744f22bc14648dc291c563465453",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-1.21.11",
        backend: "flashback",
        mc_version: "1.21.11",
        protocol: 774,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.39.10 for MC 1.21.11
            pinned_version_id: Some("JTAZ57qO"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_1_21_11, SODIUM_1_21_11],
        fabric_api_jar: "fabric-api-0.141.7+1.21.11.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.11.jar",
        bridge_sha256: "d7fcb28ea0614c63208844a43b3aac1248c53938ce7e1bddfa4fcdf1b159b46c",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-replaymod-1.21.11",
        backend: "replaymod",
        mc_version: "1.21.11",
        protocol: 774,
        fabric_loader: "0.19.2",
        java_version: 21,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "replaymod",
            project_id: "Nv2fQJo5",
            // Replay Mod 1.21.11-2.6.28
            pinned_version_id: Some("KJkQjrpd"),
            display_name: "Replay Mod",
        },
        extra_mods: &[FABRIC_API_1_21_11, SODIUM_1_21_11],
        fabric_api_jar: "fabric-api-0.141.7+1.21.11.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+1.21.11.jar",
        bridge_sha256: "d7fcb28ea0614c63208844a43b3aac1248c53938ce7e1bddfa4fcdf1b159b46c",
        estimated_download_mb: 300,
    },
    PreviewSpec {
        id: "replay-preview-flashback-26.2",
        backend: "flashback",
        mc_version: "26.2",
        protocol: 776,
        fabric_loader: "0.19.2",
        java_version: 25,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.43.6 for MC 26.2
            pinned_version_id: Some("Um7qd3Na"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_26_2, SODIUM_26_2],
        fabric_api_jar: "fabric-api-0.161.1+26.2.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+26.2.jar",
        bridge_sha256: "18485399bfb76c92f0d76ff37c1959638fae883839e3983dcd2aee916e425970",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-flashback-26.3",
        backend: "flashback",
        mc_version: "26.3",
        protocol: 777,
        fabric_loader: "0.20.1",
        java_version: 25,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.50.0 for MC 26.3
            pinned_version_id: Some("U1mfuj15"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_26_3, SODIUM_26_3],
        fabric_api_jar: "fabric-api-0.169.0+26.3.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+26.3.jar",
        bridge_sha256: "1429fb51de52cd8209216d802ce33b30eedb3c7a67c3b80d99cceb8598b685be",
        estimated_download_mb: 500,
    },
    PreviewSpec {
        id: "replay-preview-replaymod-26.3",
        backend: "replaymod",
        mc_version: "26.3",
        protocol: 777,
        fabric_loader: "0.20.1",
        java_version: 25,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "replaymod",
            project_id: "Nv2fQJo5",
            // Replay Mod 26.3-2.6.28
            pinned_version_id: Some("7c5mnPyr"),
            display_name: "Replay Mod",
        },
        extra_mods: &[FABRIC_API_26_3, SODIUM_26_3],
        fabric_api_jar: "fabric-api-0.169.0+26.3.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+26.3.jar",
        bridge_sha256: "1429fb51de52cd8209216d802ce33b30eedb3c7a67c3b80d99cceb8598b685be",
        estimated_download_mb: 300,
    },
    PreviewSpec {
        id: "replay-preview-flashback-26.4",
        backend: "flashback",
        mc_version: "26.4",
        protocol: 778,
        fabric_loader: "0.20.1",
        java_version: 25,
        min_memory_mb: 512,
        max_memory_mb: 6144,
        primary_mod: ModSpec {
            slug: "flashback",
            project_id: "4das1Fjq",
            // Flashback 0.50.0 for MC 26.4
            pinned_version_id: Some("x7BfcoDE"),
            display_name: "Flashback",
        },
        extra_mods: &[FABRIC_API_26_4, SODIUM_26_4],
        fabric_api_jar: "fabric-api-0.169.3+26.4.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.0+26.4.jar",
        bridge_sha256: "c9c69e5a915d930c908c398266da7b7029c02036c43084a44b3c827259a0b2a4",
        estimated_download_mb: 500,
    },
];

impl PreviewSpec {
    pub fn to_preview_client(&self, address: String) -> PreviewClient {
        PreviewClient {
            backend: self.backend.to_string(),
            minecraft: self.mc_version.to_string(),
            protocol: Some(self.protocol),
            instance: self.id.to_string(),
            address,
        }
    }

    pub fn display_name(&self) -> String {
        format!("{} {}", self.primary_mod.display_name, self.mc_version)
    }

    pub fn as_need(&self) -> PreviewNeed {
        PreviewNeed::new(
            self.backend,
            Some(self.mc_version.to_string()),
            Some(self.protocol),
        )
    }
}

/// Returns true when an instance directory name belongs to the managed preview pool.
pub fn is_preview_instance_id(name: &str) -> bool {
    name.starts_with(PREVIEW_INSTANCE_PREFIX)
}

pub fn spec_by_id(id: &str) -> Option<&'static PreviewSpec> {
    SPECS.iter().find(|s| s.id == id)
}

/// Resolves a `PreviewNeed` to the matching managed spec using the exact routing rules
/// from `mc_replay_lib::preview_clients::route`. Returns `None` for unsupported versions.
pub fn resolve_spec(need: &PreviewNeed) -> Option<&'static PreviewSpec> {
    let backend: &'static str = match need.backend.as_str() {
        "flashback" => "flashback",
        "replaymod" => "replaymod",
        _ => return None,
    };
    let recording = RecordingVersion {
        backend,
        minecraft: need.minecraft.clone(),
        protocol: need.protocol,
    };
    let virtual_clients: Vec<PreviewClient> = SPECS
        .iter()
        .map(|s| s.to_preview_client(format!("127.0.0.1:0#{}", s.id)))
        .collect();
    let matched = preview_clients::route(&virtual_clients, &recording).ok()?;
    spec_by_id(&matched.instance)
}

/// Human-readable summary of supported auto-preview versions derived directly from [`SPECS`].
pub fn supported_versions_summary() -> String {
    let mut parts = Vec::new();
    if let Some(max_rm) = SPECS
        .iter()
        .filter(|s| s.backend == "replaymod")
        .max_by_key(|s| s.protocol)
    {
        parts.push(format!("Replay Mod 1.8–{}", max_rm.mc_version));
    }
    let fb: Vec<&str> = SPECS
        .iter()
        .filter(|s| s.backend == "flashback")
        .map(|s| s.mc_version)
        .collect();
    if !fb.is_empty() {
        parts.push(format!("Flashback {}", fb.join(" / ")));
    }
    parts.join(" 與 ")
}

/// Computes `(min_mb, max_mb)` for a preview JVM based on the spec's Prism-aligned memory
/// budget, safely clamped so low-RAM hosts never over-allocate.
pub fn effective_memory_mb(spec: &PreviewSpec, total_system_mb: u64) -> (u32, u32) {
    let max_mb = if total_system_mb == 0 {
        spec.max_memory_mb
    } else {
        let cap = ((total_system_mb * 60) / 100).clamp(2048, u64::from(spec.max_memory_mb)) as u32;
        spec.max_memory_mb.min(cap)
    };
    let min_mb = spec.min_memory_mb.min(max_mb).max(256);
    (min_mb, max_mb)
}

/// Serializable metadata for a single supported preview spec and its local install state.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PreviewSpecInfo {
    pub id: String,
    pub backend: String,
    pub mc_version: String,
    pub protocol: u32,
    pub fabric_loader: String,
    pub java_version: u32,
    pub display_name: String,
    pub estimated_download_mb: u32,
    pub installed: bool,
    /// Installed, but the bridge jar in the instance differs from the pinned release.
    pub bridge_outdated: bool,
    pub running: bool,
    pub disk_size_bytes: u64,
}

impl PreviewSpecInfo {
    pub fn from_spec(
        spec: &'static PreviewSpec,
        base_dir: &Path,
        running_spec_id: Option<&str>,
    ) -> Self {
        let installed = super::install::is_spec_installed(base_dir, spec);
        let disk_size_bytes = if installed {
            super::install::installed_disk_size(base_dir, spec)
        } else {
            0
        };
        let bridge_outdated =
            installed && super::install::is_bridge_outdated(base_dir, spec);
        Self {
            id: spec.id.to_string(),
            backend: spec.backend.to_string(),
            mc_version: spec.mc_version.to_string(),
            protocol: spec.protocol,
            fabric_loader: spec.fabric_loader.to_string(),
            java_version: spec.java_version,
            display_name: spec.display_name(),
            estimated_download_mb: spec.estimated_download_mb,
            installed,
            bridge_outdated,
            running: running_spec_id == Some(spec.id),
            disk_size_bytes,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fb(protocol: u32) -> Option<&'static str> {
        let need = PreviewNeed::new("flashback", None, Some(protocol));
        resolve_spec(&need).map(|s| s.id)
    }

    fn rm(protocol: u32) -> Option<&'static str> {
        let need = PreviewNeed::new("replaymod", None, Some(protocol));
        resolve_spec(&need).map(|s| s.id)
    }

    #[test]
    fn flashback_protocols_resolve_to_matching_spec() {
        for spec in SPECS.iter().filter(|s| s.backend == "flashback") {
            assert_eq!(fb(spec.protocol), Some(spec.id));
        }
        for (p, id) in [
            (767, "replay-preview-flashback-1.21.1"),
            (769, "replay-preview-flashback-1.21.4"),
            (770, "replay-preview-flashback-1.21.5"),
            (771, "replay-preview-flashback-1.21.6"),
            (772, "replay-preview-flashback-1.21.8"),
            (773, "replay-preview-flashback-1.21.10"),
            (774, "replay-preview-flashback-1.21.11"),
            (775, "replay-preview-flashback-26.1.2"),
            (776, "replay-preview-flashback-26.2"),
            (777, "replay-preview-flashback-26.3"),
            (778, "replay-preview-flashback-26.4"),
        ] {
            assert_eq!(fb(p), Some(id), "protocol {p}");
        }
        assert_eq!(fb(768), None);
    }

    #[test]
    fn replaymod_recordings_route_to_lowest_not_older_client() {
        assert_eq!(rm(763), Some("replay-preview-replaymod-1.20.1"));
        assert_eq!(rm(762), Some("replay-preview-replaymod-1.20.1"));
        assert_eq!(rm(764), Some("replay-preview-replaymod-1.21.11"));
        assert_eq!(rm(767), Some("replay-preview-replaymod-1.21.11"));
        assert_eq!(rm(774), Some("replay-preview-replaymod-1.21.11"));
        assert_eq!(rm(775), Some("replay-preview-replaymod-26.3"));
        assert_eq!(rm(776), Some("replay-preview-replaymod-26.3"));
        assert_eq!(rm(777), Some("replay-preview-replaymod-26.3"));
        assert_eq!(rm(778), None);
    }

    #[test]
    fn spec_ids_are_unique_and_prefixed() {
        let mut seen = std::collections::HashSet::new();
        for spec in SPECS {
            assert!(spec.id.starts_with(PREVIEW_INSTANCE_PREFIX));
            assert!(seen.insert(spec.id), "duplicate spec id {}", spec.id);
        }
    }

    #[test]
    fn resolves_supported_specs_by_version_and_rejects_unsupported() {
        // Replay Mod 1.20.1 & older -> replaymod 1.20.1
        let rm_1201 = PreviewNeed::new("replaymod", Some("1.20.1".into()), Some(763));
        assert_eq!(
            resolve_spec(&rm_1201).map(|s| s.id),
            Some("replay-preview-replaymod-1.20.1")
        );
        let rm_1165 = PreviewNeed::new("replaymod", Some("1.16.5".into()), Some(754));
        assert_eq!(
            resolve_spec(&rm_1165).map(|s| s.id),
            Some("replay-preview-replaymod-1.20.1")
        );
        // Replay Mod never downgrades: 1.20.4 goes up to the 1.21.11 client
        let rm_1204 = PreviewNeed::new("replaymod", Some("1.20.4".into()), Some(765));
        assert_eq!(
            resolve_spec(&rm_1204).map(|s| s.id),
            Some("replay-preview-replaymod-1.21.11")
        );

        // Flashback 1.21 shares protocol 767 with 1.21.1
        let fb_121 = PreviewNeed::new("flashback", Some("1.21".into()), Some(767));
        assert_eq!(
            resolve_spec(&fb_121).map(|s| s.id),
            Some("replay-preview-flashback-1.21.1")
        );
        let fb_1211 = PreviewNeed::new("flashback", Some("1.21.1".into()), Some(767));
        assert_eq!(
            resolve_spec(&fb_1211).map(|s| s.id),
            Some("replay-preview-flashback-1.21.1")
        );

        // Flashback 26.1 / 26.1.2 share protocol 775
        let fb_2612 = PreviewNeed::new("flashback", Some("26.1.2".into()), Some(775));
        assert_eq!(
            resolve_spec(&fb_2612).map(|s| s.id),
            Some("replay-preview-flashback-26.1.2")
        );
        let fb_261 = PreviewNeed::new("flashback", Some("26.1".into()), Some(775));
        assert_eq!(
            resolve_spec(&fb_261).map(|s| s.id),
            Some("replay-preview-flashback-26.1.2")
        );

        // Unsupported Flashback version or unknown backend
        let fb_1212 = PreviewNeed::new("flashback", Some("1.21.2".into()), Some(768));
        assert_eq!(resolve_spec(&fb_1212), None);
        let unknown = PreviewNeed::new("other", Some("1.20.1".into()), Some(763));
        assert_eq!(resolve_spec(&unknown), None);
        // Replay Mod older than 1.8 (protocol 47) is rejected by route()
        let rm_1710 = PreviewNeed::new("replaymod", Some("1.7.10".into()), Some(5));
        assert_eq!(resolve_spec(&rm_1710), None);
        // Replay Mod 1.17.1 (protocol 756) routes to replaymod 1.20.1
        let rm_1171 = PreviewNeed::new("replaymod", Some("1.17.1".into()), Some(756));
        assert_eq!(
            resolve_spec(&rm_1171).map(|s| s.id),
            Some("replay-preview-replaymod-1.20.1")
        );

        let summary = supported_versions_summary();
        assert!(summary.contains("Replay Mod 1.8–26.3"), "{summary}");
        assert!(summary.contains("Flashback ") && summary.contains("26.4"), "{summary}");
    }

    #[test]
    fn bridge_pins_match_release_and_sha256_format() {
        let ver = BRIDGE_RELEASE.trim_start_matches('v');
        assert!(!ver.is_empty());
        for spec in SPECS {
            assert!(
                spec.bridge_jar.contains(ver),
                "{} bridge_jar {} must contain release version {}",
                spec.id,
                spec.bridge_jar,
                ver
            );
            assert!(
                spec.bridge_jar
                    .ends_with(&format!("+{}.jar", spec.mc_version)),
                "{} bridge_jar {} must end with +{}.jar",
                spec.id,
                spec.bridge_jar,
                spec.mc_version
            );
            assert_eq!(
                spec.bridge_sha256.len(),
                64,
                "{} sha256 must be 64 hex chars",
                spec.id
            );
            assert!(
                spec.bridge_sha256
                    .bytes()
                    .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')),
                "{} sha256 must be lowercase hex: {}",
                spec.id,
                spec.bridge_sha256
            );
            let url = bridge_download_url(spec.bridge_jar);
            assert_eq!(
                url,
                format!(
                    "https://github.com/HexoLauncher/mc-replay-bridge/releases/download/{BRIDGE_RELEASE}/{}",
                    spec.bridge_jar
                )
            );
        }
    }

    #[test]
    fn memory_clamps_safely_on_low_ram_hosts() {
        let fb = spec_by_id("replay-preview-flashback-26.1.2").unwrap();
        assert_eq!(effective_memory_mb(fb, 32 * 1024), (512, 6144));
        assert_eq!(effective_memory_mb(fb, 8 * 1024), (512, 4915));
        assert_eq!(effective_memory_mb(fb, 2048), (512, 2048));
        assert_eq!(effective_memory_mb(fb, 0), (512, 6144));
    }

    #[test]
    fn identifies_preview_instance_prefix() {
        for spec in SPECS {
            assert!(is_preview_instance_id(spec.id));
            assert!(
                spec.extra_mods.iter().any(|m| m.slug == "fabric-api"),
                "{} must require fabric-api",
                spec.id
            );
            assert!(
                spec.extra_mods
                    .iter()
                    .any(|m| m.slug == "fabric-api" && m.pinned_version_id.is_some()),
                "{} must pin fabric-api",
                spec.id
            );
            assert!(
                spec.fabric_api_jar.starts_with("fabric-api-")
                    && spec.fabric_api_jar.ends_with(&format!("+{}.jar", spec.mc_version)),
                "{} fabric_api_jar {} does not match its MC version",
                spec.id,
                spec.fabric_api_jar
            );
            assert!(
                spec.extra_mods
                    .iter()
                    .any(|m| m.slug == "sodium" && m.pinned_version_id.is_some()),
                "{} must pin sodium",
                spec.id
            );
        }
        assert!(!is_preview_instance_id("my-survival-pack"));
    }
}
