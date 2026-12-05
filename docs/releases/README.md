# Planar Release Notes

Versioned release notes and visual release overviews live here.

## Releases

- **[v0.1.0](v0.1.0.md)** — First public open-source release: read-only local-first `Lines × Time` core across Claude Code, Codex, Antigravity, and `dsh`, Head–Middle–Tail slicing with parallel `Sync` & `Regroup`, honest active-time bursts & offline `Tokens`/`Cost` lenses, universal macOS desktop & menu-bar `.dmg`, 5-platform `planar` CLI with bundled zero-fork Web UI, end-user Agent Skill, and read-only MCP server.

## Release Header Image Convention (Notion Editorial × Planar)

Every Planar release includes a `3:2` landscape header illustration saved at `releases/assets/planar-<X.Y.Z>-overview.png`, generated via **`cospan-codex`** (OpenAI Codex built-in `$imagegen` / `image_gen` with `--effort low`), with prompts and style references recorded in [`../../releases/assets/prompt.json`](../../releases/assets/prompt.json).

### Visual Language

Planar release headers pair **Notion Editorial Illustration** warmth with Planar's brand geometry from [`../../DESIGN.md`](../../DESIGN.md):

- **Canvas & Ink**: Warm paper backdrop (`#FFFEFC` / `#FBF9F5`) with crisp Notion-style hand-drawn black ink linework (`#191919`, clean slightly organic strokes, generous whitespace). Zero gradients, zero 3D renders, zero neon glow, zero glassmorphism, zero watermarks.
- **Restrained Planar Palette**: Keep surfaces monochrome/paper (`#FFFFFF`, `#F3F1EC`, `#E6E3DC`) and reserve flat color accents strictly for Planar's 3-plane brand hues — warm amber (`#F27D16`), royal ultramarine (`#2945F5`), and rose-magenta (`#E63B7A`) — matching [`../../DESIGN.md`](../../DESIGN.md).
- **Brand Mark**: Pass `src-tauri/icons/128x128@2x.png` (the exact 3-plane mark from `assets/icon.svg`) via `view_image` as the brand-mark reference next to the bold clean title (`Planar vX.Y.Z`) and concise subtitle.
- **Style Continuity**: Starting with the second release, also pass the 1–2 most recent `releases/assets/planar-*.png` files via `view_image` as visual style references ONLY so line weight, paper warmth, and typography stay coherent across versions.
- **Layout Follows Release Scope** *(never force a fixed 2×2 grid)*:
  - `1×1` editorial hero scene — single flagship launch or one core capability
  - `1×2` split panels — two equal pillars or before/after comparison
  - `1+2` / `1×3` editorial bento — one headline capability + two supporting pillars (or three peer pillars)
  - `2×2` grid — only when a release genuinely ships four equal pillars
- **Typography & Accuracy**: English text only in raster images; quote every version number, command, and metric verbatim; keep labels short and legible with zero tiny footnotes or hallucinated glyphs.

### Generation & Inspection Recipe (`cospan-codex`)

1. Invoke the **`cospan-codex`** skill (`--effort low`, **writable** — omit `--readonly`, following `cospan-codex` `references/draw.md`):
   - Prefix the prompt with `$imagegen`.
   - Instruct Codex to inspect `src-tauri/icons/128x128@2x.png` (and prior `releases/assets/planar-*.png` when present) via `view_image` first.
   - Instruct Codex to call built-in `image_gen` without asking for confirmation, copy the final PNG to `<repo-root>/releases/assets/planar-<X.Y.Z>-overview.png`, and report the saved path.
2. **Mandatory visual inspection**: Open and inspect the saved PNG directly before committing. Verify spelling, layout balance, Planar brand-mark fidelity, and Notion ink cleanliness. If adjustments are needed, refine in the same visual thread using `cospan continue --id <job-id> --effort low` (delta prompt only).
3. **Record prompt metadata**: Append the release entry (`version`, `asset`, `layout`, `style`, `references`, `prompt`) to [`../../releases/assets/prompt.json`](../../releases/assets/prompt.json).
4. **Never edit historical snapshots**: Once tagged and released, never modify prior `docs/releases/v*.md` or `releases/assets/planar-*.png` retroactively.

### Release Note File Template (`docs/releases/vX.Y.Z.md`)

When [`../../.github/workflows/release.yml`](../../.github/workflows/release.yml) runs on a `vX.Y.Z` tag, it automatically reads `docs/releases/vX.Y.Z.md`, rewrites its relative `../../releases/assets/...` image link to the pinned `raw.githubusercontent.com` tag URL, and appends the multi-platform download instructions, `SHA256SUMS.txt` verification snippet, and auto-generated PR changelog.

```markdown
# Planar vX.Y.Z — <Concise Release Headline>

![Planar X.Y.Z overview](../../releases/assets/planar-X.Y.Z-overview.png)

_Header illustration generated via `cospan-codex` (`$imagegen`, Notion Editorial style)._

## Highlights

One short paragraph summarizing the core user value in Planar `vX.Y.Z`.

### What's New

- **<Pillar 1>**: Concise, factual description.
- **<Pillar 2>**: Concise, factual description.

## Validation

- `npm run verify`
- Isolated CLI smoke test (`planar status --no-scan`)
```
