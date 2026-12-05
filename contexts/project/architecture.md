# Planar — Technical Architecture & Module Contracts

> Implementation map for `crates/planar-core`, `crates/planar-cli`, `src-tauri`, and `./ui`. For product motivation, slicing principles, and visual math, see [design.md](design.md).

---

## 1. Crate & Module Map

```text
planar/
├── crates/planar-core/src/     # Shared Rust engine (unsafe_code = "forbid", unwrap_used = "deny")
│   ├── lib.rs                  # Public crate exports
│   ├── defaults.rs             # Embedded ui/defaults.json SSOT (LazyLock), API provider catalog, Rust tuning constants & bounds
│   ├── model.rs                # Wire DTOs, AppSettings (delegating defaults to defaults.rs), re-exported palettes & sentinels
│   ├── error.rs                # PlanarError (thiserror) & Result<T>
│   ├── env.rs                  # Harness log roots, login-shell PATH hydration, CLI binary & resume-cmd helpers
│   ├── burst.rs                # Clamped burst union (IDLE_GAP_CAP_MS = 12m, MIN_BURST_MS = 60s) & day projection
│   ├── pricing.rs              # `genai-prices` offline pricing engine, optional cache loader & compact token/cost formatting
│   ├── ingest/
│   │   ├── mod.rs              # Byte-cursor incremental JSONL streamer, ScanDecision, delegation-envelope stripper
│   │   ├── claude.rs           # ~/.claude/projects/**/*.jsonl (streaming usage dedup + subagents/)
│   │   ├── codex.rs            # ~/.codex/{sessions,archived_sessions}/**/*.jsonl (cumulative token_count + item spans)
│   │   ├── antigravity.rs      # ~/.gemini/antigravity/brain/*/.system_generated/logs/transcript.jsonl + subagent links
│   │   └── dsh.rs              # ~/.dsh/sessions/**/*.jsonl (DeepSeek Harness)
│   ├── db.rs                   # SQLite WAL + FTS5 Store, migrations, PlaneResponse, L0/L1/L2/Search queries, CRUD
│   ├── processor.rs            # Head-Middle-Tail slicer, slice_config_hash, Sync/Regroup prompts, CLI & API adapters
│   ├── render.rs               # Token-frugal Markdown formatters shared 1:1 by CLI and MCP
│   ├── mcp.rs                  # Read-only MCP 2025-03-26 JSON-RPC engine (Stdio + Streamable HTTP)
│   └── server.rs               # Axum router (/api/*, /mcp, disk/embedded ./ui) & session open dispatcher
├── crates/planar-cli/src/
│   ├── main.rs                 # Native `planar` CLI binary (clap + tokio)
│   └── plugin.rs               # Compile-time embedded Antigravity plugin bundle installer + Claude/Codex guidance
├── src-tauri/src/
│   ├── main.rs                 # Desktop entrypoint
│   └── lib.rs                  # Thin Tauri v2 window + macOS Menu-Bar tray hosting embedded Axum server
├── ui/                         # Zero-dependency vanilla HTML/CSS/ESM frontend (see contexts/engineering/ui-zero-fork.md)
│   ├── defaults.json           # Cross-surface declarative SSOT (API providers, defaultSettings, Light/Dark palettes, harness/CLI order)
│   ├── index.html              # Single-page shell
│   ├── styles.css              # Light/Dark tokens, @container narrow sidebar breakpoints, animations
│   ├── band.js                 # Pure zero-DOM leaf: continuous C1 SVG band geometry (`bandProfile`, `bandPath`)
│   ├── i18n.js                 # Pure zero-DOM leaf: `LANG_OPTIONS` and `createI18n(...)` bilingual `zh`/`en` dictionary
│   ├── mock.js                 # Pure zero-DOM leaf: clean-room `?mock=1` plane, contribution, and harness fixtures
│   └── app.js                  # Entry ES module: loads `./defaults.json`, state, SSE sync, DOM renderers, RECAP, DnD deps, Settings
├── plugins/planar/             # Self-contained multi-harness plugin bundle (~50 KB, zero package.json/target bloat)
│   ├── README.md               # Plugin directory README & install quickstart
│   ├── mcp_config.json         # Shared read-only stdio MCP definition (Antigravity & Codex)
│   ├── .antigravity-plugin/    # Antigravity plugin manifest (`plugin.json`)
│   ├── .claude-plugin/         # Claude Code plugin manifest (`plugin.json`, inline `mcpServers`)
│   ├── .codex-plugin/          # OpenAI Codex plugin manifest (`plugin.json`)
│   ├── assets/                 # Synced icons (`icon.svg`, `icon-128.png`, `icon-512.png`)
│   └── skills/
│       ├── planar/SKILL.md     # Shipped user-facing planning skill (`L0 -> L1-Lines / L1-Time -> L2`)
│       └── planar-wrapup/SKILL.md # End-of-day wrap-up & stop-loss next-morning handoff skill (`planar_timeline`)
├── .claude-plugin/marketplace.json   # Claude Code marketplace index -> `./plugins/planar`
├── .agents/plugins/marketplace.json  # Codex marketplace index -> `./plugins/planar`
└── scripts/                    # Zero-dependency preview, hygiene checker, and agent hook guards
```

---

## 2. Data Flows

### 2.1 Incremental Read-Only Scan (`scan_all_harnesses`)

```mermaid
flowchart LR
  Logs["Harness JSONL files<br/>(Claude / Codex / Antigravity / DSH)"] --> Meta["stat(size, mtime_ms)<br/>vs sessions cursor"]
  Meta -->|Unchanged| Skip["O(1) Skip"]
  Meta -->|"size > prev_size"| Inc["Seek prev_size<br/>stream_jsonl_lines()"]
  Meta -->|"New / shrunk / mid-line err"| Full["Read from byte 0"]
  Inc & Full --> Guard["Drop [PLANAR_INTERNAL_DIGEST]<br/>Strip tool payloads"]
  Guard --> Burst["merge_activity_spans<br/>(IDLE_GAP_CAP = 12m)"]
  Burst --> Tx["SQLite WAL IMMEDIATE tx<br/>sessions + activity_intervals + sessions_fts"]
```

- **Associativity invariant**: `activity_intervals` stores unpadded `[start_ms, end_ms]` spans; `MIN_BURST_MS` (`60s`) is applied only at projection/summation time, guaranteeing that incremental appends yield identical intervals to full rescans.
- **Subagent rollup**: Child transcripts (`is_subagent = 1`, `parent_session_id = ...`) are excluded from top-level session lists while their token/cost totals roll up into their parent session.

### 2.2 Head–Middle–Tail Slicing & `Sync` vs `Regroup` (`processor.rs`)

1. `load_sync_candidates_in_scope` selects non-subagent, non-hidden sessions meeting `user_input_count >= fewest_user_inputs` where any of the following holds:
   - `line_id IS NULL` (unassigned), OR
   - `session_digests` row is missing, OR
   - `slice_config_hash` changed (slicer settings updated), OR
   - `step_count >= last_step_index + 2` (session grew by at least one new user/agent exchange).
   - Sessions with an existing digest whose `source_path` no longer exists on disk are **permanently locked**.
2. `slice_trajectory_file` streams the source JSONL read-only, fast-skips non-dialogue tool/telemetry lines before `serde_json::Value` DOM parsing, strips tool payloads and `[PLANAR_INTERNAL_DIGEST]` echoes, and extracts `head`, `middle_users`, and `tail`. During `Sync` and `estimate_sync_cost`, candidate slicing fans out across a multi-core Tokio blocking pool bounded to `available_parallelism()` while preserving candidate order.
3. Prepared candidates are grouped by normalized `cwd` affinity, chunked by `sync_batch_limit` (default `4`, capped at `72,000` chars per prompt), and executed concurrently via `Semaphore` + `tokio::task::JoinSet` up to `sync_concurrency` (SSOT default `4`, bounded `1..=16` in API mode; capped at `2` in local CLI subprocess mode). When the Line catalog has zero non-system Lines, Batch 1 runs as a warm-up seed before fanning out remaining batches. Omitted-session fallbacks within a batch run concurrently under the shared LLM semaphore. Direct API requests share a single `reqwest::Client` on `AppState` (preserving `API_TIMEOUT_SECS` and HTTP/2 + TLS pooling) and apply bounded exponential backoff with jitter (up to 2 retries) on transient HTTP `429` / `503` responses. Backends are either:
   - **Local CLI mode** (`agy`, `codex`, `dsh`, or `claude` in stateless/read-only print mode with `cliEngineOrder = ["antigravity", "codex", "dsh", "claude"]` from `ui/defaults.json`; honestly tagged `isLocalCli: true` with no fabricated API cost), or
   - **Direct API mode** (`gemini`, `anthropic`, `openai`, `deepseek`, `openrouter`, `xai`, `groq`, `mistral`, `siliconflow`, `moonshot`, `ollama`, or `openai-compatible`), parsing actual token usage (`usageMetadata` / `usage`) and computing USD spend offline via `genai-prices` (`crates/planar-core/src/pricing.rs`, with optional cached refresh from `REMOTE_DATA_URL` to `~/.planar/pricing-cache.json` and automatic bundled fallback). For `gemini` (default `gemini-4-hydrogen`), `call_gemini_api` dispatches model-aware `generationConfig` while always preserving `responseMimeType: "application/json"`: `thinkingConfig.thinkingLevel = "low"` (omitting `temperature`) for `gemini-4-*` and `gemini-3.8-flash`, `"minimal"` for `gemini-3.5-flash-lite` / `gemini-3.1-flash-lite` / `gemini-3.6-flash` (omitting `temperature`) / `gemini-3-flash-*`, `"low"` for `gemini-3.1-pro-*` / `gemini-3-pro-*`, and legacy `temperature = 0.2` without `thinkingConfig` for `gemini-2.5-*` and earlier.
4. `estimate_sync_cost` (`GET /api/sync/estimate` and `planar sync --estimate`) slices pending candidates strictly read-only, estimates ASCII/CJK input tokens (`~4 chars/tok` ASCII, `~1.6 chars/tok` CJK) plus model-aware output/thinking budgets, and computes an offline USD cost range without calling any LLM or mutating SQLite.
5. As each concurrent batch completes, the coordinator commits its digests in one `IMMEDIATE` SQLite WAL transaction (`apply_session_digests_batch`, updating `session_digests` + `sessions_fts`, and assigning `line_id` **only when** `line_id IS NULL` or the current Line is unpinned `pinned = 0`), emits a lightweight `BatchDone` NDJSON event (`plane` omitted; `./ui` refreshes swimlanes via throttled `GET /api/plane?lite=1`), and immediately schedules the next queued batch. The full `PlaneResponse` (including 20-week contributions and CLI statuses) is built and streamed once on `Complete`. First Stop (`POST /api/sync/stop`) drains in-flight batches without scheduling new ones; second Stop drops the stream and calls `JoinSet::abort_all()`.
6. `regroup_discovered_lines` clusters only sessions inside unpinned non-system Lines (`pinned = 0 AND is_system_bucket = 0`), passing pinned Lines + `Scope:` descriptions as exemplars, and prunes newly empty unpinned Lines.

---

## 3. SQLite Storage Schema (`~/.planar/planar.db`)

Every `rusqlite` connection executes:

```sql
PRAGMA journal_mode = WAL;
PRAGMA busy_timeout = 5000;
PRAGMA synchronous = NORMAL;
PRAGMA foreign_keys = ON;
```

| Table | Purpose |
| :--- | :--- |
| `lines` | Semantic Work Lines (`id`, `name`, `description`, `color`, `pinned`, `is_system_bucket`, `priority`, `status`, `sort_order`). Seeds system bucket `one-off` (`One-off`). |
| `sessions` | Ingested sessions with file cursors (`source_path`, `source_size`, `source_mtime_ms`), `cwd`, step/prompt counts, `archived`, `hidden`, `is_subagent`, `parent_session_id`, `has_open_turn`, `line_id`, `model`, and `(input, cache_read, cache_write, output, total)_tokens`. |
| `activity_intervals` | Unpadded clamped burst spans `(session_id, start_ms, end_ms)` (`ON DELETE CASCADE`). |
| `session_digests` | Structured recaps `(session_id, last_step_index, slice_config_hash, title, stopped_at, left_open, hidden)`. |
| `session_dependencies` | Directed upstream links `(from_session_id, to_session_id, kind, source)` (single-parent enforced by `upsert_dependency`). |
| `known_subagents` | Persistent `child_session_id -> parent_session_id` links discovered asynchronously. |
| `app_settings` | Key-value JSON settings (`app_settings`) plus idempotent migration flags (`schema_*_v1`). |
| `sessions_fts` | `FTS5` virtual table (`unicode61`) indexing `(title, stopped_at, left_open, first_user_prompt)` for `bm25` search with automatic CJK/punctuation substring fallback. |

---

## 4. HTTP API & UI Surface (`crates/planar-core/src/server.rs`)

Default loopback address: `http://127.0.0.1:4310` (`Planar.app` falls back to an ephemeral port if `4310` is occupied).

| Method & Route | Description |
| :--- | :--- |
| `GET /` → `GET /ui/` | Zero-fork 4-module native ESM frontend (`app.js → { band.js, i18n.js, mock.js }` + `index.html`, `styles.css`, `defaults.json`). Disk `build_router` serves `./ui` via `ServeDir` with `Cache-Control: no-store, no-cache, must-revalidate, max-age=0`; `build_embedded_router` registers every shippable file from one static `EMBEDDED_UI_ASSETS` `include_str!` table (reusing `DEFAULTS_JSON`) with the same `no-store` header. A filesystem-to-router unit test in `server.rs` enumerates real `ui/` files on disk and asserts byte-for-byte, MIME, and `no-store` parity across both routers. |
| `GET /api/health` | Loopback readiness check (`{"ok": true}`) |
| `GET /api/plane?days=7&date=YYYY-MM-DD&rescan=0\|1&lite=0\|1` | Complete `PlaneResponse` (throttled `3s` auto-scan unless `rescan=1`), 20-week contributions, harness statuses; `lite=1` omits contributions/harnesses/`source_path` disk stats for fast mid-Sync refreshes |
| `POST /api/scan` | Force immediate incremental scan and return refreshed `PlaneResponse` |
| `POST /api/sync` | Synchronous scoped `Sync` batch (`days`, `date`, `harness`, `force`, `limit`) with actual API token/USD `usage` |
| `GET /api/sync/estimate` | Read-only pre-flight `Sync` cost & token estimate (`days`, `date`, `harness`, `force`, `limit`) without calling any LLM |
| `POST /api/sync/stream` | Streaming NDJSON `Sync` (`days`, `date`, `harness`, `force`, `limit`, optional `runId`; emits `start`, `batchStart`, `heartbeat`, lightweight `batchDone`, full `PlaneResponse` on `complete`) with concurrent batches and per-batch/cumulative `usage`, used by `./ui` and `planar sync` |
| `POST /api/sync/stop` | Signals a specific `runId` (or active streaming `Sync` runs when omitted) to drain in-flight batches without dispatching new ones, preserving pre-registration Stop intent during scan (first Stop click) |
| `POST /api/regroup` | Re-cluster sessions inside unpinned Lines |
| `POST /api/processor/test` | Verify CLI or API processor connectivity and measure latency |
| `PUT /api/settings` | Validate and persist `AppSettings` |
| `POST /api/lines` | Create pinned Line (`name`, optional `description`) |
| `PATCH /api/lines/{id}` | Update `name`, `description`, `color` (`#RRGGBB`), `priority` (`0..=4`), `status`, `pinned` |
| `POST /api/lines/{id}/merge` | Merge source Line into `targetLineId` (moves sessions, pins target, appends scope hint) |
| `PATCH /api/sessions/{id}` | Reassign `lineId` (set or clear) and/or toggle `hidden` |
| `POST /api/sessions/{id}/open` | Copy harness resume command or open workspace (`Antigravity.app` / Finder fallback) |
| `PUT /api/dependencies` | Upsert `fromSessionId -> toSessionId` dependency |
| `DELETE /api/dependencies/{from_id}` | Remove outgoing dependency for `from_id` |
| `POST /mcp` (also `/api/mcp`) | Streamable HTTP MCP `2025-03-26` JSON-RPC endpoint (`202 Accepted` on notifications) |

---

## 5. CLI & Read-Only MCP Parity

Both `planar` CLI (`crates/planar-cli/src/main.rs`) and MCP (`crates/planar-core/src/mcp.rs`) render identical token-compact Markdown via `crates/planar-core/src/render.rs`:

| Capability | CLI Command | MCP Tool / Resource / Prompt | Read-Only? |
| :--- | :--- | :--- | :--- |
| **L0 Plane Snapshot** | `planar status [--days 7] [--cwd <path>] [--json] [--no-scan]` | `planar_status` / `planar://status` | Yes |
| **L1-Lines Batch Drill-Down** | `planar line <line>... [--limit 8] [--json] [--no-scan]` | `planar_line` (`1..=8` lines) / `planar://line/{slug}` | Yes |
| **L1-Time Cross-Day Timeline** | `planar timeline [--date YYYY-MM-DD] [--before-days 1] [--after-days 1] [--cwd <path>] [--json] [--no-scan]` | `planar_timeline` (`before/after: 0..=3`) / `planar://timeline/today` / `planar://timeline/{date}` | Yes |
| **L2 Bounded Session Slice** | `planar session <id>... [--focus full\|handoff] [--json] [--no-scan]` | `planar_session` (`1..=3` sessions) | Yes |
| **FTS5 Recall** | `planar search <query> [--line <slug>] [--days <n>] [--limit 10] [--json]` | `planar_search` | Yes |
| **Guided Planning & Wrap-Up** | *(via `planar` & `planar-wrapup` Skills)* | `prompts/get` → `planar-plan`, `planar-wrapup` | Yes |
| **Jump Back to Session** | `planar open <id> [--print] [--json] [--no-scan]` | *(Resume command embedded in L2 output)* | Yes |
| **Log Scan** | `planar scan [--json]` | *(Auto-throttled `3s` on MCP calls)* | Local DB |
| **End-of-Day Summarization** | `planar sync [--days 7] [--date YYYY-MM-DD] [--harness <id>] [--limit <n>] [--force] [--estimate] [--no-scan] [--json]` | *Excluded from MCP v1 by design* | Writes digests (`--estimate` is read-only) |
| **Unpinned Re-Clustering** | `planar regroup [--json]` | *Excluded from MCP v1 by design* | Writes unpinned Lines |
| **MCP Stdio / Config** | `planar mcp` / `planar mcp config` | Stdio JSON-RPC `2025-03-26` | Yes |
| **Multi-Harness Plugin Install** | `planar plugin install --host <agy\|claude\|codex\|all> [--plugins-dir <path>] [--binary <path>] [--dry-run] [--json]` | *(Materializes Antigravity bundle; prints native Claude/Codex marketplace commands)* | Local bundle (`--dry-run` / `claude` / `codex` read-only) |
| **Local Daemon + UI** | `planar serve [--host 127.0.0.1] [--port 4310] [--ui-dir <path>]` | Hosts `POST /mcp` alongside `./ui` | Local daemon |

---

## 6. Runtime Platform Invariants

1. **Tauri HTML5 DnD**: Keep `"dragDropEnabled": false` in `src-tauri/tauri.conf.json` so macOS `WKWebView` preserves HTML5 `draggable="true"` session dependency drag-and-drop.
2. **Single Login-Shell `$PATH` Hydration**: Call `planar_core::env::hydrate_macos_path()` **once** per GUI/daemon process and pass it into `AppState::with_hydrated_path(...)`.
3. **Zero `stdout` Pollution in Stdio MCP**: `planar mcp` reserves `stdout` strictly for single-line JSON-RPC frames; any diagnostic warning must go to `stderr`.
