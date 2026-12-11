#!/usr/bin/env node
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const SEMVER_RE = /^\d+\.\d+\.\d+$/;
const LIB_REPO_URL = 'https://github.com/HexoLauncher/mc-replay-lib';
const BRIDGE_RELEASE_BASE = 'https://github.com/HexoLauncher/mc-replay-bridge/releases/download';

function usage() {
  console.error(
    'Usage: node scripts/bump-replay.mjs <lib|bridge> <version> [--root DIR] [--manifest FILE] [--no-lock]',
  );
  process.exit(1);
}

function parseArgs(argv) {
  const positional = [];
  let root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
  let manifestPath = null;
  let noLock = false;

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === '--root') {
      if (i + 1 >= argv.length) {
        console.error('ERROR: --root requires a directory argument');
        usage();
      }
      root = resolve(argv[++i]);
    } else if (arg === '--manifest') {
      if (i + 1 >= argv.length) {
        console.error('ERROR: --manifest requires a file argument');
        usage();
      }
      manifestPath = resolve(argv[++i]);
    } else if (arg === '--no-lock') {
      noLock = true;
    } else if (arg.startsWith('-')) {
      console.error(`ERROR: Unknown option: ${arg}`);
      usage();
    } else {
      positional.push(arg);
    }
  }

  if (positional.length !== 2) {
    usage();
  }

  const [source, version] = positional;
  if (source !== 'lib' && source !== 'bridge') {
    console.error(`ERROR: Invalid source "${source}" (expected "lib" or "bridge")`);
    process.exit(1);
  }
  if (!SEMVER_RE.test(version)) {
    console.error(`ERROR: Invalid version "${version}" (must match ^\\d+\\.\\d+\\.\\d+$)`);
    process.exit(1);
  }

  return { source, version, root, manifestPath, noLock };
}

function emitSummary(markdown) {
  process.stdout.write(`${markdown}\n`);
  const summaryFile = process.env.GITHUB_STEP_SUMMARY;
  if (summaryFile) {
    appendFileSync(summaryFile, `${markdown}\n`, 'utf8');
  }
}

function replaceExactlyOnce(text, regex, replacer, description) {
  let count = 0;
  const updated = text.replace(regex, (...args) => {
    count += 1;
    return replacer(...args);
  });
  if (count !== 1) {
    throw new Error(`Expected exactly 1 match for ${description}, found ${count}`);
  }
  return updated;
}

function runCommand(cmd, args, cwd) {
  execFileSync(cmd, args, {
    cwd,
    // Child output goes to stderr: the workflow captures stdout as the PR body summary.
    stdio: ['ignore', 2, 2],
    shell: process.platform === 'win32',
  });
}

async function bumpLib({ version, root, noLock }) {
  const cargoPath = join(root, 'src-tauri', 'Cargo.toml');
  const pkgPath = join(root, 'package.json');

  const newTag = `v${version}`;
  const newTarballUrl = `${LIB_REPO_URL}/releases/download/v${version}/mc-replay-editor-${version}.tgz`;

  const origCargo = readFileSync(cargoPath, 'utf8');
  let oldTag = null;
  const nextCargo = replaceExactlyOnce(
    origCargo,
    /^(mc-replay-lib\s*=\s*\{[^\r\n]*\bgit\s*=\s*"https:\/\/github\.com\/HexoLauncher\/mc-replay-lib"[^\r\n]*\btag\s*=\s*")([^"]+)("[^\r\n]*\})/m,
    (_m, pre, currentTag, post) => {
      oldTag = currentTag;
      return `${pre}${newTag}${post}`;
    },
    'mc-replay-lib git tag in src-tauri/Cargo.toml',
  );

  const origPkg = readFileSync(pkgPath, 'utf8');
  let oldTarballUrl = null;
  const nextPkg = replaceExactlyOnce(
    origPkg,
    /("mc-replay-editor"\s*:\s*")([^"]+)(")/,
    (_m, pre, currentUrl, post) => {
      oldTarballUrl = currentUrl;
      return `${pre}${newTarballUrl}${post}`;
    },
    'mc-replay-editor dependency in package.json',
  );

  const cargoChanged = nextCargo !== origCargo;
  const pkgChanged = nextPkg !== origPkg;

  if (cargoChanged) {
    writeFileSync(cargoPath, nextCargo, 'utf8');
  }
  if (pkgChanged) {
    writeFileSync(pkgPath, nextPkg, 'utf8');
  }

  const lockActions = [];
  if (!noLock) {
    if (cargoChanged) {
      runCommand('cargo', ['update', '-p', 'mc-replay-lib'], join(root, 'src-tauri'));
      lockActions.push('`src-tauri/Cargo.lock` updated via `cargo update -p mc-replay-lib`');
    }
    if (pkgChanged) {
      runCommand('pnpm', ['install', '--lockfile-only'], root);
      lockActions.push('`pnpm-lock.yaml` updated via `pnpm install --lockfile-only`');
    }
  }

  const lines = [
    `### Bump mc-replay-lib to ${newTag}`,
    '',
    `- \`src-tauri/Cargo.toml\` (\`mc-replay-lib\`): \`${oldTag}\` → \`${newTag}\`${cargoChanged ? '' : ' (unchanged)'}`,
    `- \`package.json\` (\`mc-replay-editor\`): \`${oldTarballUrl}\` → \`${newTarballUrl}\`${pkgChanged ? '' : ' (unchanged)'}`,
  ];
  if (lockActions.length > 0) {
    for (const action of lockActions) {
      lines.push(`- ${action}`);
    }
  } else if (!cargoChanged && !pkgChanged) {
    lines.push('- No files modified (already at target version).');
  } else if (noLock) {
    lines.push('- Lockfile updates skipped (`--no-lock`).');
  }

  emitSummary(lines.join('\n'));
}

async function downloadBuffer(url) {
  const res = await fetch(url, {
    headers: { 'User-Agent': 'HexoLauncher-bump-replay' },
  });
  if (!res.ok) {
    throw new Error(`HTTP ${res.status} ${res.statusText} fetching ${url}`);
  }
  return Buffer.from(await res.arrayBuffer());
}

async function loadBridgeManifest(version, manifestPath) {
  if (manifestPath) {
    return JSON.parse(readFileSync(manifestPath, 'utf8'));
  }
  const url = `${BRIDGE_RELEASE_BASE}/v${version}/MANIFEST.json`;
  const buf = await downloadBuffer(url);
  return JSON.parse(buf.toString('utf8'));
}

async function bumpBridge({ version, root, manifestPath }) {
  const specPath = join(root, 'src-tauri', 'src', 'replay_preview', 'spec.rs');
  const origSpec = readFileSync(specPath, 'utf8');

  const manifest = await loadBridgeManifest(version, manifestPath);
  if (manifest.version !== version) {
    throw new Error(
      `Manifest version mismatch: expected "${version}", got "${manifest.version}"`,
    );
  }
  if (!Array.isArray(manifest.files) || manifest.files.length === 0) {
    throw new Error('Manifest has no files entries');
  }

  const apiMatch = origSpec.match(/pub\s+const\s+BRIDGE_API_VERSION\s*:\s*u32\s*=\s*(\d+)\s*;/);
  if (!apiMatch) {
    throw new Error(`Could not find BRIDGE_API_VERSION in ${specPath}`);
  }
  const expectedApiVersion = Number.parseInt(apiMatch[1], 10);
  if (manifest.api_version !== expectedApiVersion) {
    throw new Error(
      `Bridge API version changed (HexoLauncher expects ${expectedApiVersion}, manifest has ${manifest.api_version}); manual code update is required before bumping.`,
    );
  }

  const byMc = new Map();
  for (const entry of manifest.files) {
    if (
      typeof entry.minecraft !== 'string' ||
      typeof entry.filename !== 'string' ||
      typeof entry.sha256 !== 'string' ||
      typeof entry.size !== 'number'
    ) {
      throw new Error(`Invalid manifest entry: ${JSON.stringify(entry)}`);
    }
    if (byMc.has(entry.minecraft)) {
      throw new Error(`Duplicate manifest entry for Minecraft ${entry.minecraft}`);
    }
    byMc.set(entry.minecraft, entry);
  }

  let verifiedCount = 0;
  if (!manifestPath) {
    for (const entry of manifest.files) {
      const url = `${BRIDGE_RELEASE_BASE}/v${version}/${entry.filename}`;
      const buf = await downloadBuffer(url);
      if (buf.length !== entry.size) {
        throw new Error(
          `Size mismatch for ${entry.filename}: manifest=${entry.size}, downloaded=${buf.length}`,
        );
      }
      const actualSha = createHash('sha256').update(buf).digest('hex');
      if (actualSha !== entry.sha256.toLowerCase()) {
        throw new Error(
          `SHA-256 mismatch for ${entry.filename}: manifest=${entry.sha256}, downloaded=${actualSha}`,
        );
      }
      verifiedCount += 1;
    }
  }

  const newRelease = `v${version}`;
  let oldRelease = null;
  let nextSpec = replaceExactlyOnce(
    origSpec,
    /(pub\s+const\s+BRIDGE_RELEASE\s*:\s*&str\s*=\s*")([^"]+)(";)/,
    (_m, pre, currentRelease, post) => {
      oldRelease = currentRelease;
      return `${pre}${newRelease}${post}`;
    },
    'BRIDGE_RELEASE in spec.rs',
  );

  const usedMc = new Set();
  const specChanges = [];
  let specCount = 0;

  function findSpecBlocks(src) {
    const blocks = [];
    const re = /\bPreviewSpec\s*\{/g;
    let m;
    while ((m = re.exec(src)) !== null) {
      const openIdx = m.index + m[0].length - 1;
      let depth = 0;
      let inStr = false;
      let escaped = false;
      let closeIdx = -1;
      for (let i = openIdx; i < src.length; i++) {
        const ch = src[i];
        if (inStr) {
          if (escaped) {
            escaped = false;
          } else if (ch === '\\') {
            escaped = true;
          } else if (ch === '"') {
            inStr = false;
          }
          continue;
        }
        if (ch === '"') {
          inStr = true;
        } else if (ch === '{') {
          depth += 1;
        } else if (ch === '}') {
          depth -= 1;
          if (depth === 0) {
            closeIdx = i + 1;
            break;
          }
        }
      }
      if (closeIdx === -1) {
        throw new Error(`Unclosed PreviewSpec block starting at offset ${m.index}`);
      }
      // Skip struct and impl blocks (`pub struct PreviewSpec { ... }`, `impl PreviewSpec { ... }`)
      const prefix = src.slice(Math.max(0, m.index - 16), m.index);
      if (/\b(?:struct|impl)\s+$/.test(prefix)) {
        re.lastIndex = closeIdx;
        continue;
      }
      blocks.push({ start: m.index, end: closeIdx });
      re.lastIndex = closeIdx;
    }
    return blocks;
  }

  const blocks = findSpecBlocks(nextSpec);
  const parts = [];
  let cursor = 0;
  for (const { start, end } of blocks) {
    const block = nextSpec.slice(start, end);
    specCount += 1;
    const idMatch = block.match(/\bid:\s*"([^"]+)"/);
    const mcMatch = block.match(/\bmc_version:\s*"([^"]+)"/);
    if (!idMatch || !mcMatch) {
      throw new Error(`Could not parse id/mc_version in PreviewSpec block:\n${block.slice(0, 120)}`);
    }
    const specId = idMatch[1];
    const mcVersion = mcMatch[1];
    const entry = byMc.get(mcVersion);
    if (!entry) {
      throw new Error(
        `No MANIFEST.json entry for Minecraft ${mcVersion} (required by spec ${specId})`,
      );
    }
    usedMc.add(mcVersion);

    let oldJar = null;
    let updatedBlock = replaceExactlyOnce(
      block,
      /(\bbridge_jar:\s*")([^"]+)(")/,
      (_m, pre, cur, post) => {
        oldJar = cur;
        return `${pre}${entry.filename}${post}`;
      },
      `bridge_jar in ${specId}`,
    );

    let oldSha = null;
    const newSha = entry.sha256.toLowerCase();
    updatedBlock = replaceExactlyOnce(
      updatedBlock,
      /(\bbridge_sha256:\s*")([^"]+)(")/,
      (_m, pre, cur, post) => {
        oldSha = cur;
        return `${pre}${newSha}${post}`;
      },
      `bridge_sha256 in ${specId}`,
    );

    specChanges.push({
      specId,
      mcVersion,
      oldJar,
      newJar: entry.filename,
      oldSha,
      newSha,
      changed: oldJar !== entry.filename || oldSha !== newSha,
    });

    parts.push(nextSpec.slice(cursor, start), updatedBlock);
    cursor = end;
  }
  parts.push(nextSpec.slice(cursor));
  nextSpec = parts.join('');

  if (specCount === 0) {
    throw new Error(`No PreviewSpec blocks found in ${specPath}`);
  }

  const unusedEntries = manifest.files.filter((e) => !usedMc.has(e.minecraft));
  for (const entry of unusedEntries) {
    console.error(
      `WARNING: Manifest entry for Minecraft ${entry.minecraft} (${entry.filename}) is not used by any PreviewSpec in spec.rs (adding a new MC version requires manual work).`,
    );
  }

  const specChanged = nextSpec !== origSpec;
  if (specChanged) {
    writeFileSync(specPath, nextSpec, 'utf8');
  }

  const changedSpecs = specChanges.filter((s) => s.changed);
  const lines = [
    `### Bump mc-replay-bridge to ${newRelease}`,
    '',
    `- \`BRIDGE_RELEASE\`: \`${oldRelease}\` → \`${newRelease}\`${oldRelease === newRelease ? ' (unchanged)' : ''}`,
    `- \`BRIDGE_API_VERSION\`: \`${expectedApiVersion}\` (matched)`,
    `- Specs checked: ${specCount} (${changedSpecs.length} updated)`,
  ];
  if (verifiedCount > 0) {
    lines.push(`- Downloaded and verified ${verifiedCount} bridge jars (size + SHA-256).`);
  }
  if (changedSpecs.length > 0) {
    lines.push('');
    lines.push('| Spec | Jar | SHA-256 |');
    lines.push('| --- | --- | --- |');
    for (const s of changedSpecs) {
      lines.push(
        `| \`${s.specId}\` | \`${s.oldJar}\` → \`${s.newJar}\` | \`${s.oldSha.slice(0, 12)}\` → \`${s.newSha.slice(0, 12)}\` |`,
      );
    }
  } else if (!specChanged) {
    lines.push('- No files modified (already at target version).');
  }
  if (unusedEntries.length > 0) {
    lines.push('');
    lines.push(
      `> Warning: unused manifest entries (manual spec update needed for new MC versions): ${unusedEntries.map((e) => `\`${e.minecraft}\``).join(', ')}`,
    );
  }

  emitSummary(lines.join('\n'));
}

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.source === 'lib') {
    await bumpLib(opts);
  } else {
    await bumpBridge(opts);
  }
}

main().catch((err) => {
  console.error(`ERROR: ${err instanceof Error ? err.message : String(err)}`);
  process.exit(1);
});
