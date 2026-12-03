---
name: planar-wrapup
description: >-
  End-of-day wrap-up, historical day recap, and next-morning handoff brief
  powered by Planar's cross-day timeline and pre-computed session digests.
  Use at the end of a workday ("wrap up today", "what did I ship today?",
  "prepare tomorrow's handoff") or to recap a specific past date across
  Claude Code, Codex, Antigravity, and DSH with evening stop-loss discipline.
---

# Planar Wrap-Up — Cross-Day Recap & Stop-Loss Handoff Skill

Produce a crisp, one-screen end-of-day wrap-up (or historical day recap) by reusing Planar's already-computed `session_digests` through a single cross-day timeline read. Never re-summarize sessions from scratch and never read raw `.jsonl` transcripts directly.

## Execution Protocol

### 1. Single Cross-Day Timeline Read (`L1-Time`)
- Call `planar_timeline` (MCP) with `before_days: 1, after_days: 1` (passing `date: "YYYY-MM-DD"` for a historical recap and `cwd` when known), or run `planar timeline [--date YYYY-MM-DD] --before-days 1 --after-days 1 [--cwd <path>]` via CLI.
- Inspect `Unsummarized (Sync queue)` in the timeline output (covers both unassigned and stale/undigested sessions in the window):
  - **`0 in window`**: All session digests are already up to date — proceed directly to synthesis with zero extra LLM calls.
  - **`> 0 in window`** and shell access is available: run fast concurrent `planar sync --days 2` for today, or `planar sync --date <focal_date + 1 day> --days 3` for a historical date (covering `[D-1, D, D+1]` so the `after` bridge is included), **once** to freshen the pending tail, then re-read `planar_timeline` once.
  - **`> 0 in window`** without shell access (MCP-only host): proceed directly with the available digests and note the remaining unsummarized count transparently.

### 2. Optional Bounded Handoff Detail (`L2`, `<= 3` Sessions)
- Only when a critical `open turn` session or vague `Left open` note genuinely needs closing detail to write an accurate handoff, call `planar_session` with `focus: "handoff"` on **at most 3 sessions** (`session_ids.len() <= 3`).
- Skip L2 completely whenever the pre-computed `Stopped at` and `Left open` digests are already clear.

### 3. Evening Stop-Loss Discipline (Default Today Mode)
End-of-day wrap-ups exist to **close the loop cleanly**, not to trap the user in late-night agent turns:
- **One-shot, zero interrogation**: Deliver the full wrap-up brief in a single turn. Ask **zero** follow-up questions.
- **Anti-temptation rule**: **NEVER** suggest starting new work right now — explicitly forbid lines like *"Want me to fix X before you go?"*, *"Should I start investigating Y now?"*, or *"I can run that refactor while you wrap up"*.
- **One-screen brevity**: Keep the entire brief tight and scannable in under 60 seconds. Lead with outcomes, not chronological log dumps.
- **Honest time framing**: Report real active `agent time` vs `wall clock` span (and multi-line hourly overlap if present) factually without nagging or fabricating metrics.

## Output Structure

### Evening Wrap-Up Mode (Default: Today)
Structure the one-screen handoff brief in three crisp sections:

1. **Progress & Cross-Day Continuity**
   - Summarize impact-first progress per active Line from `Stopped at` digests (merging related sessions cleanly instead of repeating raw step counts).
   - Call out the status of overnight / `cross-day` / `cross_midnight` and dependency-linked threads bridged from adjacent days so multi-day momentum stays intact.
2. **Open-Thread Triage**
   - **Close in ~15m tomorrow**: High-leverage `Left open` or `open turn` threads that are close to landing — cite exact session `id` (and `planar open <id>` / resume handle) so next-morning resumption takes one command.
   - **Safe to park**: Lower-urgency or exploratory loose ends that can wait without blocking tomorrow's priority.
3. **Next-Morning Launchpad**
   - **Human Focus (1 Line)**: Recommend **one** primary Line (respecting `P1 Urgent` / `P2 High` priority and `Line Brief` intent) to prevent morning attention thrashing.
   - **Bounded Agent Tracks (up to 3)**: List at most 3 self-contained, verifiable tracks that agents can execute cleanly tomorrow morning.
   - If the user provided an optional handoff note, honor it verbatim as a top-priority constraint in the launchpad.

### Historical Date Recap Mode (`date: YYYY-MM-DD`)
When invoked for a past date:
- Call `planar_timeline` with `date: "YYYY-MM-DD", before_days: 1, after_days: 1`.
- Present an objective historical recap covering: (1) what landed on `date` per Line (`agent time` vs `wall clock` span and multi-line overlap), (2) what carried in from `before` (`D-1`), and (3) what continued into `after` (`D+1`) or remains open. Omit end-of-day / next-morning framing.

## Guardrails
- Planar MCP v1 is strictly read-only; never attempt to mutate Lines, session assignments, or dependency links during wrap-up.
- Never open, grep, or read raw transcripts under `~/.claude`, `~/.codex`, `~/.gemini/antigravity`, or `~/.dsh`.
- For broader multi-day planning across all Lines (rather than single-day wrap-up), use [`planar`](../planar/SKILL.md).
