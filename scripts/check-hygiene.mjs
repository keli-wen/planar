import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { basename, dirname, extname, isAbsolute, join, relative, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(fileURLToPath(new URL("..", import.meta.url)));

const SKIP_DIRS = new Set([
  ".git",
  ".planar",
  ".planar-agent",
  "target",
  "node_modules",
  "dist",
  "coverage",
  "__pycache__",
  "gen",
]);

const SKIP_PREFIXES = [".agents/skills/rust-", ".claude/skills/rust-"];
const SKIP_FILES = new Set(["Cargo.lock", "package-lock.json", "scripts/check-hygiene.mjs"]);
const TEXT_EXTENSIONS = new Set([
  ".rs",
  ".toml",
  ".js",
  ".mjs",
  ".cjs",
  ".ts",
  ".css",
  ".html",
  ".json",
  ".yml",
  ".yaml",
  ".md",
  ".py",
  ".sh",
  ".txt",
  ".gitignore",
]);

const PRIVACY_RULES = [
  {
    name: "personal macOS home path",
    pattern: /\/Users\/(?!demo\b|you\b|your-user\b|username\b|<)[A-Za-z0-9._-]+(?:\/|$)/,
  },
  {
    name: "personal Linux home path",
    pattern: /\/home\/(?!demo\b|runner\b|ubuntu\b|you\b|your-user\b|username\b|<)[A-Za-z0-9._-]+(?:\/|$)/,
  },
  {
    name: "personal Windows home path",
    pattern: /C:\\Users\\(?!demo\b|runneradmin\b|you\b|<)[A-Za-z0-9._-]+\\/,
  },
  {
    name: "Obsidian iCloud vault path",
    pattern: /iCloud~md~obsidian/,
  },
  {
    name: "OpenAI or Anthropic API key",
    pattern: /\bsk-(?:ant-|proj-|live-|test-)?[A-Za-z0-9_-]{24,}\b/,
  },
  {
    name: "Google API key",
    pattern: /\bAIza[0-9A-Za-z_-]{35}\b/,
  },
  {
    name: "GitHub token",
    pattern: /\bgh[pousr]_[A-Za-z0-9]{30,}\b/,
  },
  {
    name: "private key block",
    pattern: /-----BEGIN (?:RSA |EC |DSA |OPENSSH )?PRIVATE KEY-----/,
  },
];

const failures = [];

function fail(category, message) {
  failures.push(`[${category}] ${message}`);
}

function walkFiles(dir, out = []) {
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const abs = join(dir, entry.name);
    const rel = relative(ROOT, abs).replaceAll("\\", "/");
    if (entry.isSymbolicLink()) {
      continue;
    }
    if (entry.isDirectory()) {
      if (SKIP_DIRS.has(entry.name)) {
        continue;
      }
      if (SKIP_PREFIXES.some((prefix) => rel.startsWith(prefix))) {
        continue;
      }
      walkFiles(abs, out);
    } else if (entry.isFile()) {
      if (SKIP_FILES.has(rel)) {
        continue;
      }
      if (SKIP_PREFIXES.some((prefix) => rel.startsWith(prefix))) {
        continue;
      }
      out.push({ abs, rel });
    }
  }
  return out;
}

function isScannableText(rel) {
  const ext = extname(rel);
  if (TEXT_EXTENSIONS.has(ext)) {
    return true;
  }
  if (rel.startsWith(".githooks/")) {
    return true;
  }
  const base = basename(rel);
  return base === "LICENSE" || base === ".gitignore";
}

function checkPrivacy(files) {
  for (const { abs, rel } of files) {
    if (!isScannableText(rel)) {
      continue;
    }
    const content = readFileSync(abs, "utf8");
    const lines = content.split("\n");
    for (let i = 0; i < lines.length; i += 1) {
      const line = lines[i];
      for (const rule of PRIVACY_RULES) {
        if (rule.pattern.test(line)) {
          fail("privacy", `${rel}:${i + 1} matches ${rule.name}`);
        }
      }
    }
  }
}

function stripCodeFromMarkdown(markdown) {
  // Remove fenced code blocks first, then inline backtick code spans.
  const withoutFences = markdown.replace(/```[\s\S]*?```/g, "");
  return withoutFences.replace(/`[^`\n]+`/g, "");
}

function checkMarkdownLinks() {
  const roots = [
    "README.md",
    "README.zh-CN.md",
    "AGENTS.md",
    "WORKFLOW.md",
    "DESIGN.md",
    "CONTRIBUTING.md",
    "REVIEW.md",
    "SIMPLIFY.md",
  ];
  const mdFiles = [];
  for (const file of roots) {
    const abs = join(ROOT, file);
    if (existsSync(abs)) {
      mdFiles.push({ abs, rel: file });
    }
  }
  for (const dir of ["contexts", "docs", "plugins", ".github"]) {
    const absDir = join(ROOT, dir);
    if (!existsSync(absDir)) {
      continue;
    }
    for (const file of walkFiles(absDir)) {
      if (file.rel.endsWith(".md")) {
        mdFiles.push(file);
      }
    }
  }

  const linkRegex = /!?\[[^\]]*\]\(([^)\s]+)(?:\s+"[^"]*")?\)/g;
  const frozenReleaseDocRe = /^docs\/releases\/v.+\.md$/;

  for (const { abs, rel } of mdFiles) {
    const raw = readFileSync(abs, "utf8");
    const stripped = stripCodeFromMarkdown(raw);
    const isFrozenReleaseDoc = frozenReleaseDocRe.test(rel);
    for (const match of stripped.matchAll(linkRegex)) {
      const rawTarget = match[1];
      if (
        rawTarget.startsWith("http://") ||
        rawTarget.startsWith("https://") ||
        rawTarget.startsWith("mailto:") ||
        rawTarget.startsWith("file://") ||
        rawTarget.startsWith("#")
      ) {
        continue;
      }
      const cleanTarget = rawTarget.split("#")[0].split("?")[0];
      if (!cleanTarget) {
        continue;
      }
      // Historical release notes under docs/releases/v*.md are immutable snapshots;
      // keep validating their image/release-asset links while allowing older source paths to evolve.
      if (
        isFrozenReleaseDoc &&
        !match[0].startsWith("!") &&
        !cleanTarget.includes("releases/assets/")
      ) {
        continue;
      }
      const resolved = resolve(dirname(abs), cleanTarget);
      if (!existsSync(resolved)) {
        fail("links", `${rel} has broken relative link -> ${rawTarget}`);
      }
    }
  }
}

function checkContextMapRegistration() {
  const mapPath = join(ROOT, "contexts", "CONTEXT_MAP.md");
  if (!existsSync(mapPath)) {
    fail("contexts", "Missing contexts/CONTEXT_MAP.md");
    return;
  }
  const mapContent = readFileSync(mapPath, "utf8");
  const contextFiles = walkFiles(join(ROOT, "contexts")).filter(
    ({ rel }) => rel.endsWith(".md") && rel !== "contexts/CONTEXT_MAP.md",
  );
  for (const { rel } of contextFiles) {
    const base = basename(rel);
    const parentSegment = `${rel.split("/")[1]}/`;
    if (!mapContent.includes(base) || !mapContent.includes(parentSegment)) {
      fail(
        "contexts",
        `${rel} is not registered in contexts/CONTEXT_MAP.md (add it to the directory tree)`,
      );
    }
  }
}

function readJsonManifest(relPath) {
  const abs = join(ROOT, relPath);
  if (!existsSync(abs)) {
    fail("plugin", `Missing required manifest ${relPath}`);
    return null;
  }
  try {
    return JSON.parse(readFileSync(abs, "utf8"));
  } catch (err) {
    fail("plugin", `Invalid JSON in ${relPath}: ${err.message}`);
    return null;
  }
}

const PLUGIN_DIR_REL = "plugins/planar";
const PLUGIN_DIR_ABS = join(ROOT, PLUGIN_DIR_REL);
const PLUGIN_SYNCED_ICONS = ["icon.svg", "icon-128.png", "icon-512.png"];

function assertPathExistsWithin(
  baseAbs,
  baseLabel,
  manifestRel,
  fieldName,
  rawPath,
  { forbidBaseRoot = false } = {},
) {
  if (typeof rawPath !== "string" || !rawPath.trim()) {
    fail("plugin", `${manifestRel} field '${fieldName}' must be a non-empty relative path`);
    return;
  }
  if (isAbsolute(rawPath)) {
    fail("plugin", `${manifestRel} field '${fieldName}' must be relative -> ${rawPath}`);
    return;
  }
  const resolved = resolve(baseAbs, rawPath);
  const relFromBase = relative(baseAbs, resolved);
  if (relFromBase.startsWith("..") || isAbsolute(relFromBase)) {
    fail("plugin", `${manifestRel} field '${fieldName}' escapes ${baseLabel} -> ${rawPath}`);
    return;
  }
  if (forbidBaseRoot && relFromBase === "") {
    fail(
      "plugin",
      `${manifestRel} field '${fieldName}' must point to a dedicated plugin subfolder, not repository root -> ${rawPath}`,
    );
    return;
  }
  if (!existsSync(resolved)) {
    fail("plugin", `${manifestRel} field '${fieldName}' references missing path -> ${rawPath}`);
  }
}

function checkVersionLockstepAndPlugins() {
  const cargoToml = readFileSync(join(ROOT, "Cargo.toml"), "utf8");
  const workspaceSection = cargoToml.split("[workspace.package]")[1]?.split("\n[")[0] ?? "";
  const cargoMatch = workspaceSection.match(/^\s*version\s*=\s*"([^"]+)"/m);
  const cargoVersion = cargoMatch?.[1];

  const agyRel = `${PLUGIN_DIR_REL}/.antigravity-plugin/plugin.json`;
  const claudeRel = `${PLUGIN_DIR_REL}/.claude-plugin/plugin.json`;
  const codexRel = `${PLUGIN_DIR_REL}/.codex-plugin/plugin.json`;
  const mcpRel = `${PLUGIN_DIR_REL}/mcp_config.json`;

  const pkgJson = readJsonManifest("package.json");
  const tauriConf = readJsonManifest("src-tauri/tauri.conf.json");
  const agyPlugin = readJsonManifest(agyRel);
  const claudePlugin = readJsonManifest(claudeRel);
  const codexPlugin = readJsonManifest(codexRel);

  const versionEntries = [
    ["Cargo.toml", cargoVersion],
    ["package.json", pkgJson?.version],
    ["src-tauri/tauri.conf.json", tauriConf?.version],
    [agyRel, agyPlugin?.version],
    [claudeRel, claudePlugin?.version],
    [codexRel, codexPlugin?.version],
  ];

  const missingVersions = versionEntries.filter(([, ver]) => !ver).map(([name]) => name);
  if (missingVersions.length > 0) {
    fail("version", `Could not read version from: ${missingVersions.join(", ")}`);
  } else {
    const uniqueVersions = new Set(versionEntries.map(([, ver]) => ver));
    if (uniqueVersions.size > 1) {
      const summary = versionEntries.map(([name, ver]) => `${name}=${ver}`).join(", ");
      fail("version", `Version mismatch across lockstep manifests: ${summary}`);
    }
  }

  for (const win of tauriConf?.app?.windows ?? []) {
    if (win.dragDropEnabled !== false) {
      fail(
        "tauri",
        `src-tauri/tauri.conf.json window '${win.label ?? "main"}' must set dragDropEnabled: false`,
      );
    }
  }

  // Validate plugin manifest referenced paths inside plugins/planar/ and root marketplace configs.
  if (agyPlugin) {
    assertPathExistsWithin(PLUGIN_DIR_ABS, PLUGIN_DIR_REL, agyRel, "logo", agyPlugin.logo);
  }
  if (claudePlugin) {
    assertPathExistsWithin(PLUGIN_DIR_ABS, PLUGIN_DIR_REL, claudeRel, "icon", claudePlugin.icon);
    if (!claudePlugin.mcpServers?.planar) {
      fail("plugin", `${claudeRel} must define mcpServers.planar`);
    }
  }
  if (codexPlugin) {
    assertPathExistsWithin(PLUGIN_DIR_ABS, PLUGIN_DIR_REL, codexRel, "skills", codexPlugin.skills);
    assertPathExistsWithin(
      PLUGIN_DIR_ABS,
      PLUGIN_DIR_REL,
      codexRel,
      "mcpServers",
      codexPlugin.mcpServers,
    );
    assertPathExistsWithin(
      PLUGIN_DIR_ABS,
      PLUGIN_DIR_REL,
      codexRel,
      "interface.logo",
      codexPlugin.interface?.logo,
    );
    assertPathExistsWithin(
      PLUGIN_DIR_ABS,
      PLUGIN_DIR_REL,
      codexRel,
      "interface.composerIcon",
      codexPlugin.interface?.composerIcon,
    );
  }

  const claudeMarket = readJsonManifest(".claude-plugin/marketplace.json");
  if (claudeMarket) {
    if (!Array.isArray(claudeMarket.plugins) || claudeMarket.plugins.length === 0) {
      fail("plugin", ".claude-plugin/marketplace.json must declare at least one plugin");
    } else {
      for (const entry of claudeMarket.plugins) {
        if (typeof entry.source === "string") {
          assertPathExistsWithin(
            ROOT,
            "repository root",
            ".claude-plugin/marketplace.json",
            "plugins[].source",
            entry.source,
            { forbidBaseRoot: true },
          );
        }
        if (typeof entry.version !== "string" || entry.version.trim().length === 0) {
          fail(
            "version",
            `.claude-plugin/marketplace.json plugin '${entry.name ?? "unknown"}' is missing required version field`,
          );
        } else if (cargoVersion && entry.version !== cargoVersion) {
          fail(
            "version",
            `.claude-plugin/marketplace.json plugin '${entry.name ?? "unknown"}' version=${entry.version} != ${cargoVersion}`,
          );
        }
      }
    }
  }

  const codexMarket = readJsonManifest(".agents/plugins/marketplace.json");
  if (codexMarket) {
    if (!Array.isArray(codexMarket.plugins) || codexMarket.plugins.length === 0) {
      fail("plugin", ".agents/plugins/marketplace.json must declare at least one plugin");
    } else {
      for (const entry of codexMarket.plugins) {
        assertPathExistsWithin(
          ROOT,
          "repository root",
          ".agents/plugins/marketplace.json",
          "plugins[].source.path",
          entry.source?.path,
          { forbidBaseRoot: true },
        );
      }
    }
  }

  const pluginMcp = readJsonManifest(mcpRel);
  if (pluginMcp) {
    if (!pluginMcp.mcpServers?.planar) {
      fail("plugin", `${mcpRel} must define mcpServers.planar`);
    } else if ("type" in pluginMcp.mcpServers.planar) {
      fail(
        "plugin",
        `${mcpRel} mcpServers.planar must omit redundant 'type' field (inferred from 'command'; required for agy --strict)`,
      );
    }
  }

  // Keep bundled plugin icons byte-identical to canonical root assets/ icons.
  for (const icon of PLUGIN_SYNCED_ICONS) {
    const srcAbs = join(ROOT, "assets", icon);
    const dstAbs = join(PLUGIN_DIR_ABS, "assets", icon);
    if (!existsSync(dstAbs)) {
      fail("plugin", `Missing bundled plugin icon: ${PLUGIN_DIR_REL}/assets/${icon}`);
      continue;
    }
    if (!readFileSync(srcAbs).equals(readFileSync(dstAbs))) {
      fail(
        "plugin",
        `Bundled plugin icon drifted from assets/${icon}: sync ${PLUGIN_DIR_REL}/assets/${icon}`,
      );
    }
  }
}

function checkSymlink(linkRel, targetRel) {
  const linkAbs = join(ROOT, linkRel);
  const targetAbs = join(ROOT, targetRel);
  if (!existsSync(linkAbs)) {
    fail("symlink", `${linkRel} is missing (expected symlink to ${targetRel})`);
    return;
  }
  const stat = lstatSync(linkAbs);
  if (!stat.isSymbolicLink()) {
    fail("symlink", `${linkRel} must be a symlink to ${targetRel}, not a regular file/dir`);
    return;
  }
  if (realpathSync(linkAbs) !== realpathSync(targetAbs)) {
    fail("symlink", `${linkRel} does not resolve to ${targetRel}`);
  }
}

function checkSvgXml(files) {
  const svgFiles = files.filter(({ rel }) => rel.endsWith(".svg"));
  if (svgFiles.length === 0) {
    return;
  }
  const unescapedAmp = /&(?!(?:amp|lt|gt|quot|apos|#\d+|#x[0-9a-fA-F]+);)/;
  for (const { abs, rel } of svgFiles) {
    const raw = readFileSync(abs, "utf8");
    const stripped = raw.replace(/<!--[\s\S]*?-->/g, "").replace(/<!\[CDATA\[[\s\S]*?\]\]>/g, "");
    if (unescapedAmp.test(stripped)) {
      fail("svg", `${rel} contains an unescaped '&' (use '&amp;' for strict XML / GitHub SVG rendering)`);
    }
  }
  const res = spawnSync(
    "python3",
    [
      "-c",
      "import sys, xml.etree.ElementTree as ET\nfor p in sys.argv[1:]:\n  ET.parse(p)\n",
      ...svgFiles.map((f) => f.abs),
    ],
    { encoding: "utf8" },
  );
  if (res.error === undefined && res.status !== 0) {
    fail("svg", `Strict XML validation failed: ${(res.stderr || res.stdout).trim()}`);
  }
}

const allFiles = walkFiles(ROOT);
checkPrivacy(allFiles);
checkMarkdownLinks();
checkSvgXml(allFiles);
checkContextMapRegistration();
checkVersionLockstepAndPlugins();
checkSymlink("CLAUDE.md", "AGENTS.md");
checkSymlink(".claude/skills", ".agents/skills");

if (failures.length > 0) {
  console.error(`Planar hygiene check failed (${failures.length} issue(s)):`);
  for (const item of failures) {
    console.error(`  - ${item}`);
  }
  process.exit(1);
}

console.log(
  `Planar hygiene check passed (${allFiles.length} files scanned, links/contexts/versions/symlinks OK).`,
);
