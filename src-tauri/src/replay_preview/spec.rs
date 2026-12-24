use std::path::{Path, PathBuf};

use mc_replay_lib::preview_clients::{self, PreviewClient, PreviewNeed, RecordingVersion};
use serde::Serialize;

/// Naming prefix shared by all launcher-managed replay preview instances.
pub const PREVIEW_INSTANCE_PREFIX: &str = "replay-preview-";

/// Hidden group assigned to managed replay preview instances.
pub const PREVIEW_INSTANCE_GROUP: &str = "__replay_preview__";

/// Published `HexoLauncher/mc-replay-bridge` release tag whose jars are pinned in [`SPECS`].
pub const BRIDGE_RELEASE: &str = "v0.4.2";

/// Required bridge<->launcher HTTP contract version in `GET /status` (`api_version`).
pub const BRIDGE_API_VERSION: u32 = 1;

/// Builds the GitHub Release download URL for a pinned bridge jar file name.
pub fn bridge_download_url(jar: &str) -> String {
    format!(
        "https://github.com/HexoLauncher/mc-replay-bridge/releases/download/{BRIDGE_RELEASE}/{jar}"
    )
}

/// Resolves the local bridge jar only when debug overrides are enabled.
pub(super) fn bridge_override_path(
    spec: &PreviewSpec,
    debug: bool,
    dir: Option<&Path>,
) -> Option<PathBuf> {
    let dir = dir.filter(|_| debug)?;
    let flat = dir.join(spec.bridge_jar);
    if flat.is_file() {
        return Some(flat);
    }
    Some(
        dir.join("versions")
            .join(spec.mc_version)
            .join("build")
            .join("libs")
            .join(spec.bridge_jar),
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

/// Pinned Iris (shader loader) build for a preview spec. Iris is LGPL-3.0: it is never bundled,
/// only downloaded from Modrinth's CDN at install time (like Sodium) and verified against the
/// pinned hashes. The build is chosen so its `fabric.mod.json` Sodium range accepts the Sodium
/// build pinned for the same spec. It is fetched directly instead of through Modrinth's
/// dependency resolver, which could otherwise pull in a second, different Sodium.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IrisSpec {
    pub mod_spec: ModSpec,
    /// Exact file name Modrinth serves (and the name written into `mods/`).
    pub file_name: &'static str,
    pub url: &'static str,
    pub sha1: &'static str,
    pub sha512: &'static str,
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
    /// Optional shader loader. `None` marks a spec for which no Iris build fits the pinned
    /// Sodium (shaders unsupported); every current spec has one.
    pub iris: Option<IrisSpec>,
    /// File name of the pinned Fabric API jar (from `extra_mods`) that must sit in `mods/`.
    pub fabric_api_jar: &'static str,
    /// File name of the pinned Sodium jar (from `extra_mods`) that must sit in `mods/`.
    pub sodium_jar: &'static str,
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
    // Sodium mc1.20.1-0.5.13; Iris 1.7.6 crashes with 0.5.3
    pinned_version_id: Some("OihdIimA"),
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

const IRIS_1_20_1: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.7.6+1.20.1
        pinned_version_id: Some("s5eFLITc"),
        display_name: "Iris",
    },
    file_name: "iris-1.7.6+mc1.20.1.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/s5eFLITc/iris-1.7.6%2Bmc1.20.1.jar",
    sha1: "880c0b9ce38bb4997645793407c1801df83f4233",
    sha512: "f1337b0441c31269bd3bfcb28647d521326a83e73128c1ac8d065615f8a5a4ca1e8c96a468b356584236ece5b164ec8d8a52b1878064f4e391ecf4f32885e301",
};

const IRIS_1_21_1: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.8.8+1.21.1-fabric
        pinned_version_id: Some("zsoi0dso"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.8.8+mc1.21.1.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/zsoi0dso/iris-fabric-1.8.8%2Bmc1.21.1.jar",
    sha1: "4e0df4011503b4b36ba69877ea7247c1a47fea00",
    sha512: "2e6ba2ffa1e1a6799288245a7e0ac68ee8df1d41b98362189df58f535cae34fa9277801e4136633467341b7dae5be0e5c698011b480b3d91b66d3dd4f7567aa6",
};

const IRIS_26_1_2: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.10.9+26.1-fabric
        pinned_version_id: Some("MwcLS51S"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.10.9+mc26.1.1.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/MwcLS51S/iris-fabric-1.10.9%2Bmc26.1.1.jar",
    sha1: "c30e04509a1b284372cb9037b07714d4223ae91a",
    sha512: "01714943b36e7b78618bf133a20da489197322e20ebc2d9858f15bb57ac198fdab23dac6c917d6239ad3fe2e7c47f53fb387d475805eb7269fbfc16e30664155",
};

const IRIS_1_21_4: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.8.8+1.21.4-fabric
        pinned_version_id: Some("Ca054sTe"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.8.8+mc1.21.4.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/Ca054sTe/iris-fabric-1.8.8%2Bmc1.21.4.jar",
    sha1: "54f7ab6450530bdca2ba44887b53458f78a256ef",
    sha512: "5296c4b0c0be6d5259b985577154c02e6534818465205e6995b5229b26414b423d333199152693118a897f31312e4de051abe28df7d0dd0950c8b649e54a50a0",
};

const IRIS_1_21_5: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.8.11+1.21.5-fabric
        pinned_version_id: Some("U6evbjd0"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.8.11+mc1.21.5.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/U6evbjd0/iris-fabric-1.8.11%2Bmc1.21.5.jar",
    sha1: "3806a7c76347bcfd9f02b1317a5ddd1541bd24a7",
    sha512: "f87af0c7fbfa55657b0c0424dc8f20c9c507e4330a69faa83964b9c76f493be5cb19957937de6550ed220449c3c19cb41cbcfc163a12a72b581331d1d8f2958e",
};

const IRIS_1_21_8: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.9.6+1.21.8-fabric
        pinned_version_id: Some("Rhzf61g1"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.9.6+mc1.21.8.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/Rhzf61g1/iris-fabric-1.9.6%2Bmc1.21.8.jar",
    sha1: "70fc97aa5eef2df2085a078ecb17d6bfce6756dd",
    sha512: "7bbc094462fb05b008051632e944ce274ce9ad57bdcf9dd6608ed814b76e9ce530ea0ff66593ec5955899aaa46877e25e5a67dd46c4800f29419fd8c7fb531bb",
};

const IRIS_1_21_10: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.9.7+1.21.10-fabric
        pinned_version_id: Some("a98UkgML"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.9.7+mc1.21.10.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/a98UkgML/iris-fabric-1.9.7%2Bmc1.21.10.jar",
    sha1: "f96d48791a372edb0fa3adfc80848c4f27eae737",
    sha512: "765837034be497b83ceef1a46dfdb305a9edf0c05762979d261b3917b6513ce25158d74252315523157bc02217354da36686479f0e09c1ae453a987fb9f8bfb3",
};

const IRIS_1_21_11: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.10.8+1.21.11-fabric
        pinned_version_id: Some("ka9PDlsN"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.10.8+mc1.21.11.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/ka9PDlsN/iris-fabric-1.10.8%2Bmc1.21.11.jar",
    sha1: "acfbe6d065b6c35d85c14da04d35e073363f3acf",
    sha512: "f0cad4b6af593b6fc25738c4ef5a2b346125f9693d25a0d486858e54798d2ea87b24d1497e1bb4391729d7d9e490f42771f7fb468d4e1420e372d8643f9e2055",
};

const IRIS_26_2: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.11.4+26.2-fabric
        pinned_version_id: Some("gxZWWnKH"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.11.4+mc26.2.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/gxZWWnKH/iris-fabric-1.11.4%2Bmc26.2.jar",
    sha1: "bd0b24731a94b8fe164531e6345718d30ab08ed2",
    sha512: "dee955580976aebc92373f5c2d88398ad1019b043c6254a41fe7ab8a6ca3a5ff29d58df2b22ec43a31198beb769e814658eef06fbf980066a2e2c216eeafd32a",
};

const IRIS_26_3: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.12.3+26.3-fabric
        pinned_version_id: Some("fvZhQOqk"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.12.3+mc26.3.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/fvZhQOqk/iris-fabric-1.12.3%2Bmc26.3.jar",
    sha1: "49a06bbc38247351712248fcca0609e3e408a7aa",
    sha512: "c6c3017eec6cf816bd672389d0332f2d3f99f54131aaf2c0644d2f8adc9251e6391d0a2228905d6b0b021f1dcb84ef532969ec495b258150080cbfb405510b3b",
};

const IRIS_26_4: IrisSpec = IrisSpec {
    mod_spec: ModSpec {
        slug: "iris",
        project_id: "YL57xq9U",
        // Iris 1.12.4+26.4-fabric
        pinned_version_id: Some("ZPKMScvh"),
        display_name: "Iris",
    },
    file_name: "iris-fabric-1.12.4+mc26.4.jar",
    url: "https://cdn.modrinth.com/data/YL57xq9U/versions/ZPKMScvh/iris-fabric-1.12.4%2Bmc26.4.jar",
    sha1: "5f0fa6765538422f32fd03f8145f7fd99ea16c81",
    sha512: "fa6d570ea23344e18ae9411fa6d15a6bd5271dead1a246ea6a65160555b399d05da444d4ee44a3f2eb1a08af4f327e38c621c57247b296deda3ed36ff7619cae",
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
        iris: Some(IRIS_1_20_1),
        fabric_api_jar: "fabric-api-0.92.13+1.20.1.jar",
        sodium_jar: "sodium-fabric-0.5.13+mc1.20.1.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.20.1.jar",
        bridge_sha256: "21ca5351159f0541fd8dfe9cf4f1c87847141cbc467fe4757ca7d0e6a38444bb",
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
        iris: Some(IRIS_1_21_1),
        fabric_api_jar: "fabric-api-0.116.19+1.21.1.jar",
        sodium_jar: "sodium-fabric-0.6.13+mc1.21.1.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.1.jar",
        bridge_sha256: "a36e9e25a84e28cb43eccbdc393e23c4522be272b91dd5bc1a9c227f7d207ef4",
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
        iris: Some(IRIS_26_1_2),
        fabric_api_jar: "fabric-api-0.155.4+26.1.2.jar",
        sodium_jar: "sodium-fabric-0.8.10+mc26.1.2.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+26.1.2.jar",
        bridge_sha256: "ddb28089ebaac64bfe2384e8502ad85ef8ccff257a246addd7e4f803ae30ecb7",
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
        iris: Some(IRIS_1_21_4),
        fabric_api_jar: "fabric-api-0.119.4+1.21.4.jar",
        sodium_jar: "sodium-fabric-0.6.13+mc1.21.4.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.4.jar",
        bridge_sha256: "f55fab59200c1718f4a1c46ee598cb4e92dc5699fd1e76ea0378b4db1fe36a4f",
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
        iris: Some(IRIS_1_21_5),
        fabric_api_jar: "fabric-api-0.128.2+1.21.5.jar",
        sodium_jar: "sodium-fabric-0.6.13+mc1.21.5.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.5.jar",
        bridge_sha256: "f2dbf07de9397f50f872b8d9154e6bab73682e43f310168bec1e3d3474181cd3",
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
        iris: Some(IRIS_1_21_8),
        fabric_api_jar: "fabric-api-0.128.2+1.21.6.jar",
        sodium_jar: "sodium-fabric-0.7.3+mc1.21.8.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.6.jar",
        bridge_sha256: "a857d35e5c49eede0e10c13f4f9be44637146baa21436cf57b82c9694a3207cc",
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
        iris: Some(IRIS_1_21_8),
        fabric_api_jar: "fabric-api-0.136.1+1.21.8.jar",
        sodium_jar: "sodium-fabric-0.7.3+mc1.21.8.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.8.jar",
        bridge_sha256: "9de7adfa2742c4c2d71be1dd157278fa71a70111ac316319874a47f30f537467",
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
        iris: Some(IRIS_1_21_10),
        fabric_api_jar: "fabric-api-0.138.4+1.21.10.jar",
        sodium_jar: "sodium-fabric-0.7.3+mc1.21.10.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.10.jar",
        bridge_sha256: "6283ac07cf9d40e441a2689956323fce94a6cf3bccd0c3846fafd54a8a05c2c3",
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
        iris: Some(IRIS_1_21_11),
        fabric_api_jar: "fabric-api-0.141.7+1.21.11.jar",
        sodium_jar: "sodium-fabric-0.8.15+mc1.21.11.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.11.jar",
        bridge_sha256: "7c55da550024da18397a07767cb277d0088c1235472c9cfbefab74ea5d116a89",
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
        iris: Some(IRIS_1_21_11),
        fabric_api_jar: "fabric-api-0.141.7+1.21.11.jar",
        sodium_jar: "sodium-fabric-0.8.15+mc1.21.11.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+1.21.11.jar",
        bridge_sha256: "7c55da550024da18397a07767cb277d0088c1235472c9cfbefab74ea5d116a89",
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
        iris: Some(IRIS_26_2),
        fabric_api_jar: "fabric-api-0.161.1+26.2.jar",
        sodium_jar: "sodium-fabric-0.9.4+mc26.2.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+26.2.jar",
        bridge_sha256: "4b6bc39ab3b3e47a0ed139943905c566b5b1d9ba9af67211b5773e14ef07afef",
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
        iris: Some(IRIS_26_3),
        fabric_api_jar: "fabric-api-0.169.0+26.3.jar",
        sodium_jar: "sodium-fabric-0.9.4+mc26.3.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+26.3.jar",
        bridge_sha256: "65784be612f9efa9418db9629c8c75fa61e361f5200240a3ae942164e894582a",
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
        iris: Some(IRIS_26_3),
        fabric_api_jar: "fabric-api-0.169.0+26.3.jar",
        sodium_jar: "sodium-fabric-0.9.4+mc26.3.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+26.3.jar",
        bridge_sha256: "65784be612f9efa9418db9629c8c75fa61e361f5200240a3ae942164e894582a",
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
        iris: Some(IRIS_26_4),
        fabric_api_jar: "fabric-api-0.169.3+26.4.jar",
        sodium_jar: "sodium-fabric-0.9.4+mc26.4.jar",
        bridge_jar: "mc-replay-client-bridge-0.4.2+26.4.jar",
        bridge_sha256: "337fac50fa84b09c35e6a8e11e2fc1e46676b33e72b5da7471014d6ca4c5af7f",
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
    /// A pinned Iris build exists for this spec.
    pub iris_supported: bool,
    /// The pinned Iris jar is present in the instance's `mods/` folder.
    pub iris_installed: bool,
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
            iris_supported: spec.iris.is_some(),
            iris_installed: installed && super::install::is_iris_installed(base_dir, spec),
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

    #[test]
    fn sodium_jar_pins_have_expected_prefix_and_extension() {
        for spec in SPECS {
            assert!(
                spec.sodium_jar.starts_with("sodium-fabric-") && spec.sodium_jar.ends_with(".jar"),
                "{} sodium_jar {} must start with sodium-fabric- and end with .jar",
                spec.id,
                spec.sodium_jar
            );
        }
    }

    #[test]
    fn every_iris_pin_is_exact_and_hashed() {
        for spec in SPECS {
            let iris = spec
                .iris
                .unwrap_or_else(|| panic!("{} has no pinned Iris", spec.id));
            assert_eq!(iris.mod_spec.slug, "iris");
            assert_eq!(iris.mod_spec.project_id, "YL57xq9U");
            assert!(iris.mod_spec.pinned_version_id.is_some_and(|v| v.len() == 8));
            assert!(iris.file_name.starts_with("iris-") && iris.file_name.ends_with(".jar"));
            assert!(iris.url.starts_with("https://cdn.modrinth.com/data/YL57xq9U/versions/"));
            assert!(iris.url.contains(iris.mod_spec.pinned_version_id.unwrap()));
            assert_eq!(iris.sha1.len(), 40, "{}", spec.id);
            assert!(iris.sha1.bytes().all(|b| b.is_ascii_hexdigit()));
            assert_eq!(iris.sha512.len(), 128, "{}", spec.id);
            assert!(iris.sha512.bytes().all(|b| b.is_ascii_hexdigit()));
        }
    }

    #[test]
    fn iris_builds_target_the_spec_minecraft_version() {
        // 1.21.6 shares the Sodium and Iris build that Modrinth publishes for 1.21.8.
        let expect = |id: &str, version_id: &str| {
            let iris = spec_by_id(id).unwrap().iris.unwrap();
            assert_eq!(iris.mod_spec.pinned_version_id, Some(version_id), "{id}");
        };
        expect("replay-preview-replaymod-1.20.1", "s5eFLITc");
        expect("replay-preview-flashback-1.21.1", "zsoi0dso");
        expect("replay-preview-flashback-26.1.2", "MwcLS51S");
        expect("replay-preview-flashback-1.21.6", "Rhzf61g1");
        expect("replay-preview-flashback-1.21.8", "Rhzf61g1");
        expect("replay-preview-replaymod-1.21.11", "ka9PDlsN");
        expect("replay-preview-flashback-26.4", "ZPKMScvh");
        // Same Minecraft version, same Iris pin regardless of backend.
        assert_eq!(
            spec_by_id("replay-preview-flashback-26.3").unwrap().iris,
            spec_by_id("replay-preview-replaymod-26.3").unwrap().iris
        );
    }

    #[test]
    fn iris_pins_are_unique_per_minecraft_version() {
        let mut by_mc: std::collections::HashMap<&str, &str> = std::collections::HashMap::new();
        for spec in SPECS {
            let file = spec.iris.unwrap().file_name;
            if let Some(prev) = by_mc.insert(spec.mc_version, file) {
                assert_eq!(prev, file, "{}", spec.mc_version);
            }
        }
        let mut files: Vec<&str> = by_mc.values().copied().collect();
        files.sort_unstable();
        files.dedup();
        // 1.21.6 and 1.21.8 are the only versions that share a jar.
        assert_eq!(files.len(), by_mc.len() - 1);
    }
}
