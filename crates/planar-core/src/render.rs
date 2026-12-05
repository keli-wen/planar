//! Shared token-frugal Markdown formatters used 1:1 by both `planar` CLI subcommands
//! and Planar's read-only MCP tools/resources (`planar_status`, `planar_line`,
//! `planar_timeline`, `planar_session`, `planar_search`).

use std::fmt::Write as _;

use crate::defaults::{
    MAX_TIMELINE_BRIDGE_SESSIONS_PER_DAY, MAX_TIMELINE_DEPS_RENDERED,
    MAX_TIMELINE_FOCAL_SESSIONS_RENDERED, MAX_TIMELINE_LINES_RENDERED, MAX_TIMELINE_MARKDOWN_CHARS,
    MAX_TIMELINE_OVERLAP_LINES_PER_SLOT, MAX_TIMELINE_OVERLAP_SLOTS_RENDERED,
    TIMELINE_DIGEST_CHARS, TIMELINE_TITLE_CHARS,
};
use crate::env::build_resume_command;
use crate::model::{
    BatchLinesResponse, BatchSessionsResponse, SearchResponse, SessionDepLink, SessionFocus,
    SlicedTurnDto, StatusSnapshot, TimelineBridgeDay, TimelineSnapshot,
};
use crate::pricing::format_tokens_compact;

/// Formats an L0 `StatusSnapshot` into scannable Markdown (~300–600 tokens).
#[must_use]
pub fn render_l0_status(snap: &StatusSnapshot) -> String {
    let mut out = String::new();

    let harnesses = if snap.harness_counts.is_empty() {
        "none".to_string()
    } else {
        snap.harness_counts
            .iter()
            .map(|h| format!("{}={}", h.harness, h.count))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let cwd_suffix = snap.cwd.as_deref().map_or_else(String::new, |c| {
        format!(" · cwd={}", truncate_chars(c, 120))
    });
    let _ = writeln!(
        out,
        "Planar L0 · {} ({}) · window={}d{cwd_suffix}",
        snap.generated_at_local, snap.tz_label, snap.window_days
    );
    let _ = writeln!(
        out,
        "Active agent time: today {} | {}d {}{} · harnesses: {harnesses}",
        fmt_minutes(snap.total_today_minutes),
        snap.window_days,
        fmt_minutes(snap.total_window_minutes),
        fmt_usage_suffix(snap.total_window_tokens, snap.total_window_cost_usd)
    );

    if !snap.live_sessions.is_empty() {
        let _ = writeln!(out, "\nLive sibling sessions:");
        for live in &snap.live_sessions {
            let mut flags = Vec::new();
            if live.matches_cwd {
                flags.push("same cwd");
            }
            if live.has_open_turn {
                flags.push("open turn");
            } else {
                flags.push("active");
            }
            let line_tag = live
                .line_name
                .as_deref()
                .map_or_else(String::new, |ln| format!(" · Line: {ln}"));
            let _ = writeln!(
                out,
                "  - [{}] {} (`{}`) [{}]{line_tag} · {} steps",
                live.harness,
                truncate_chars(&live.label, 72),
                live.id,
                flags.join(", "),
                live.steps
            );
        }
    }

    let _ = writeln!(out, "\nLines:");
    if snap.lines.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        for line in &snap.lines {
            let mut tags = vec![
                fmt_priority(line.priority).to_string(),
                line.status.clone(),
                if line.pinned {
                    "pinned".to_string()
                } else {
                    "discovered".to_string()
                },
            ];
            if line.matches_cwd {
                tags.push("cwd".to_string());
            }
            if line.running_sessions > 0 {
                tags.push(format!("{} running", line.running_sessions));
            }
            let mut tail_notes = String::new();
            if !line.last_active_recency.is_empty() && line.last_active_recency != "running" {
                let _ = write!(tail_notes, " · last {}", line.last_active_recency);
            }
            if line.open_followups > 0 {
                let _ = write!(tail_notes, " · {} left open", line.open_followups);
            }
            let _ = writeln!(
                out,
                "  - {} (`{}`) [{}] · today {} | {}d {}{} · {}/{} sessions{tail_notes}",
                line.name,
                line.id,
                tags.join(", "),
                fmt_minutes(line.today_minutes),
                snap.window_days,
                fmt_minutes(line.window_minutes),
                fmt_usage_suffix(line.window_tokens, line.window_cost_usd),
                line.active_today_sessions,
                line.total_sessions
            );
            if !line.description.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "    Brief: {}",
                    truncate_chars(line.description.trim(), 120)
                );
            }
        }
    }

    let drift_notes = compute_drift_notes(snap);
    if !drift_notes.is_empty() {
        let _ = writeln!(out, "\nPriority vs. Time drift:");
        for note in drift_notes {
            let _ = writeln!(out, "  - {note}");
        }
    }

    let _ = writeln!(
        out,
        "\nUnsummarized (Sync queue: {} · today {} | {}d {}{}):",
        snap.unsummarized_count,
        fmt_minutes(snap.unsummarized_today_minutes),
        snap.window_days,
        fmt_minutes(snap.unsummarized_window_minutes),
        fmt_usage_suffix(
            snap.unsummarized_window_tokens,
            snap.unsummarized_window_cost_usd
        )
    );
    if snap.top_unsummarized.is_empty() {
        let _ = writeln!(out, "  (none)");
    } else {
        for item in &snap.top_unsummarized {
            let preview = truncate_chars(&item.prompt, 88);
            let _ = writeln!(
                out,
                "  - [{}] {} · {} steps{} · {} (`{}`)",
                item.harness,
                item.recency,
                item.steps,
                fmt_usage_suffix(item.total_tokens, item.cost_usd.unwrap_or(0.0)),
                preview,
                item.id
            );
        }
    }

    let _ = writeln!(
        out,
        "\nShort sessions: {} · today {} | {}d {}{}",
        snap.short_count,
        fmt_minutes(snap.short_today_minutes),
        snap.window_days,
        fmt_minutes(snap.short_window_minutes),
        fmt_usage_suffix(snap.short_window_tokens, snap.short_window_cost_usd)
    );

    if !snap.dependencies.is_empty() {
        let _ = writeln!(out, "\nDependencies:");
        for dep in &snap.dependencies {
            let _ = writeln!(
                out,
                "  - `{}` -> `{}` ({}, {})",
                dep.from_session_id, dep.to_session_id, dep.kind, dep.source
            );
        }
    }

    out
}

/// Formats a batch L1 `BatchLinesResponse` into scannable Markdown.
#[must_use]
pub fn render_l1_lines(resp: &BatchLinesResponse) -> String {
    let mut out = String::new();

    for (idx, line) in resp.lines.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let kind = if line.pinned { "pinned" } else { "discovered" };
        let _ = writeln!(out, "## Line: {} (`{}`)", line.name, line.id);
        let _ = writeln!(
            out,
            "Meta: {} · {} · {kind} · today {} | 7d {} | total {}{} · {} sessions ({} archived, {} running)",
            fmt_priority(line.priority),
            line.status,
            fmt_minutes(line.today_minutes),
            fmt_minutes(line.week_minutes),
            fmt_minutes(line.total_minutes),
            fmt_usage_suffix(line.total_tokens, line.total_cost_usd),
            line.total_sessions,
            line.archived_sessions,
            line.running_sessions
        );
        if line.description.trim().is_empty() {
            let _ = writeln!(out, "Line Brief: (none)");
        } else {
            let _ = writeln!(out, "Line Brief: {}", line.description.trim());
        }

        if line.sessions.is_empty() {
            let _ = writeln!(out, "Sessions: (none)");
            continue;
        }

        let _ = writeln!(
            out,
            "Sessions (showing {}/{}):",
            line.returned_sessions, line.total_sessions
        );
        for sess in &line.sessions {
            let mut flags = Vec::new();
            if sess.running {
                if sess.has_open_turn {
                    flags.push("open turn");
                } else {
                    flags.push("running");
                }
            }
            if sess.archived {
                flags.push("archived");
            }
            let flag_str = if flags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", flags.join(", "))
            };
            let _ = writeln!(
                out,
                "  - **{}** (`{}`) · [{}] {} ({}) · {} · {} steps{}{flag_str}",
                sess.title,
                sess.id,
                sess.harness,
                sess.recency,
                sess.last_active_local,
                fmt_minutes(sess.active_minutes),
                sess.steps,
                fmt_usage_suffix(sess.total_tokens, sess.cost_usd.unwrap_or(0.0))
            );
            if !sess.stopped_at.trim().is_empty() {
                let _ = writeln!(out, "    Stopped at: {}", sess.stopped_at.trim());
            }
            if !sess.left_open.trim().is_empty() {
                let _ = writeln!(out, "    Left open: {}", sess.left_open.trim());
            }
            if !sess.depends_on.is_empty() {
                let _ = writeln!(out, "    Depends on: {}", fmt_dep_links(&sess.depends_on));
            }
            if !sess.depended_by.is_empty() {
                let _ = writeln!(out, "    Unblocks: {}", fmt_dep_links(&sess.depended_by));
            }
        }
    }

    if !resp.not_found.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "Not found: {}",
            resp.not_found
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
        if !resp.available_lines.is_empty() {
            let hints = resp
                .available_lines
                .iter()
                .map(|h| format!("`{}` ({}, {})", h.id, h.name, fmt_priority(h.priority)))
                .collect::<Vec<_>>()
                .join(", ");
            let _ = writeln!(out, "Available lines: {hints}");
        }
    }

    out
}

/// Formats a bounded-batch L2 `BatchSessionsResponse` into scannable Markdown.
#[must_use]
pub fn render_l2_sessions(resp: &BatchSessionsResponse) -> String {
    let mut out = String::new();

    for (idx, sess) in resp.sessions.iter().enumerate() {
        if idx > 0 {
            out.push('\n');
        }
        let heading_title = sess
            .digest
            .as_ref()
            .map(|d| d.title.as_str())
            .filter(|t| !t.trim().is_empty())
            .unwrap_or(sess.first_user_prompt.as_str());

        let _ = writeln!(
            out,
            "## Session: {} (`{}`)",
            truncate_chars(heading_title, 96),
            sess.id
        );
        let line_label = sess.line_name.as_deref().unwrap_or("(unassigned)");
        let _ = writeln!(
            out,
            "Meta: [{}] · Line: {line_label} · focus={} · {} ({}) · {} · {}/{} dialogue/raw steps{}",
            sess.harness,
            sess.focus.as_str(),
            sess.recency,
            sess.last_active_local,
            fmt_minutes(sess.active_minutes),
            sess.extracted_dialogue_steps,
            sess.steps,
            fmt_usage_suffix(sess.total_tokens, sess.cost_usd.unwrap_or(0.0))
        );
        let _ = writeln!(
            out,
            "Workspace: {}",
            sess.cwd.as_deref().unwrap_or("(unknown)")
        );
        let src_state = if sess.source_exists {
            "exists"
        } else {
            "pruned"
        };
        let _ = writeln!(out, "Transcript: {} ({src_state})", sess.source_path);
        if let Some(resume_cmd) = build_resume_command(&sess.harness, &sess.id, sess.cwd.as_deref())
        {
            let _ = writeln!(out, "Resume: `{resume_cmd}`");
        }

        if !sess.depends_on.is_empty() {
            let _ = writeln!(out, "Depends on: {}", fmt_dep_links(&sess.depends_on));
        }
        if !sess.depended_by.is_empty() {
            let _ = writeln!(out, "Unblocks: {}", fmt_dep_links(&sess.depended_by));
        }

        if let Some(ref digest) = sess.digest {
            if !digest.stopped_at.trim().is_empty() {
                let _ = writeln!(out, "Stopped at: {}", digest.stopped_at.trim());
            }
            if !digest.left_open.trim().is_empty() {
                let _ = writeln!(out, "Left open: {}", digest.left_open.trim());
            }
        } else if sess.focus == SessionFocus::Handoff || !sess.source_exists {
            let _ = writeln!(out, "Opening prompt: {}", sess.first_user_prompt);
        }

        if !sess.source_exists {
            let _ = writeln!(
                out,
                "_Source trajectory log was pruned on disk; showing stored digest and metadata only._"
            );
            continue;
        }

        append_turn_section(&mut out, "HEAD (Opening turns)", &sess.head);
        append_turn_section(&mut out, "MIDDLE (User prompts only)", &sess.middle_users);
        append_turn_section(&mut out, "TAIL (Closing turns)", &sess.tail);
    }

    if !resp.not_found.is_empty() {
        if !out.is_empty() {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "Not found: {}",
            resp.not_found
                .iter()
                .map(|s| format!("`{s}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    for amb in &resp.ambiguous {
        let _ = writeln!(
            out,
            "Ambiguous `{}` -> candidates: {}",
            amb.query,
            amb.candidates
                .iter()
                .map(|c| format!("`{c}`"))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }

    out
}

/// Formats an L1 time-axis `TimelineSnapshot` into compact cross-day Markdown (~800–1500 tokens).
#[must_use]
pub fn render_timeline(snap: &TimelineSnapshot) -> String {
    let mut out = String::new();

    let harnesses = if snap.harness_counts.is_empty() {
        "none".to_string()
    } else {
        snap.harness_counts
            .iter()
            .map(|h| format!("{}={}", h.harness, h.count))
            .collect::<Vec<_>>()
            .join(", ")
    };

    let cwd_suffix = snap.cwd.as_deref().map_or_else(String::new, |c| {
        format!(" · cwd={}", truncate_chars(c, 120))
    });
    let _ = writeln!(
        out,
        "Planar Timeline · {} ({}, {}) · window={}..{} (before={}d, after={}d){cwd_suffix}",
        snap.focal_date,
        snap.focal_day_label,
        snap.tz_label,
        snap.window_start_date,
        snap.window_end_date,
        snap.before_days,
        snap.after_days
    );

    let wall_part = match snap.wall_clock_span.as_deref() {
        Some(span) => format!(
            " | wall clock {} ({span})",
            fmt_minutes(snap.wall_clock_minutes)
        ),
        None => String::new(),
    };
    let _ = writeln!(
        out,
        "Focal day: agent time {}{wall_part}{} · harnesses: {harnesses}",
        fmt_minutes(snap.total_focal_minutes),
        fmt_usage_suffix(snap.total_focal_tokens, snap.total_focal_cost_usd)
    );

    if !snap.overlap_slots.is_empty() {
        let shown_slots = snap
            .overlap_slots
            .len()
            .min(MAX_TIMELINE_OVERLAP_SLOTS_RENDERED);
        let slots = snap
            .overlap_slots
            .iter()
            .take(shown_slots)
            .map(|slot| {
                let shown_lines = slot
                    .line_names
                    .len()
                    .min(MAX_TIMELINE_OVERLAP_LINES_PER_SLOT);
                let mut names = slot.line_names[..shown_lines]
                    .iter()
                    .map(|n| truncate_chars(n, 48))
                    .collect::<Vec<_>>()
                    .join(" + ");
                let extra_lines = slot.line_names.len().saturating_sub(shown_lines);
                if extra_lines > 0 {
                    let _ = write!(names, " +{extra_lines}");
                }
                format!("{} ({names})", slot.label)
            })
            .collect::<Vec<_>>()
            .join("; ");
        let extra_slots = snap.overlap_slots.len().saturating_sub(shown_slots);
        let suffix = if extra_slots > 0 {
            format!(" (+{extra_slots} more)")
        } else {
            String::new()
        };
        let _ = writeln!(
            out,
            "Multi-line overlap ({}h): {slots}{suffix}",
            snap.overlap_slots.len()
        );
    }

    // Reserve headroom inside MAX_TIMELINE_MARKDOWN_CHARS so Sync queue, Short sessions, and
    // Cross-Day Bridge sections (up to 6 day headers + omission footers) always fit under budget.
    let focal_char_ceiling = MAX_TIMELINE_MARKDOWN_CHARS.saturating_mul(65) / 100;
    let bridge_char_ceiling = MAX_TIMELINE_MARKDOWN_CHARS.saturating_sub(800);

    let _ = writeln!(out, "\n## Focal Day ({})", snap.focal_date);
    if snap.lines.is_empty() {
        let _ = writeln!(out, "  (no active Line sessions)");
    } else {
        let mut focal_budget = MAX_TIMELINE_FOCAL_SESSIONS_RENDERED;
        let mut rendered_lines = 0_usize;
        let mut omitted_lines = 0_usize;
        let mut omitted_line_sessions = 0_usize;
        let mut omitted_line_minutes = 0_i64;

        for line in &snap.lines {
            if rendered_lines >= MAX_TIMELINE_LINES_RENDERED || out.len() >= focal_char_ceiling {
                omitted_lines += 1;
                omitted_line_sessions += line.sessions.len();
                omitted_line_minutes += line.focal_minutes;
                continue;
            }
            rendered_lines += 1;

            let mut tags = vec![
                fmt_priority(line.priority).to_string(),
                line.status.clone(),
                if line.pinned {
                    "pinned".to_string()
                } else {
                    "discovered".to_string()
                },
            ];
            if line.matches_cwd {
                tags.push("cwd".to_string());
            }
            let _ = writeln!(
                out,
                "\n### {} (`{}`) [{}] · {}{}",
                truncate_chars(&line.name, 64),
                line.id,
                tags.join(", "),
                fmt_minutes(line.focal_minutes),
                fmt_usage_suffix(line.focal_tokens, line.focal_cost_usd)
            );
            if !line.description.trim().is_empty() {
                let _ = writeln!(
                    out,
                    "Brief: {}",
                    truncate_chars(line.description.trim(), 120)
                );
            }
            let mut rendered_in_line = 0_usize;
            for sess in &line.sessions {
                if focal_budget == 0 || out.len() >= focal_char_ceiling {
                    break;
                }
                focal_budget -= 1;
                rendered_in_line += 1;

                let mut flags = Vec::new();
                if sess.has_open_turn {
                    flags.push("open turn");
                } else if sess.running {
                    flags.push("running");
                }
                if sess.archived {
                    flags.push("archived");
                }
                if sess.cross_day {
                    flags.push("cross-day");
                }
                if sess.matches_cwd {
                    flags.push("cwd");
                }
                let flag_str = if flags.is_empty() {
                    String::new()
                } else {
                    format!(" [{}]", flags.join(", "))
                };
                let _ = writeln!(
                    out,
                    "  - **{}** (`{}`) · [{}] {} · {} · {} steps{}{flag_str}",
                    truncate_chars(&sess.title, TIMELINE_TITLE_CHARS),
                    sess.id,
                    sess.harness,
                    sess.time_span,
                    fmt_minutes(sess.focal_minutes),
                    sess.steps,
                    fmt_usage_suffix(sess.total_tokens, sess.cost_usd.unwrap_or(0.0))
                );
                append_digest_notes(&mut out, &sess.stopped_at, &sess.left_open);
                if !sess.depends_on.is_empty() {
                    let _ = writeln!(
                        out,
                        "    Depends on: {}",
                        fmt_dep_links_capped(&sess.depends_on, MAX_TIMELINE_DEPS_RENDERED)
                    );
                }
                if !sess.depended_by.is_empty() {
                    let _ = writeln!(
                        out,
                        "    Unblocks: {}",
                        fmt_dep_links_capped(&sess.depended_by, MAX_TIMELINE_DEPS_RENDERED)
                    );
                }
            }
            let omitted = line.sessions.len().saturating_sub(rendered_in_line);
            if omitted > 0 {
                let word = if omitted == 1 { "session" } else { "sessions" };
                let _ = writeln!(
                    out,
                    "  (+{omitted} more {word} on this Line omitted for brevity)"
                );
            }
        }
        if omitted_lines > 0 {
            let line_word = if omitted_lines == 1 { "Line" } else { "Lines" };
            let sess_word = if omitted_line_sessions == 1 {
                "session"
            } else {
                "sessions"
            };
            let _ = writeln!(
                out,
                "\n  (+{omitted_lines} more active {line_word} / {omitted_line_sessions} {sess_word} omitted for brevity, {})",
                fmt_minutes(omitted_line_minutes)
            );
        }
    }

    if snap.unsummarized_count == 0 {
        let _ = writeln!(
            out,
            "\nUnsummarized (Sync queue: 0 in window): (all digests ready)"
        );
    } else {
        let _ = writeln!(
            out,
            "\nUnsummarized (Sync queue: {} in window, {} on focal day · {}):",
            snap.unsummarized_count,
            snap.unsummarized_focal_count,
            fmt_minutes(snap.unsummarized_window_minutes)
        );
        let mut shown_unsumm = 0_usize;
        for item in &snap.unsummarized {
            if out.len() >= bridge_char_ceiling {
                break;
            }
            shown_unsumm += 1;
            let mut flags = Vec::new();
            if item.has_open_turn {
                flags.push("open turn");
            } else if item.running {
                flags.push("running");
            }
            if item.matches_cwd {
                flags.push("cwd");
            }
            let flag_str = if flags.is_empty() {
                String::new()
            } else {
                format!(" [{}]", flags.join(", "))
            };
            let mins_part = if item.active_on_focal {
                fmt_minutes(item.focal_minutes)
            } else {
                format!("{} on {}", fmt_minutes(item.window_minutes), item.date)
            };
            let _ = writeln!(
                out,
                "  - [{}] {} · {} steps{} · {} (`{}`){flag_str}",
                item.harness,
                mins_part,
                item.steps,
                fmt_usage_suffix(item.total_tokens, item.cost_usd.unwrap_or(0.0)),
                truncate_chars(&item.prompt, TIMELINE_TITLE_CHARS),
                item.id
            );
        }
        if snap.unsummarized_count > shown_unsumm {
            let _ = writeln!(
                out,
                "  (+{} more unsummarized in window)",
                snap.unsummarized_count - shown_unsumm
            );
        }
    }

    let _ = writeln!(
        out,
        "\nShort sessions (focal day): {} · {}",
        snap.short_count,
        fmt_minutes(snap.short_focal_minutes)
    );

    if snap.before_days > 0 || snap.after_days > 0 {
        if snap.before_bridge.is_empty() && snap.after_bridge.is_empty() {
            let _ = writeln!(out, "\n## Cross-Day Bridge\n  (no adjacent-day activity)");
        } else {
            let _ = writeln!(out, "\n## Cross-Day Bridge");
            for day in &snap.before_bridge {
                append_bridge_day(&mut out, "Before", day, bridge_char_ceiling);
            }
            for day in &snap.after_bridge {
                append_bridge_day(&mut out, "After", day, bridge_char_ceiling);
            }
        }
    }

    enforce_markdown_budget(&mut out, MAX_TIMELINE_MARKDOWN_CHARS);
    out
}

fn enforce_markdown_budget(out: &mut String, max_chars: usize) {
    const SUFFIX: &str = "\n… (truncated to fit timeline budget)\n";
    if out.chars().count() <= max_chars {
        return;
    }
    let keep = max_chars.saturating_sub(SUFFIX.chars().count());
    let byte_end = out
        .char_indices()
        .nth(keep)
        .map_or(out.len(), |(idx, _)| idx);
    out.truncate(byte_end);
    if let Some(last_nl) = out.rfind('\n') {
        out.truncate(last_nl);
    }
    out.push_str(SUFFIX);
}

fn append_digest_notes(out: &mut String, stopped_at: &str, left_open: &str) {
    if !stopped_at.trim().is_empty() {
        let _ = writeln!(
            out,
            "    Stopped at: {}",
            truncate_chars(stopped_at.trim(), TIMELINE_DIGEST_CHARS)
        );
    }
    if !left_open.trim().is_empty() {
        let _ = writeln!(
            out,
            "    Left open: {}",
            truncate_chars(left_open.trim(), TIMELINE_DIGEST_CHARS)
        );
    }
}

fn append_bridge_day(
    out: &mut String,
    side_label: &str,
    day: &TimelineBridgeDay,
    char_ceiling: usize,
) {
    let _ = writeln!(
        out,
        "\n### {side_label}: {} ({}) · {}",
        day.date,
        day.day_label,
        fmt_minutes(day.total_minutes)
    );
    let max_items = day.sessions.len().min(MAX_TIMELINE_BRIDGE_SESSIONS_PER_DAY);
    let mut rendered_count = 0_usize;
    for sess in day.sessions.iter().take(max_items) {
        if out.len() >= char_ceiling {
            break;
        }
        rendered_count += 1;
        let line_part = sess
            .line_name
            .as_deref()
            .map_or_else(String::new, |ln| format!(" · Line: {ln}"));
        let mut tags: Vec<&str> = sess.bridge_reasons.iter().map(String::as_str).collect();
        if sess.has_open_turn {
            tags.push("open turn");
        } else if sess.running {
            tags.push("running");
        }
        if sess.archived {
            tags.push("archived");
        }
        if sess.matches_cwd {
            tags.push("cwd");
        }
        let tag_str = if tags.is_empty() {
            String::new()
        } else {
            format!(" [{}]", tags.join(", "))
        };
        let _ = writeln!(
            out,
            "  - **{}** (`{}`) · [{}]{line_part} · {} · {}{tag_str}",
            truncate_chars(&sess.title, TIMELINE_TITLE_CHARS),
            sess.id,
            sess.harness,
            sess.time_span,
            fmt_minutes(sess.day_minutes)
        );
        append_digest_notes(out, &sess.stopped_at, &sess.left_open);
    }
    let omitted_bridged = day.sessions.len().saturating_sub(rendered_count);
    if omitted_bridged > 0 {
        let word = if omitted_bridged == 1 {
            "session"
        } else {
            "sessions"
        };
        let _ = writeln!(
            out,
            "  (+{omitted_bridged} more bridged {word} omitted for brevity)"
        );
    }
    if day.collapsed_session_count > 0 {
        let sess_word = if day.collapsed_session_count == 1 {
            "session"
        } else {
            "sessions"
        };
        if day.collapsed_line_count > 0 {
            let line_word = if day.collapsed_line_count == 1 {
                "Line"
            } else {
                "Lines"
            };
            let _ = writeln!(
                out,
                "  +{} other {sess_word} across {} {line_word} ({})",
                day.collapsed_session_count,
                day.collapsed_line_count,
                fmt_minutes(day.collapsed_minutes)
            );
        } else {
            let _ = writeln!(
                out,
                "  +{} other {sess_word} ({})",
                day.collapsed_session_count,
                fmt_minutes(day.collapsed_minutes)
            );
        }
    }
}

/// Formats an FTS5 `SearchResponse` into compact ranked Markdown hits.
#[must_use]
pub fn render_search_results(resp: &SearchResponse) -> String {
    let mut out = String::new();

    let line_part = resp
        .line_filter
        .as_deref()
        .map_or_else(String::new, |l| format!(" · line={l}"));
    let days_part = resp
        .days
        .map_or_else(String::new, |d| format!(" · window={d}d"));
    let _ = writeln!(
        out,
        "Planar Search · query=\"{}\"{line_part}{days_part} · {} hit(s)",
        resp.query,
        resp.hits.len()
    );

    if resp.hits.is_empty() {
        let _ = writeln!(out, "  (no matching sessions)");
        return out;
    }

    for hit in &resp.hits {
        let line_label = hit.line_name.as_deref().unwrap_or("(unassigned)");
        let _ = writeln!(
            out,
            "  - **{}** (`{}`) · [{}] · Line: {line_label} · {} ({}) · {}",
            hit.title,
            hit.session_id,
            hit.harness,
            hit.recency,
            hit.last_active_local,
            fmt_minutes(hit.active_minutes)
        );
        if !hit.stopped_at.trim().is_empty() {
            let _ = writeln!(out, "    Stopped at: {}", hit.stopped_at.trim());
        }
        if !hit.left_open.trim().is_empty() {
            let _ = writeln!(out, "    Left open: {}", hit.left_open.trim());
        }
        if hit.stopped_at.trim().is_empty() && hit.left_open.trim().is_empty() {
            let _ = writeln!(
                out,
                "    Prompt: {}",
                truncate_chars(&hit.first_user_prompt, 120)
            );
        }
    }

    out
}

fn compute_drift_notes(snap: &StatusSnapshot) -> Vec<String> {
    let mut notes = Vec::new();
    if snap.total_window_minutes < 30 {
        return notes;
    }

    let mut has_high_prio = false;
    for line in &snap.lines {
        if line.status == "active" && matches!(line.priority, 1 | 2) {
            has_high_prio = true;
            if line.window_minutes == 0 {
                notes.push(format!(
                    "{} Line `{}` (`{}`) logged 0m in the last {}d.",
                    fmt_priority(line.priority),
                    line.name,
                    line.id,
                    snap.window_days
                ));
            }
        }
    }

    if has_high_prio && snap.total_window_minutes >= 60 {
        let unpinned_or_bucket_mins: i64 = snap
            .lines
            .iter()
            .filter(|l| !l.pinned || l.id == "one-off")
            .map(|l| l.window_minutes)
            .sum::<i64>()
            + snap.unsummarized_window_minutes
            + snap.short_window_minutes;
        let pct = (unpinned_or_bucket_mins * 100) / snap.total_window_minutes.max(1);
        if pct >= 55 {
            notes.push(format!(
                "Unpinned / One-off / unsummarized work consumed {pct}% ({}) of {}d agent time.",
                fmt_minutes(unpinned_or_bucket_mins),
                snap.window_days
            ));
        }
    }

    notes
}

fn append_turn_section(out: &mut String, heading: &str, turns: &[SlicedTurnDto]) {
    if turns.is_empty() {
        return;
    }
    let _ = writeln!(out, "\n### {heading}");
    for turn in turns {
        let _ = writeln!(out, "[{} #{}] {}", turn.role, turn.index, turn.text);
    }
}

fn fmt_dep_links(links: &[SessionDepLink]) -> String {
    links
        .iter()
        .map(|l| {
            let state = if l.running { ", running" } else { "" };
            format!(
                "{} (`{}`, {}{state})",
                truncate_chars(&l.title, 48),
                l.session_id,
                l.kind
            )
        })
        .collect::<Vec<_>>()
        .join("; ")
}

fn fmt_dep_links_capped(links: &[SessionDepLink], max_items: usize) -> String {
    let shown = links.len().min(max_items);
    let mut rendered = fmt_dep_links(&links[..shown]);
    let omitted = links.len().saturating_sub(shown);
    if omitted > 0 {
        let _ = write!(rendered, " (+{omitted} more)");
    }
    rendered
}

fn fmt_usage_suffix(tokens: u64, cost_usd: f64) -> String {
    if tokens == 0 {
        return String::new();
    }
    let tok = format_tokens_compact(tokens);
    if cost_usd >= 0.005 {
        format!(" · {tok} tok (≈ ${cost_usd:.2})")
    } else if cost_usd > 0.0 {
        format!(" · {tok} tok (≈ <$0.01)")
    } else {
        format!(" · {tok} tok")
    }
}

fn fmt_minutes(mins: i64) -> String {
    let m = mins.max(0);
    if m == 0 {
        return "0m".to_string();
    }
    let h = m / 60;
    let rem = m % 60;
    if h == 0 {
        format!("{rem}m")
    } else {
        format!("{h}h {rem:02}m")
    }
}

fn fmt_priority(priority: u8) -> &'static str {
    match priority {
        1 => "P1 Urgent",
        2 => "P2 High",
        3 => "P3 Medium",
        4 => "P4 Low",
        _ => "No priority",
    }
}

fn truncate_chars(text: &str, max_chars: usize) -> String {
    let count = text.chars().count();
    if count <= max_chars {
        return text.to_string();
    }
    let mut s: String = text.chars().take(max_chars.saturating_sub(3)).collect();
    s.push_str("...");
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{
        HarnessCount, TimelineBridgeSession, TimelineLineGroup, TimelineOverlapSlot,
        TimelineSessionItem, TimelineUnsummarizedItem,
    };

    #[test]
    fn render_timeline_formats_focal_overlap_bridges_collapsed_and_unsummarized() {
        let snap = TimelineSnapshot {
            focal_date: "2026-11-14".to_string(),
            focal_day_label: "Sat, Nov 14".to_string(),
            generated_at_local: "2026-11-15 18:00".to_string(),
            tz_label: "UTC+8".to_string(),
            before_days: 1,
            after_days: 1,
            window_start_date: "2026-11-13".to_string(),
            window_end_date: "2026-11-15".to_string(),
            cwd: Some("/Users/demo/repos/planar".to_string()),
            cwd_line_ids: vec!["planar-core".to_string()],
            total_focal_minutes: 120,
            wall_clock_minutes: 90,
            wall_clock_span: Some("00:00–16:15".to_string()),
            total_focal_tokens: 245_000,
            total_focal_cost_usd: 0.42,
            harness_counts: vec![HarnessCount {
                harness: "codex".to_string(),
                count: 2,
            }],
            overlap_slots: vec![TimelineOverlapSlot {
                hour: 14,
                label: "14:00–15:00".to_string(),
                line_ids: vec!["planar-core".to_string(), "search-engine".to_string()],
                line_names: vec!["Planar Core".to_string(), "Search Engine".to_string()],
            }],
            lines: vec![TimelineLineGroup {
                id: "planar-core".to_string(),
                name: "Planar Core".to_string(),
                description: "Core Rust engine".to_string(),
                pinned: true,
                is_system_bucket: false,
                priority: 1,
                status: "active".to_string(),
                matches_cwd: true,
                focal_minutes: 70,
                focal_tokens: 180_000,
                focal_cost_usd: 0.31,
                sessions: vec![TimelineSessionItem {
                    id: "claude:overnight-1".to_string(),
                    harness: "claude".to_string(),
                    title: "Overnight burst audit".to_string(),
                    focal_minutes: 30,
                    time_span: "00:00–00:30".to_string(),
                    steps: 8,
                    stopped_at: "Verified midnight split".to_string(),
                    left_open: "Add overlap test".to_string(),
                    running: true,
                    has_open_turn: true,
                    archived: false,
                    cross_day: true,
                    matches_cwd: true,
                    total_tokens: 100_000,
                    cost_usd: Some(0.18),
                    depends_on: vec![SessionDepLink {
                        session_id: "claude:dep-prev".to_string(),
                        kind: "depends_on".to_string(),
                        source: "manual".to_string(),
                        title: "Provision fixture".to_string(),
                        line_id: Some("infra".to_string()),
                        running: false,
                    }],
                    depended_by: Vec::new(),
                }],
            }],
            unsummarized_count: 1,
            unsummarized_focal_count: 1,
            unsummarized_window_minutes: 15,
            unsummarized: vec![TimelineUnsummarizedItem {
                id: "codex:unsumm-1".to_string(),
                harness: "codex".to_string(),
                date: "2026-11-14".to_string(),
                active_on_focal: true,
                focal_minutes: 15,
                window_minutes: 15,
                steps: 6,
                running: false,
                has_open_turn: false,
                matches_cwd: true,
                recency: "2h ago".to_string(),
                total_tokens: 20_000,
                cost_usd: Some(0.04),
                prompt: "Check pending digest queue".to_string(),
            }],
            short_count: 2,
            short_focal_minutes: 6,
            before_bridge: vec![TimelineBridgeDay {
                date: "2026-11-13".to_string(),
                day_label: "Fri, Nov 13".to_string(),
                total_minutes: 65,
                sessions: vec![TimelineBridgeSession {
                    id: "claude:overnight-1".to_string(),
                    harness: "claude".to_string(),
                    line_id: Some("planar-core".to_string()),
                    line_name: Some("Planar Core".to_string()),
                    title: "Overnight burst audit".to_string(),
                    day_minutes: 30,
                    time_span: "23:30–24:00".to_string(),
                    stopped_at: "Verified midnight split".to_string(),
                    left_open: "Add overlap test".to_string(),
                    running: false,
                    has_open_turn: false,
                    archived: false,
                    matches_cwd: true,
                    bridge_reasons: vec!["cross_midnight".to_string()],
                }],
                collapsed_session_count: 2,
                collapsed_line_count: 2,
                collapsed_minutes: 35,
            }],
            after_bridge: Vec::new(),
        };

        let md = render_timeline(&snap);
        assert!(md.contains("Planar Timeline · 2026-11-14 (Sat, Nov 14, UTC+8)"));
        assert!(md.contains("agent time 2h 00m | wall clock 1h 30m (00:00–16:15)"));
        assert!(md.contains("Multi-line overlap (1h): 14:00–15:00 (Planar Core + Search Engine)"));
        assert!(md.contains("### Planar Core (`planar-core`) [P1 Urgent, active, pinned, cwd]"));
        assert!(md.contains("[open turn, cross-day, cwd]"));
        assert!(md.contains("Depends on: Provision fixture (`claude:dep-prev`, depends_on)"));
        assert!(md.contains("Unsummarized (Sync queue: 1 in window, 1 on focal day · 15m):"));
        assert!(md.contains("Short sessions (focal day): 2 · 6m"));
        assert!(md.contains("### Before: 2026-11-13 (Fri, Nov 13) · 1h 05m"));
        assert!(md.contains("[cross_midnight, cwd]"));
        assert!(md.contains("+2 other sessions across 2 Lines (35m)"));
    }

    #[test]
    fn render_timeline_handles_empty_day_and_ready_digests() {
        let snap = TimelineSnapshot {
            focal_date: "2026-11-20".to_string(),
            focal_day_label: "Fri, Nov 20".to_string(),
            generated_at_local: "2026-11-15 18:00".to_string(),
            tz_label: "UTC+8".to_string(),
            before_days: 1,
            after_days: 1,
            window_start_date: "2026-11-19".to_string(),
            window_end_date: "2026-11-21".to_string(),
            cwd: None,
            cwd_line_ids: Vec::new(),
            total_focal_minutes: 0,
            wall_clock_minutes: 0,
            wall_clock_span: None,
            total_focal_tokens: 0,
            total_focal_cost_usd: 0.0,
            harness_counts: Vec::new(),
            overlap_slots: Vec::new(),
            lines: Vec::new(),
            unsummarized_count: 0,
            unsummarized_focal_count: 0,
            unsummarized_window_minutes: 0,
            unsummarized: Vec::new(),
            short_count: 0,
            short_focal_minutes: 0,
            before_bridge: Vec::new(),
            after_bridge: Vec::new(),
        };

        let md = render_timeline(&snap);
        assert!(md.contains("(no active Line sessions)"));
        assert!(md.contains("Unsummarized (Sync queue: 0 in window): (all digests ready)"));
        assert!(md.contains("(no adjacent-day activity)"));
    }

    #[test]
    fn render_timeline_surfaces_inactive_open_turns_and_enforces_markdown_budget() {
        let long_digest = "x".repeat(400);
        let many_focal: Vec<TimelineSessionItem> = (0..30)
            .map(|idx| TimelineSessionItem {
                id: format!("codex:focal-{idx}"),
                harness: "codex".to_string(),
                title: format!("Session {idx} {}", "t".repeat(120)),
                focal_minutes: 10,
                time_span: "10:00–10:10".to_string(),
                steps: 6,
                stopped_at: long_digest.clone(),
                left_open: long_digest.clone(),
                running: false,
                has_open_turn: idx == 0,
                archived: false,
                cross_day: false,
                matches_cwd: false,
                total_tokens: 1_000,
                cost_usd: None,
                depends_on: (0..5)
                    .map(|d| SessionDepLink {
                        session_id: format!("codex:dep-{d}"),
                        kind: "depends_on".to_string(),
                        source: "manual".to_string(),
                        title: format!("Dep {d}"),
                        line_id: None,
                        running: false,
                    })
                    .collect(),
                depended_by: Vec::new(),
            })
            .collect();

        let many_bridge: Vec<TimelineBridgeSession> = (0..12)
            .map(|idx| TimelineBridgeSession {
                id: format!("claude:bridge-{idx}"),
                harness: "claude".to_string(),
                line_id: Some("planar-core".to_string()),
                line_name: Some("Planar Core".to_string()),
                title: format!("Bridged {idx}"),
                day_minutes: 15,
                time_span: "22:00–22:15".to_string(),
                stopped_at: long_digest.clone(),
                left_open: String::new(),
                running: false,
                has_open_turn: idx == 0,
                archived: false,
                matches_cwd: false,
                bridge_reasons: vec!["cross_midnight".to_string()],
            })
            .collect();

        let snap = TimelineSnapshot {
            focal_date: "2026-11-14".to_string(),
            focal_day_label: "Sat, Nov 14".to_string(),
            generated_at_local: "2026-11-15 18:00".to_string(),
            tz_label: "UTC+8".to_string(),
            before_days: 1,
            after_days: 0,
            window_start_date: "2026-11-13".to_string(),
            window_end_date: "2026-11-14".to_string(),
            cwd: None,
            cwd_line_ids: Vec::new(),
            total_focal_minutes: 300,
            wall_clock_minutes: 180,
            wall_clock_span: Some("09:00–18:00".to_string()),
            total_focal_tokens: 30_000,
            total_focal_cost_usd: 0.0,
            harness_counts: vec![HarnessCount {
                harness: "codex".to_string(),
                count: 30,
            }],
            overlap_slots: Vec::new(),
            lines: vec![TimelineLineGroup {
                id: "planar-core".to_string(),
                name: "Planar Core".to_string(),
                description: String::new(),
                pinned: true,
                is_system_bucket: false,
                priority: 1,
                status: "active".to_string(),
                matches_cwd: false,
                focal_minutes: 300,
                focal_tokens: 30_000,
                focal_cost_usd: 0.0,
                sessions: many_focal,
            }],
            unsummarized_count: 1,
            unsummarized_focal_count: 1,
            unsummarized_window_minutes: 10,
            unsummarized: vec![TimelineUnsummarizedItem {
                id: "codex:abandoned-unsumm".to_string(),
                harness: "codex".to_string(),
                date: "2026-11-14".to_string(),
                active_on_focal: true,
                focal_minutes: 10,
                window_minutes: 10,
                steps: 4,
                running: false,
                has_open_turn: true,
                matches_cwd: false,
                recency: "5h ago".to_string(),
                total_tokens: 0,
                cost_usd: None,
                prompt: "Abandoned open turn queue entry".to_string(),
            }],
            short_count: 0,
            short_focal_minutes: 0,
            before_bridge: vec![TimelineBridgeDay {
                date: "2026-11-13".to_string(),
                day_label: "Fri, Nov 13".to_string(),
                total_minutes: 180,
                sessions: many_bridge,
                collapsed_session_count: 2,
                collapsed_line_count: 1,
                collapsed_minutes: 20,
            }],
            after_bridge: Vec::new(),
        };

        let md = render_timeline(&snap);
        // Inactive open_turn surfaced in all three sections (focal, unsummarized, bridge)
        assert!(md.contains("codex:focal-0`)"));
        assert!(md.contains("[open turn]"));
        assert!(md.contains("(`codex:abandoned-unsumm`) [open turn]"));
        assert!(md.contains("[cross_midnight, open turn]"));
        // Bounded focal, bridge, and dependency rendering with explicit omission counts
        assert!(md.contains("more sessions on this Line omitted for brevity)"));
        assert!(md.contains("(+2 more)"));
        assert!(md.contains("more bridged sessions omitted for brevity)"));
        assert!(!md.contains("codex:focal-29"));
        assert!(!md.contains("claude:bridge-11"));
        assert!(!md.contains(&long_digest));
        // Overall Markdown stays strictly under the 10 KB budget ceiling
        assert!(
            md.len() <= MAX_TIMELINE_MARKDOWN_CHARS,
            "rendered markdown exceeded overall budget: {} bytes",
            md.len()
        );

        // Multi-Line saturated fixture (15 Lines + 12 overlap slots with 6 Lines each) also obeys overall budget
        let multi_lines: Vec<TimelineLineGroup> = (0..15)
            .map(|l| TimelineLineGroup {
                id: format!("line-{l}"),
                name: format!("Project Line {l}"),
                description: "Detailed scope note for line ".repeat(6),
                pinned: true,
                is_system_bucket: false,
                priority: 1,
                status: "active".to_string(),
                matches_cwd: false,
                focal_minutes: 30,
                focal_tokens: 10_000,
                focal_cost_usd: 0.05,
                sessions: vec![TimelineSessionItem {
                    id: format!("codex:l{l}-s0"),
                    harness: "codex".to_string(),
                    title: format!("Line {l} work item"),
                    focal_minutes: 30,
                    time_span: "10:00–10:30".to_string(),
                    steps: 6,
                    stopped_at: long_digest.clone(),
                    left_open: long_digest.clone(),
                    running: false,
                    has_open_turn: false,
                    archived: false,
                    cross_day: false,
                    matches_cwd: false,
                    total_tokens: 10_000,
                    cost_usd: Some(0.05),
                    depends_on: Vec::new(),
                    depended_by: Vec::new(),
                }],
            })
            .collect();
        let multi_overlaps: Vec<TimelineOverlapSlot> = (8..20)
            .map(|h| TimelineOverlapSlot {
                hour: h,
                label: format!("{h:02}:00–{:02}:00", h + 1),
                line_ids: (0..6).map(|i| format!("line-{i}")).collect(),
                line_names: (0..6).map(|i| format!("Project Line {i}")).collect(),
            })
            .collect();
        let mut multi_snap = snap;
        multi_snap.lines = multi_lines;
        multi_snap.overlap_slots = multi_overlaps;
        let multi_md = render_timeline(&multi_snap);
        assert!(multi_md.contains("(+4 more)"));
        assert!(multi_md.contains("+2)"));
        assert!(multi_md.contains("more active Lines"));
        assert!(
            multi_md.chars().count() <= MAX_TIMELINE_MARKDOWN_CHARS,
            "multi-Line saturated markdown exceeded overall budget: {} chars",
            multi_md.chars().count()
        );

        // Pathological 15,000-char --cwd and giant overlap names still stay <= MAX_TIMELINE_MARKDOWN_CHARS
        let mut huge_header_snap = multi_snap;
        huge_header_snap.cwd = Some(format!("/work/{}", "segment/".repeat(2_000)));
        huge_header_snap.overlap_slots = (8..20)
            .map(|h| TimelineOverlapSlot {
                hour: h,
                label: format!("{h:02}:00–{:02}:00", h + 1),
                line_ids: (0..4).map(|i| format!("line-{i}")).collect(),
                line_names: (0..4)
                    .map(|i| format!("Line-{i}-{}", "X".repeat(200)))
                    .collect(),
            })
            .collect();
        let huge_md = render_timeline(&huge_header_snap);
        assert!(
            huge_md.chars().count() <= MAX_TIMELINE_MARKDOWN_CHARS,
            "pathological header/overlap markdown exceeded overall budget: {} chars",
            huge_md.chars().count()
        );
    }
}
