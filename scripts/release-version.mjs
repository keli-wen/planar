import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const DEFAULT_ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));

const SEMVER_RE =
  /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?(?:\+([0-9A-Za-z-]+(?:\.[0-9A-Za-z-]+)*))?$/;

const WORKSPACE_PACKAGE_RE = /(\[workspace\.package\][\s\S]*?^\s*version\s*=\s*")([^"]+)(")/m;

export function normalizeVersion(raw, { requireVPrefix = false } = {}) {
  if (typeof raw !== "string" || raw.trim().length === 0) {
    throw new Error("Version must be a non-empty SemVer string (e.g. 0.1.0 or v0.1.0-alpha.1).");
  }
  const trimmed = raw.trim();
  if (requireVPrefix && !trimmed.startsWith("v")) {
    throw new Error(`Release tag '${trimmed}' must start with 'v' (e.g. v0.1.0).`);
  }
  const version = trimmed.startsWith("v") ? trimmed.slice(1) : trimmed;
  if (!SEMVER_RE.test(version)) {
    throw new Error(
      `Invalid SemVer '${trimmed}'. Expected X.Y.Z or X.Y.Z-prerelease (e.g. 0.1.0, 0.1.0-alpha.1).`,
    );
  }
  return version;
}

export function isPrerelease(version) {
  return version.includes("-");
}

export function readCargoWorkspaceVersion(cargoToml) {
  const match = cargoToml.match(WORKSPACE_PACKAGE_RE);
  return match?.[2] ?? null;
}

export function replaceCargoWorkspaceVersion(cargoToml, nextVersion) {
  if (!WORKSPACE_PACKAGE_RE.test(cargoToml)) {
    throw new Error("Could not locate [workspace.package] version in Cargo.toml.");
  }
  return cargoToml.replace(WORKSPACE_PACKAGE_RE, `$1${nextVersion}$3`);
}

const PLUGIN_MANIFEST_PATHS = [
  ["plugins", "planar", ".antigravity-plugin", "plugin.json"],
  ["plugins", "planar", ".claude-plugin", "plugin.json"],
  ["plugins", "planar", ".codex-plugin", "plugin.json"],
];

const CLAUDE_MARKETPLACE_PATH = [".claude-plugin", "marketplace.json"];

export function readLockstepVersions(rootDir = DEFAULT_ROOT) {
  const cargoPath = join(rootDir, "Cargo.toml");
  const pkgPath = join(rootDir, "package.json");
  const tauriPath = join(rootDir, "src-tauri", "tauri.conf.json");
  const lockPath = join(rootDir, "package-lock.json");

  const cargo = readCargoWorkspaceVersion(readFileSync(cargoPath, "utf8"));
  const pkgJson = JSON.parse(readFileSync(pkgPath, "utf8"));
  const tauriConf = JSON.parse(readFileSync(tauriPath, "utf8"));

  let packageLock = null;
  let packageLockRoot = null;
  if (existsSync(lockPath)) {
    const lockJson = JSON.parse(readFileSync(lockPath, "utf8"));
    packageLock = lockJson.version ?? null;
    packageLockRoot = lockJson.packages?.[""]?.version ?? null;
  }

  const pluginManifests = {};
  for (const segs of PLUGIN_MANIFEST_PATHS) {
    const rel = segs.join("/");
    const abs = join(rootDir, ...segs);
    if (!existsSync(abs)) {
      pluginManifests[rel] = { exists: false, version: null };
      continue;
    }
    const parsed = JSON.parse(readFileSync(abs, "utf8"));
    pluginManifests[rel] = {
      exists: true,
      version: typeof parsed.version === "string" && parsed.version.trim().length > 0 ? parsed.version : null,
    };
  }

  let claudeMarketplace = { exists: false, plugins: null };
  const marketPath = join(rootDir, ...CLAUDE_MARKETPLACE_PATH);
  if (existsSync(marketPath)) {
    const marketJson = JSON.parse(readFileSync(marketPath, "utf8"));
    claudeMarketplace = {
      exists: true,
      plugins: Array.isArray(marketJson.plugins)
        ? marketJson.plugins.map((p) => ({
            name: p?.name ?? "unknown",
            version: typeof p?.version === "string" && p.version.trim().length > 0 ? p.version : null,
          }))
        : null,
    };
  }

  return {
    cargo,
    packageJson: pkgJson.version ?? null,
    tauri: tauriConf.version ?? null,
    packageLock,
    packageLockRoot,
    pluginManifests,
    claudeMarketplace,
  };
}

export function checkReleaseVersion(rootDir = DEFAULT_ROOT, { expectedTag = null } = {}) {
  const versions = readLockstepVersions(rootDir);
  if (!versions.cargo || !versions.packageJson || !versions.tauri) {
    throw new Error("Could not read version from Cargo.toml, package.json, or src-tauri/tauri.conf.json.");
  }
  if (versions.cargo !== versions.packageJson || versions.cargo !== versions.tauri) {
    throw new Error(
      `Lockstep version mismatch: Cargo.toml=${versions.cargo}, package.json=${versions.packageJson}, src-tauri/tauri.conf.json=${versions.tauri}`,
    );
  }
  if (versions.packageLock !== null && versions.packageLock !== versions.cargo) {
    throw new Error(
      `package-lock.json version (${versions.packageLock}) does not match Cargo.toml (${versions.cargo}). Run 'npm run release:bump -- ${versions.cargo}' to sync.`,
    );
  }
  if (versions.packageLockRoot !== null && versions.packageLockRoot !== versions.cargo) {
    throw new Error(
      `package-lock.json packages[""].version (${versions.packageLockRoot}) does not match Cargo.toml (${versions.cargo}).`,
    );
  }
  for (const [rel, entry] of Object.entries(versions.pluginManifests ?? {})) {
    if (!entry.exists) {
      throw new Error(`Missing required lockstep manifest: ${rel}`);
    }
    if (!entry.version) {
      throw new Error(`Missing required version field in ${rel}`);
    }
    if (entry.version !== versions.cargo) {
      throw new Error(
        `Lockstep version mismatch: ${rel}=${entry.version} does not match Cargo.toml=${versions.cargo}`,
      );
    }
  }
  const marketRel = CLAUDE_MARKETPLACE_PATH.join("/");
  if (!versions.claudeMarketplace?.exists) {
    throw new Error(`Missing required lockstep manifest: ${marketRel}`);
  }
  if (!Array.isArray(versions.claudeMarketplace.plugins) || versions.claudeMarketplace.plugins.length === 0) {
    throw new Error(`${marketRel} must declare a non-empty plugins array.`);
  }
  for (const entry of versions.claudeMarketplace.plugins) {
    if (!entry.version) {
      throw new Error(`${marketRel} plugin '${entry.name}' is missing required version field.`);
    }
    if (entry.version !== versions.cargo) {
      throw new Error(
        `Lockstep version mismatch: ${marketRel} plugin '${entry.name}' version=${entry.version} does not match Cargo.toml=${versions.cargo}`,
      );
    }
  }

  const version = normalizeVersion(versions.cargo);
  if (expectedTag !== null) {
    const tagVersion = normalizeVersion(expectedTag, { requireVPrefix: true });
    if (tagVersion !== version) {
      throw new Error(
        `Tag '${expectedTag}' (${tagVersion}) does not match lockstep manifest version (${version}).`,
      );
    }
  }

  return {
    version,
    tag: `v${version}`,
    prerelease: isPrerelease(version),
  };
}

function updateJsonVersion(filePath, nextVersion, { syncLockRoot = false } = {}) {
  const raw = readFileSync(filePath, "utf8");
  const parsed = JSON.parse(raw);
  parsed.version = nextVersion;
  if (syncLockRoot && parsed.packages?.[""]) {
    parsed.packages[""].version = nextVersion;
  }
  const trailingNewline = raw.endsWith("\n") ? "\n" : "";
  return `${JSON.stringify(parsed, null, 2)}${trailingNewline}`;
}

function updateMarketplacePluginVersions(filePath, nextVersion) {
  const raw = readFileSync(filePath, "utf8");
  const parsed = JSON.parse(raw);
  if (!Array.isArray(parsed.plugins) || parsed.plugins.length === 0) {
    throw new Error(`${CLAUDE_MARKETPLACE_PATH.join("/")} must declare a non-empty plugins array.`);
  }
  for (const plugin of parsed.plugins) {
    if (typeof plugin?.version !== "string" || plugin.version.trim().length === 0) {
      throw new Error(
        `${CLAUDE_MARKETPLACE_PATH.join("/")} plugin '${plugin?.name ?? "unknown"}' is missing required version field.`,
      );
    }
    plugin.version = nextVersion;
  }
  const trailingNewline = raw.endsWith("\n") ? "\n" : "";
  return `${JSON.stringify(parsed, null, 2)}${trailingNewline}`;
}

export function bumpReleaseVersion(rootDir = DEFAULT_ROOT, nextRawVersion, { dryRun = false } = {}) {
  const current = readLockstepVersions(rootDir);
  const nextVersion = normalizeVersion(nextRawVersion);

  const cargoPath = join(rootDir, "Cargo.toml");
  const pkgPath = join(rootDir, "package.json");
  const tauriPath = join(rootDir, "src-tauri", "tauri.conf.json");
  const lockPath = join(rootDir, "package-lock.json");

  const nextCargo = replaceCargoWorkspaceVersion(readFileSync(cargoPath, "utf8"), nextVersion);
  const nextPkg = updateJsonVersion(pkgPath, nextVersion);
  const nextTauri = updateJsonVersion(tauriPath, nextVersion);

  const pendingWrites = [
    [cargoPath, nextCargo],
    [pkgPath, nextPkg],
    [tauriPath, nextTauri],
  ];
  const updatedFiles = ["Cargo.toml", "package.json", "src-tauri/tauri.conf.json"];
  if (existsSync(lockPath)) {
    pendingWrites.push([lockPath, updateJsonVersion(lockPath, nextVersion, { syncLockRoot: true })]);
    updatedFiles.push("package-lock.json");
  }
  for (const segs of PLUGIN_MANIFEST_PATHS) {
    const rel = segs.join("/");
    const abs = join(rootDir, ...segs);
    if (!existsSync(abs)) {
      throw new Error(`Missing required lockstep manifest: ${rel}`);
    }
    pendingWrites.push([abs, updateJsonVersion(abs, nextVersion)]);
    updatedFiles.push(rel);
  }
  const marketRel = CLAUDE_MARKETPLACE_PATH.join("/");
  const marketPath = join(rootDir, ...CLAUDE_MARKETPLACE_PATH);
  if (!existsSync(marketPath)) {
    throw new Error(`Missing required lockstep manifest: ${marketRel}`);
  }
  pendingWrites.push([marketPath, updateMarketplacePluginVersions(marketPath, nextVersion)]);
  updatedFiles.push(marketRel);

  if (!dryRun) {
    for (const [dest, content] of pendingWrites) {
      writeFileSync(dest, content, "utf8");
    }
  }

  return {
    previousVersion: current.cargo,
    nextVersion,
    tag: `v${nextVersion}`,
    prerelease: isPrerelease(nextVersion),
    dryRun,
    updatedFiles,
  };
}

export function rewriteReleaseAssetLinks(markdown, { repo, tag }) {
  const rawBase = `https://raw.githubusercontent.com/${repo}/${tag}/releases/assets/`;
  return markdown.replaceAll("../../releases/assets/", rawBase);
}

export function renderReleaseNotes(
  rootDir = DEFAULT_ROOT,
  { tag, repo = "keli-wen/planar", macosSigned = false } = {},
) {
  const version = normalizeVersion(tag, { requireVPrefix: true });
  const normalizedTag = `v${version}`;
  const docPath = join(rootDir, "docs", "releases", `${normalizedTag}.md`);
  const overviewRel = `releases/assets/planar-${version}-overview.png`;
  const overviewPath = join(rootDir, overviewRel);

  const macosNote = macosSigned
    ? "Drag **Planar.app** into `/Applications` and open it directly (Developer ID signed and notarized)."
    : [
        "Drag **Planar.app** into `/Applications`. Because this experimental release is **ad-hoc signed (not yet Apple-notarized)**, macOS Gatekeeper will warn on first launch from a browser download — clear the quarantine flag once:",
        "",
        "```bash",
        "xattr -cr /Applications/Planar.app",
        "open -a /Applications/Planar.app",
        "```",
      ].join("\n");

  const downloadsBlock = [
    "## Downloads & Quick Install",
    "",
    "### macOS Desktop & Menu-Bar App (Apple Silicon & Intel Universal)",
    `Download \`Planar-${normalizedTag}-universal-macos.dmg\`.`,
    "",
    macosNote,
    "",
    "### Native CLI, Local Web UI & Read-Only MCP (`planar`)",
    `Download the archive matching your platform (\`planar-${normalizedTag}-<target>.tar.gz\` / \`.zip\`), extract \`planar\` onto your \`PATH\`, and run:`,
    "",
    "```bash",
    "planar --version",
    "planar serve          # Local dashboard at http://127.0.0.1:4310 (zero-fork UI bundled)",
    "planar mcp config     # Ready-to-paste read-only MCP config for your agent client",
    "```",
    "",
    "Each CLI archive also bundles the matching end-user Agent Skills at `skills/planar/SKILL.md` and `skills/planar-wrapup/SKILL.md`.",
    "",
    "### Verify Checksums",
    "```bash",
    "shasum -a 256 -c SHA256SUMS.txt   # macOS / BSD",
    "sha256sum -c SHA256SUMS.txt       # Linux",
    "```",
    "",
    "---",
  ].join("\n");

  const sections = [];
  if (existsSync(docPath)) {
    const authored = rewriteReleaseAssetLinks(readFileSync(docPath, "utf8").trim(), {
      repo,
      tag: normalizedTag,
    });
    sections.push(authored, "");
  } else if (existsSync(overviewPath)) {
    const rawUrl = `https://raw.githubusercontent.com/${repo}/${normalizedTag}/${overviewRel}`;
    sections.push(
      `![Planar ${version} overview](${rawUrl})`,
      "",
      "_Header illustration generated via `cospan-codex` (`$imagegen`, Notion Editorial style)._",
      "",
    );
  }
  sections.push(downloadsBlock);
  return `${sections.join("\n")}\n`;
}

function printUsage() {
  console.error(`Usage:
  node scripts/release-version.mjs check [--tag vX.Y.Z] [--json]
  node scripts/release-version.mjs bump <version> [--dry-run]
  node scripts/release-version.mjs notes --tag vX.Y.Z [--repo owner/name] [--macos-signed true|false] [--out path]`);
}

function runCli(argv) {
  const [command, ...rest] = argv;
  if (!command || command === "-h" || command === "--help") {
    printUsage();
    process.exit(command ? 0 : 1);
  }

  if (command === "check") {
    let expectedTag = null;
    let jsonOut = false;
    for (let i = 0; i < rest.length; i += 1) {
      const arg = rest[i];
      if (arg === "--json") {
        jsonOut = true;
      } else if (arg === "--tag") {
        expectedTag = rest[i + 1] ?? "";
        i += 1;
      } else {
        throw new Error(`Unknown option for check: ${arg}`);
      }
    }
    const result = checkReleaseVersion(DEFAULT_ROOT, { expectedTag });
    if (jsonOut) {
      console.log(JSON.stringify(result));
    } else {
      console.log(
        `Release version lockstep OK: ${result.version} (tag=${result.tag}, prerelease=${result.prerelease})`,
      );
    }
    return;
  }

  if (command === "bump") {
    let versionArg = null;
    let dryRun = false;
    for (const arg of rest) {
      if (arg === "--dry-run") {
        dryRun = true;
      } else if (!arg.startsWith("-") && versionArg === null) {
        versionArg = arg;
      } else {
        throw new Error(`Unexpected argument for bump: ${arg}`);
      }
    }
    if (!versionArg) {
      throw new Error("Missing target version. Example: npm run release:bump -- 0.1.0");
    }
    const result = bumpReleaseVersion(DEFAULT_ROOT, versionArg, { dryRun });
    const mode = dryRun ? "[dry-run] Would update" : "Updated";
    console.log(
      `${mode} lockstep version: ${result.previousVersion ?? "unknown"} -> ${result.nextVersion} (${result.updatedFiles.join(", ")})`,
    );
    if (!dryRun) {
      console.log(`Next steps (remember Human Authorization Gate before commit/tag/push):
  1. cargo check --workspace        # Refresh Cargo.lock
  2. Generate Notion-style release overview image via cospan-codex ($imagegen) -> releases/assets/planar-${result.nextVersion}-overview.png
     Record prompt in releases/assets/prompt.json and author docs/releases/${result.tag}.md (see docs/releases/README.md)
  3. npm run verify                 # Full offline lint, hygiene, Rust, UI, release & hook gates
  4. (After explicit human approval)
     git add Cargo.toml Cargo.lock package.json package-lock.json src-tauri/tauri.conf.json docs/releases releases/assets
     git commit -m "release: ${result.tag}"
     git tag -a ${result.tag} -m "Planar ${result.tag}"
     git push origin master ${result.tag}`);
    }
    return;
  }

  if (command === "notes") {
    let tag = null;
    let repo = "keli-wen/planar";
    let macosSigned = false;
    let outPath = null;
    for (let i = 0; i < rest.length; i += 1) {
      const arg = rest[i];
      if (arg === "--tag") {
        tag = rest[i + 1] ?? "";
        i += 1;
      } else if (arg === "--repo") {
        repo = rest[i + 1] ?? repo;
        i += 1;
      } else if (arg === "--macos-signed") {
        macosSigned = (rest[i + 1] ?? "false") === "true";
        i += 1;
      } else if (arg === "--out") {
        outPath = rest[i + 1] ?? "";
        i += 1;
      } else {
        throw new Error(`Unknown option for notes: ${arg}`);
      }
    }
    if (!tag) {
      throw new Error("Missing required --tag vX.Y.Z for notes.");
    }
    const rendered = renderReleaseNotes(DEFAULT_ROOT, { tag, repo, macosSigned });
    if (outPath) {
      writeFileSync(outPath, rendered, "utf8");
    } else {
      process.stdout.write(rendered);
    }
    return;
  }

  throw new Error(`Unknown subcommand '${command}'. Expected 'check', 'bump', or 'notes'.`);
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  try {
    runCli(process.argv.slice(2));
  } catch (err) {
    console.error(`release-version error: ${err instanceof Error ? err.message : String(err)}`);
    process.exit(1);
  }
}
