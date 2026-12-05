# Version Control & Release Engineering

> Single source of truth for Git conventions, branching, SemVer lockstep, pre-release gates, and local/public release packaging in `keli-wen/planar`.

---

## 1. Branching & Worktree Model

- **`master`**: Always green (`npm run verify` passes). Experimental development lands via small, review-tiered PRs (see [REVIEW.md](../../REVIEW.md)).
- **Feature / Fix branches**: `<prefix>/<short-kebab-topic>`, e.g.:
  - `feat/core-auto-link-pass`
  - `fix/ui-sync-stale-refresh`
  - `ctx/release-process`
  - `chore/ci-and-hooks`
- **Agent Worktree Isolation**: When running concurrent coding agents on Planar, isolate each implementation task in a separate git worktree (e.g. `git worktree add ../planar-<topic> -b feat/<topic>`) so parallel edits and `cargo test` runs never contend on one working directory. After PR merge, return to `master`, pull latest, and remove the finished worktree and branch.

---

## 2. Commit Message Convention

Planar adopts **Conventional Commits 1.0.0** with module-aware prefixes so commits map cleanly to architecture boundaries and changelogs:

```text
<type>[(<scope>)][!]: <concise imperative summary>

- <optional bullet explaining design rationale or trade-offs>

Refs: #<issue>
```

| Prefix (`type`) | Scope / Usage | Example |
| :--- | :--- | :--- |
| `ctx` | Durable docs under `contexts/` | `ctx: add version control and release guide` |
| `core` | `crates/planar-core/` (ingestors, SQLite, slicer, MCP, HTTP) | `core(db): lower stale digest step delta to +2` |
| `cli` | `crates/planar-cli/` subcommands and flags | `cli: add planar sync, regroup, and open commands` |
| `app` | `src-tauri/` desktop shell & tray menu | `app(tray): add one-click Sync Pending Sessions item` |
| `ui` | `ui/` zero-fork frontend and `assets/` screenshots | `ui: always stream sync to refresh grown sessions` |
| `skill` | `plugins/planar/skills/` or `.agents/skills/` | `skill(planar): align L1 batch flags with CLI` |
| `feat` / `fix` / `refactor` / `test` | Cross-cutting feature, bugfix, refactor, or test changes | `fix(core,ui): preserve clipboard resume on Linux` |
| `chore` / `ci` / `docs` / `release` | Tooling, hooks, GitHub Actions, root docs, version bumps | `release: v0.1.0` |

**Commit Splitting Discipline**:
- Keep pure `contexts/` updates in separate `ctx:` commits from code changes unless a single PR updates a tightly coupled contract (e.g., adding a new API route + updating `contexts/project/architecture.md`).
- Never mix unrelated refactors with behavioral fixes.
- Enforced locally by [`.githooks/commit-msg`](../../.githooks/commit-msg).

---

## 3. SemVer & Version Lockstep

Planar is currently in **experimental pre-1.0 (`0.x.y`)**:
- `0.1.0-alpha.N` — experimental pre-release snapshots during dogfooding.
- `0.1.0` — first public open-source release on `github.com/keli-wen/planar`.
- `0.x.y` — minor (`x`) may include schema/UI evolution (always with backward-compatible SQLite migrations); patch (`y`) is bugfix/hygiene only.

### Lockstep Files (Must Always Match)

All six version manifests (plus `package-lock.json` root version and the plugin entry in `.claude-plugin/marketplace.json`) MUST stay identical at every commit and release tag (`npm run check:hygiene` and `npm run release:check` enforce this automatically):

1. [`Cargo.toml`](../../Cargo.toml) → `[workspace.package].version` (inherited by `planar-core`, `planar-cli`, and `src-tauri`)
2. [`package.json`](../../package.json) → `"version"` (synced with `package-lock.json`)
3. [`src-tauri/tauri.conf.json`](../../src-tauri/tauri.conf.json) → `"version"`
4. [`plugins/planar/.antigravity-plugin/plugin.json`](../../plugins/planar/.antigravity-plugin/plugin.json) → `"version"`
5. [`plugins/planar/.claude-plugin/plugin.json`](../../plugins/planar/.claude-plugin/plugin.json) → `"version"` (and [`.claude-plugin/marketplace.json`](../../.claude-plugin/marketplace.json) → `plugins[].version`)
6. [`plugins/planar/.codex-plugin/plugin.json`](../../plugins/planar/.codex-plugin/plugin.json) → `"version"`

Use the built-in helper to bump all lockstep manifests atomically (never hand-edit one file at a time):

```bash
npm run release:bump -- 0.1.0        # Updates Cargo.toml, package.json, package-lock.json, tauri.conf.json & plugin manifests
cargo check --workspace              # Refreshes Cargo.lock
npm run release:check -- --tag v0.1.0
```

Also update `ui/index.html` asset cache-bust query strings if frontend assets changed.

---

## 4. Clean-Room Pre-Release Gate

Before tagging any release (or pushing the first public commit):

1. **Full automated verification**:
   ```bash
   npm run verify
   ```
   This runs `npm run lint` (Biome + `node --check` + `cargo fmt --check` + `cargo clippy -D warnings`), `npm run check:hygiene` (privacy patterns, relative doc links, `CONTEXT_MAP.md` registration, version lockstep), `cargo test --workspace`, and `npm run test:hooks`.
2. **Git history hygiene check (especially before first public push)**:
   - Audit `git log -p` for personal paths, private project identifiers, old handles/emails, or secrets.
   - Verify `git config user.name` (`Keli Wen`) and `git config user.email` (GitHub noreply or public email) before creating public release commits.
   - If pre-release private scratch commits contain redacted identifiers, squash onto a clean-room orphan commit prior to the initial public push to `keli-wen/planar`.
3. **Visual & CLI smoke check**:
   - Inspect `npm run preview` (`?mock=1` and `?mock=1&sidebar=350`) in Light & Dark modes.
   - Verify isolated CLI smoke test against a temporary DB (`PLANAR_DB_PATH=$(mktemp -d)/planar.db cargo run -p planar-cli -- status --no-scan`).

---

## 5. Release & Packaging Channels

### 5.1 Local Daily-Driver Update & Smoke Build (macOS)

```bash
cargo install --path crates/planar-cli     # Updates ~/.cargo/bin/planar
planar --version
PLANAR_DB_PATH=$(mktemp -d)/planar.db planar status --no-scan
npm run app:install && npm run app:open    # Builds, ad-hoc signs & installs /Applications/Planar.app
```

Verify:
- `planar --version` prints the target version and runs cleanly against an isolated temp DB.
- `/Applications/Planar.app` launches, Menu-Bar tray shows `Sync Pending Sessions`, and `Week / Day / Month / Settings` render cleanly.

### 5.2 Automated GitHub Release (`vX.Y.Z`)

> **Human Authorization Gate ([`WORKFLOW.md` §5](../../WORKFLOW.md#5-authorization-gates-human-approval-required))**: Obtain explicit maintainer approval before creating the `release: vX.Y.Z` commit, creating the local annotated tag (`vX.Y.Z`), running `git push`, or publishing a GitHub Release. See also [`WORKFLOW.md` §6](../../WORKFLOW.md#6-release--version-bump-flow).

GitHub Releases are built and published automatically by [`.github/workflows/release.yml`](../../.github/workflows/release.yml) whenever an annotated SemVer tag `v*` is pushed (with release note categories configured in [`.github/release.yml`](../../.github/release.yml)).

#### Step-by-Step Release Checklist

1. Ensure `master` is clean (`git status --short`), up to date with `origin/master`, and CI is green.
2. Bump lockstep versions and refresh `Cargo.lock`:
   ```bash
   npm run release:bump -- X.Y.Z
   cargo check --workspace
   ```
3. **Header illustration & release notes (Notion Editorial style via `cospan-codex`)**:
   - Follow [`docs/releases/README.md`](../../docs/releases/README.md): delegate to **`cospan-codex`** (`--effort low`, writable, `$imagegen`) to generate `releases/assets/planar-X.Y.Z-overview.png` (`3:2` Notion Editorial Illustration using Planar's 3-plane palette and `src-tauri/icons/128x128@2x.png` + prior release images as references).
   - Visually inspect the generated PNG before committing, and record the prompt metadata in [`releases/assets/prompt.json`](../../releases/assets/prompt.json).
   - Create `docs/releases/vX.Y.Z.md` (header image + `cospan-codex` attribution, `## Highlights`, `### What's New`, `## Validation`) and prepend the release to [`docs/releases/README.md`](../../docs/releases/README.md). Never edit historical `docs/releases/v*.md` or `releases/assets/planar-*.png` retroactively.
4. Run full offline verification:
   ```bash
   npm run release:check -- --tag vX.Y.Z
   npm run verify
   ```
5. *(Optional dry-run before tagging)*: Trigger **Actions → Release → Run workflow** (`workflow_dispatch` with `dry_run: true`) on `master` to verify the full multi-platform build matrix and artifact packaging without creating a GitHub Release.
6. **Commit, tag & push *(only after explicit maintainer approval)***:
   ```bash
   git add Cargo.toml Cargo.lock package.json package-lock.json src-tauri/tauri.conf.json \
     plugins/planar/.antigravity-plugin/plugin.json plugins/planar/.claude-plugin/plugin.json \
     .claude-plugin/marketplace.json plugins/planar/.codex-plugin/plugin.json \
     docs/releases releases/assets
   git commit -m "release: vX.Y.Z"
   git tag -a vX.Y.Z -m "Planar vX.Y.Z"
   git push origin master vX.Y.Z
   ```
7. Monitor `gh run watch` until the `Release` workflow completes, then verify the Notion header illustration, GitHub Release assets, and `SHA256SUMS.txt`. Versions containing `-` (e.g. `v0.1.0-alpha.1`) are automatically marked **Pre-release**; stable tags (e.g. `v0.1.0`) publish as the latest release. Note that `.github/workflows/release.yml` invokes `scripts/release-version.mjs notes` to automatically embed `docs/releases/vX.Y.Z.md` and rewrite its relative `../../releases/assets/...` image link to the pinned `raw.githubusercontent.com` tag URL.

#### Automated Artifact Matrix

| Artifact | Target / Runner | Notes |
| :--- | :--- | :--- |
| `Planar-vX.Y.Z-universal-macos.dmg` | `universal-apple-darwin` (`macos-latest`) | Apple Silicon + Intel Tauri desktop & menu-bar app (`MACOSX_DEPLOYMENT_TARGET=13.0`) |
| `planar-vX.Y.Z-aarch64-apple-darwin.tar.gz` | macOS Apple Silicon (`macos-latest`) | Native `planar` CLI + bundled Web UI + `skills/planar/SKILL.md` |
| `planar-vX.Y.Z-x86_64-apple-darwin.tar.gz` | macOS Intel (cross-built on `macos-latest`) | Native `planar` CLI + bundled Web UI + `skills/planar/SKILL.md` |
| `planar-vX.Y.Z-x86_64-unknown-linux-gnu.tar.gz` | Linux x86_64 (`ubuntu-24.04`) | Native `planar` CLI + bundled Web UI + `skills/planar/SKILL.md` |
| `planar-vX.Y.Z-aarch64-unknown-linux-gnu.tar.gz` | Linux ARM64 (`ubuntu-24.04-arm`) | Native `planar` CLI + bundled Web UI + `skills/planar/SKILL.md` |
| `planar-vX.Y.Z-x86_64-pc-windows-msvc.zip` | Windows x86_64 (`windows-latest`) | Native `planar.exe` CLI + bundled Web UI + `skills/planar/SKILL.md` |
| `SHA256SUMS.txt` | Generated in `publish` job | Deterministic SHA-256 checksums for every release artifact |

#### macOS Signing & Notarization (Zero-Edit Upgrade Path)

- **Default (zero cost, no Apple Developer account)**: When Apple signing secrets are absent, `.github/workflows/release.yml` ad-hoc signs `Planar.app` (`codesign --force --deep -s -`), packages `Planar-vX.Y.Z-universal-macos.dmg` via `hdiutil`, and automatically includes the one-line Gatekeeper quarantine command (`xattr -cr /Applications/Planar.app`) in the generated release notes.
- **Upgrade to Developer ID Signed & Notarized**: Add these GitHub Repository Secrets under **Settings → Secrets and variables → Actions** — no workflow edits required:
  - Signing (required): `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`
  - Notarization (App Store Connect API key, recommended): `APPLE_API_KEY`, `APPLE_API_ISSUER`, `APPLE_API_KEY_BASE64` (base64 `.p8`)
  - Notarization (alternative Apple ID): `APPLE_ID`, `APPLE_PASSWORD` (app-specific password), `APPLE_TEAM_ID`
- **Planned (post-v0.1)**: Automated Homebrew Tap (`brew install keli-wen/tap/planar`) formula/cask bump triggered after release publication.
