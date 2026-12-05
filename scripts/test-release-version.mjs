import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import {
  bumpReleaseVersion,
  checkReleaseVersion,
  isPrerelease,
  normalizeVersion,
  renderReleaseNotes,
} from "./release-version.mjs";

function createFixtureRepo(version = "0.1.0-alpha.0") {
  const dir = mkdtempSync(join(tmpdir(), "planar-release-test-"));
  mkdirSync(join(dir, "src-tauri"), { recursive: true });

  writeFileSync(
    join(dir, "Cargo.toml"),
    `[workspace]
members = ["crates/planar-core", "crates/planar-cli", "src-tauri"]

[workspace.package]
version = "${version}"
edition = "2024"

[workspace.dependencies]
anyhow = "1"
`,
    "utf8",
  );

  writeFileSync(
    join(dir, "package.json"),
    `${JSON.stringify({ name: "@keli-wen/planar", version }, null, 2)}\n`,
    "utf8",
  );

  writeFileSync(
    join(dir, "package-lock.json"),
    `${JSON.stringify(
      {
        name: "@keli-wen/planar",
        version,
        lockfileVersion: 3,
        packages: {
          "": { name: "@keli-wen/planar", version },
        },
      },
      null,
      2,
    )}\n`,
    "utf8",
  );

  writeFileSync(
    join(dir, "src-tauri", "tauri.conf.json"),
    `${JSON.stringify({ productName: "Planar", version }, null, 2)}\n`,
    "utf8",
  );

  for (const sub of [
    ["plugins", "planar", ".antigravity-plugin"],
    ["plugins", "planar", ".claude-plugin"],
    ["plugins", "planar", ".codex-plugin"],
  ]) {
    mkdirSync(join(dir, ...sub), { recursive: true });
    writeFileSync(
      join(dir, ...sub, "plugin.json"),
      `${JSON.stringify({ name: "planar", version }, null, 2)}\n`,
      "utf8",
    );
  }
  mkdirSync(join(dir, ".claude-plugin"), { recursive: true });
  writeFileSync(
    join(dir, ".claude-plugin", "marketplace.json"),
    `${JSON.stringify({ name: "planar", plugins: [{ name: "planar", version }] }, null, 2)}\n`,
    "utf8",
  );

  return dir;
}

test("normalizeVersion validates SemVer and optional leading v", () => {
  assert.equal(normalizeVersion("0.1.0"), "0.1.0");
  assert.equal(normalizeVersion("v0.1.0-alpha.1"), "0.1.0-alpha.1");
  assert.equal(normalizeVersion("v1.2.3", { requireVPrefix: true }), "1.2.3");
  assert.throws(() => normalizeVersion("0.1.0", { requireVPrefix: true }), /must start with 'v'/);
  assert.throws(() => normalizeVersion("v0.1"), /Invalid SemVer/);
  assert.throws(() => normalizeVersion("not-a-version"), /Invalid SemVer/);
});

test("isPrerelease distinguishes stable vs pre-release versions", () => {
  assert.equal(isPrerelease("0.1.0"), false);
  assert.equal(isPrerelease("0.1.0-alpha.0"), true);
  assert.equal(isPrerelease("1.0.0-rc.1"), true);
});

test("bumpReleaseVersion updates all lockstep files without touching dependency versions", () => {
  const dir = createFixtureRepo("0.1.0-alpha.0");
  try {
    const dryResult = bumpReleaseVersion(dir, "v0.1.0", { dryRun: true });
    assert.equal(dryResult.nextVersion, "0.1.0");
    assert.equal(checkReleaseVersion(dir).version, "0.1.0-alpha.0");

    const result = bumpReleaseVersion(dir, "0.1.0");
    assert.equal(result.previousVersion, "0.1.0-alpha.0");
    assert.equal(result.nextVersion, "0.1.0");
    assert.equal(result.tag, "v0.1.0");
    assert.equal(result.prerelease, false);

    const checked = checkReleaseVersion(dir, { expectedTag: "v0.1.0" });
    assert.deepEqual(checked, { version: "0.1.0", tag: "v0.1.0", prerelease: false });

    const cargoToml = readFileSync(join(dir, "Cargo.toml"), "utf8");
    assert.match(cargoToml, /version = "0\.1\.0"/);
    assert.match(cargoToml, /anyhow = "1"/);
    for (const rel of [
      "plugins/planar/.antigravity-plugin/plugin.json",
      "plugins/planar/.claude-plugin/plugin.json",
      "plugins/planar/.codex-plugin/plugin.json",
    ]) {
      const manifest = JSON.parse(readFileSync(join(dir, rel), "utf8"));
      assert.equal(manifest.version, "0.1.0");
    }
    const market = JSON.parse(readFileSync(join(dir, ".claude-plugin", "marketplace.json"), "utf8"));
    assert.equal(market.plugins[0].version, "0.1.0");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("checkReleaseVersion fails on tag mismatch or manifest drift", () => {
  const dir = createFixtureRepo("0.1.0");
  try {
    assert.throws(
      () => checkReleaseVersion(dir, { expectedTag: "v0.2.0" }),
      /does not match lockstep manifest version/,
    );

    const codexManifest = join(dir, "plugins", "planar", ".codex-plugin", "plugin.json");
    writeFileSync(
      codexManifest,
      `${JSON.stringify({ name: "planar", version: "0.1.9" }, null, 2)}\n`,
      "utf8",
    );
    assert.throws(() => checkReleaseVersion(dir), /Lockstep version mismatch/);

    writeFileSync(
      codexManifest,
      `${JSON.stringify({ name: "planar", version: "0.1.0" }, null, 2)}\n`,
      "utf8",
    );

    // Missing required plugin manifest must fail both checkReleaseVersion and bumpReleaseVersion
    rmSync(codexManifest);
    assert.throws(
      () => checkReleaseVersion(dir),
      /Missing required lockstep manifest: plugins\/planar\/\.codex-plugin\/plugin\.json/,
    );
    assert.throws(() => bumpReleaseVersion(dir, "0.1.1", { dryRun: true }), /Missing required lockstep manifest/);
    writeFileSync(
      codexManifest,
      `${JSON.stringify({ name: "planar", version: "0.1.0" }, null, 2)}\n`,
      "utf8",
    );

    // Missing plugins[].version in .claude-plugin/marketplace.json must fail check and bump
    writeFileSync(
      join(dir, ".claude-plugin", "marketplace.json"),
      `${JSON.stringify({ name: "planar", plugins: [{ name: "planar" }] }, null, 2)}\n`,
      "utf8",
    );
    assert.throws(() => checkReleaseVersion(dir), /missing required version field/);
    assert.throws(() => bumpReleaseVersion(dir, "0.1.1", { dryRun: true }), /missing required version field/);
    writeFileSync(
      join(dir, ".claude-plugin", "marketplace.json"),
      `${JSON.stringify({ name: "planar", plugins: [{ name: "planar", version: "0.1.0" }] }, null, 2)}\n`,
      "utf8",
    );

    writeFileSync(
      join(dir, "package.json"),
      `${JSON.stringify({ name: "@keli-wen/planar", version: "0.1.1" }, null, 2)}\n`,
      "utf8",
    );
    assert.throws(() => checkReleaseVersion(dir), /Lockstep version mismatch/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("renderReleaseNotes embeds authored docs/releases/vX.Y.Z.md and rewrites relative asset links", () => {
  const dir = createFixtureRepo("0.1.0");
  try {
    mkdirSync(join(dir, "docs", "releases"), { recursive: true });
    writeFileSync(
      join(dir, "docs", "releases", "v0.1.0.md"),
      `# Planar v0.1.0 — First Public Map

![Planar 0.1.0 overview](../../releases/assets/planar-0.1.0-overview.png)

## Highlights
Initial release.
`,
      "utf8",
    );

    const unsignedNotes = renderReleaseNotes(dir, {
      tag: "v0.1.0",
      repo: "keli-wen/planar",
      macosSigned: false,
    });
    assert.match(
      unsignedNotes,
      /https:\/\/raw\.githubusercontent\.com\/keli-wen\/planar\/v0\.1\.0\/releases\/assets\/planar-0\.1\.0-overview\.png/,
    );
    assert.match(unsignedNotes, /xattr -cr \/Applications\/Planar\.app/);
    assert.match(unsignedNotes, /Planar-v0\.1\.0-universal-macos\.dmg/);

    const signedNotes = renderReleaseNotes(dir, {
      tag: "v0.1.0",
      repo: "keli-wen/planar",
      macosSigned: true,
    });
    assert.match(signedNotes, /Developer ID signed and notarized/);
    assert.doesNotMatch(signedNotes, /xattr -cr/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("renderReleaseNotes falls back to releases/assets/planar-X.Y.Z-overview.png when release doc is absent", () => {
  const dir = createFixtureRepo("0.1.1");
  try {
    mkdirSync(join(dir, "releases", "assets"), { recursive: true });
    writeFileSync(join(dir, "releases", "assets", "planar-0.1.1-overview.png"), "png-stub");

    const notes = renderReleaseNotes(dir, {
      tag: "v0.1.1",
      repo: "keli-wen/planar",
      macosSigned: false,
    });
    assert.match(
      notes,
      /!\[Planar 0\.1\.1 overview\]\(https:\/\/raw\.githubusercontent\.com\/keli-wen\/planar\/v0\.1\.1\/releases\/assets\/planar-0\.1\.1-overview\.png\)/,
    );
    assert.match(notes, /cospan-codex/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
