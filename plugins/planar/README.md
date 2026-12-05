# Planar Plugin

Planar is a local-first, strictly read-only **Lines × Time** work-plane map across your local coding-agent sessions (Claude Code, Codex, Antigravity, and DeepSeek Harness).

This plugin bundles:

- **Skills**:
  - `planar` — progressive-disclosure planning and recall (`L0 → L1-Lines / L1-Time → L2` + FTS5 search).
  - `planar-wrapup` — evening stop-loss end-of-day wrap-up and historical date timeline recap backed by pre-computed digests.
- **Read-only MCP server (`planar mcp`)**: exposes `planar_status`, `planar_line`, `planar_timeline`, `planar_session`, and `planar_search` (`readOnlyHint: true`, `destructiveHint: false`), plus read-only timeline resources and wrap-up/planning prompts.

## Prerequisites

Install the native `planar` CLI binary so `planar` is available on your `PATH` (from GitHub Releases or `cargo install --path crates/planar-cli`).

## Install

- **Claude Code**:
  ```text
  /plugin install planar --marketplace keli-wen/planar
  ```
  Or via CLI: `claude plugin marketplace add keli-wen/planar && claude plugin install planar@planar`.
- **Codex**:
  ```bash
  codex plugin marketplace add https://github.com/keli-wen/planar
  codex plugin add planar@planar
  ```
- **Antigravity**:
  ```bash
  planar plugin install --host agy
  ```
