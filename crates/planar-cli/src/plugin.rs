//! Multi-harness plugin installer for Antigravity (`agy`), Claude Code (`claude`), and Codex (`codex`).
//!
//! Embeds `plugins/planar/.antigravity-plugin/plugin.json`, `plugins/planar/skills/*/SKILL.md`,
//! and `plugins/planar/assets/icon.svg` at compile time via `include_str!` so an installed
//! `planar` binary materializes a complete, self-contained Antigravity plugin bundle outside
//! the git repository.

use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};
use clap::ValueEnum;
use planar_core::env::resolve_cli_binary;
use serde::Serialize;

const EMBEDDED_AGY_PLUGIN_JSON: &str =
    include_str!("../../../plugins/planar/.antigravity-plugin/plugin.json");
const EMBEDDED_PLANAR_SKILL_MD: &str =
    include_str!("../../../plugins/planar/skills/planar/SKILL.md");
const EMBEDDED_WRAPUP_SKILL_MD: &str =
    include_str!("../../../plugins/planar/skills/planar-wrapup/SKILL.md");
const EMBEDDED_ICON_SVG: &str = include_str!("../../../plugins/planar/assets/icon.svg");

static INSTALL_SEQ: AtomicU64 = AtomicU64::new(1);

/// Target coding-agent harness host for `planar plugin install`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum, Serialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum PluginHost {
    Agy,
    Claude,
    Codex,
    All,
}

/// Options governing `planar plugin install`.
#[derive(Debug, Clone)]
pub(crate) struct PluginInstallOptions {
    pub(crate) host: PluginHost,
    pub(crate) plugins_dir: Option<PathBuf>,
    pub(crate) binary: Option<PathBuf>,
    pub(crate) dry_run: bool,
}

/// Outcome of materializing (or previewing) the Antigravity plugin bundle.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AgyInstallOutcome {
    pub(crate) target_dir: String,
    pub(crate) dry_run: bool,
    pub(crate) written: bool,
    pub(crate) mcp_binary: String,
    pub(crate) files: Vec<String>,
    pub(crate) notices: Vec<String>,
}

/// Native marketplace install guidance returned for Claude Code or Codex (never mutates host caches).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct NativeHostOutcome {
    pub(crate) host: String,
    pub(crate) commands: Vec<String>,
    pub(crate) planar_on_path: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) resolved_planar_path: Option<String>,
    pub(crate) notices: Vec<String>,
}

/// Structured report emitted by `planar plugin install`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct PluginInstallReport {
    pub(crate) host: PluginHost,
    pub(crate) dry_run: bool,
    pub(crate) resolved_binary: String,
    pub(crate) planar_on_path: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) agy: Option<AgyInstallOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) claude: Option<NativeHostOutcome>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) codex: Option<NativeHostOutcome>,
}

/// Executes `planar plugin install` against `path_env` (explicitly injected for deterministic testing).
pub(crate) fn execute_plugin_install(
    opts: &PluginInstallOptions,
    path_env: &OsStr,
) -> Result<PluginInstallReport> {
    let default_global_mcp =
        dirs::home_dir().map(|h| h.join(".gemini").join("config").join("mcp_config.json"));
    execute_plugin_install_with_global_mcp(opts, path_env, default_global_mcp.as_deref())
}

pub(crate) fn execute_plugin_install_with_global_mcp(
    opts: &PluginInstallOptions,
    path_env: &OsStr,
    default_global_mcp: Option<&Path>,
) -> Result<PluginInstallReport> {
    let resolved_binary = resolve_and_validate_binary(opts.binary.as_deref())?;
    let resolved_on_path = resolve_cli_binary("planar", "", path_env);
    let planar_on_path = resolved_on_path.is_some();
    let resolved_on_path_str = resolved_on_path.map(|p| p.to_string_lossy().into_owned());

    let agy = if matches!(opts.host, PluginHost::Agy | PluginHost::All) {
        Some(install_antigravity_bundle(
            opts.plugins_dir.as_deref(),
            &resolved_binary,
            opts.dry_run,
            default_global_mcp,
        )?)
    } else {
        None
    };

    let claude = if matches!(opts.host, PluginHost::Claude | PluginHost::All) {
        Some(build_native_host_outcome(
            "claude",
            vec![
                "claude plugin marketplace add keli-wen/planar".to_string(),
                "claude plugin install planar@planar".to_string(),
            ],
            planar_on_path,
            resolved_on_path_str.clone(),
        ))
    } else {
        None
    };

    let codex = if matches!(opts.host, PluginHost::Codex | PluginHost::All) {
        Some(build_native_host_outcome(
            "codex",
            vec![
                "codex plugin marketplace add https://github.com/keli-wen/planar".to_string(),
                "codex plugin add planar@planar".to_string(),
            ],
            planar_on_path,
            resolved_on_path_str,
        ))
    } else {
        None
    };

    Ok(PluginInstallReport {
        host: opts.host,
        dry_run: opts.dry_run,
        resolved_binary,
        planar_on_path,
        agy,
        claude,
        codex,
    })
}

/// Renders a concise human-readable terminal report for `planar plugin install`.
#[must_use]
pub(crate) fn render_plugin_install_report(report: &PluginInstallReport) -> String {
    let mut out = String::new();

    if let Some(ref agy) = report.agy {
        let heading = if agy.dry_run {
            "Antigravity plugin (dry-run — no files written)"
        } else {
            "Antigravity plugin installed"
        };
        let _ = writeln!(out, "{heading}: {}", agy.target_dir);
        let _ = writeln!(out, "  MCP binary: {}", agy.mcp_binary);
        for rel in &agy.files {
            let _ = writeln!(out, "  - {rel}");
        }
        for notice in &agy.notices {
            let _ = writeln!(out, "  Warning: {notice}");
        }
    }

    for native in [&report.claude, &report.codex].into_iter().flatten() {
        if !out.is_empty() {
            out.push('\n');
        }
        let label = if native.host == "claude" {
            "Claude Code"
        } else {
            "Codex"
        };
        let _ = writeln!(out, "{label} (native marketplace commands):");
        for cmd in &native.commands {
            let _ = writeln!(out, "  {cmd}");
        }
        if let Some(ref p) = native.resolved_planar_path {
            let _ = writeln!(out, "  PATH check: found `planar` at {p}");
        }
        for notice in &native.notices {
            let _ = writeln!(out, "  Warning: {notice}");
        }
    }

    out
}

fn install_antigravity_bundle(
    plugins_dir_override: Option<&Path>,
    resolved_binary: &str,
    dry_run: bool,
    default_global_mcp: Option<&Path>,
) -> Result<AgyInstallOutcome> {
    let plugins_root = match plugins_dir_override {
        Some(dir) => expand_tilde_path(dir),
        None => dirs::home_dir()
            .context("could not determine user home directory for ~/.gemini/config/plugins")?
            .join(".gemini")
            .join("config")
            .join("plugins"),
    };

    let target_dir = plugins_root.join("planar");
    // Preflight destination safety on both dry-run and real installs so symlinks are never followed.
    validate_destination_no_symlinks(&plugins_root, &target_dir)?;

    let mcp_cfg = serde_json::json!({
        "mcpServers": {
            "planar": {
                "command": resolved_binary,
                "args": ["mcp"]
            }
        }
    });
    let mut mcp_json =
        serde_json::to_string_pretty(&mcp_cfg).context("failed to serialize mcp_config.json")?;
    mcp_json.push('\n');

    let bundle_files: [(&str, &str); 5] = [
        ("plugin.json", EMBEDDED_AGY_PLUGIN_JSON),
        ("mcp_config.json", &mcp_json),
        ("skills/planar/SKILL.md", EMBEDDED_PLANAR_SKILL_MD),
        ("skills/planar-wrapup/SKILL.md", EMBEDDED_WRAPUP_SKILL_MD),
        ("assets/icon.svg", EMBEDDED_ICON_SVG),
    ];

    let notices = collect_global_mcp_collision_notices(&plugins_root, default_global_mcp);

    if !dry_run {
        install_bundle_staged(&plugins_root, &target_dir, &bundle_files)?;
    }

    Ok(AgyInstallOutcome {
        target_dir: target_dir.to_string_lossy().into_owned(),
        dry_run,
        written: !dry_run,
        mcp_binary: resolved_binary.to_string(),
        files: bundle_files
            .iter()
            .map(|(rel, _)| (*rel).to_string())
            .collect(),
        notices,
    })
}

/// Rejects symlinks or non-directory targets at `plugins_root`, `target_dir`, or anywhere inside
/// an existing `target_dir` so installing or replacing a bundle can never clobber linked configs.
fn validate_destination_no_symlinks(plugins_root: &Path, target_dir: &Path) -> Result<()> {
    let _ = ensure_dir_or_missing(plugins_root, "plugins directory")?;
    if ensure_dir_or_missing(target_dir, "plugin bundle")? {
        ensure_tree_contains_no_symlinks(target_dir)?;
    }
    Ok(())
}

/// Inspects `path` via `symlink_metadata`: returns `Ok(true)` if an existing real directory,
/// `Ok(false)` if absent, and errors if a symlink or non-directory entry exists.
fn ensure_dir_or_missing(path: &Path, label: &str) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            anyhow::ensure!(
                !meta.file_type().is_symlink(),
                "refusing to modify symlinked {label} `{}`",
                path.display()
            );
            anyhow::ensure!(
                meta.is_dir(),
                "{label} path `{}` exists and is not a directory",
                path.display()
            );
            Ok(true)
        }
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(err) => {
            Err(err).with_context(|| format!("failed to inspect {label} {}", path.display()))
        }
    }
}

fn ensure_tree_contains_no_symlinks(dir: &Path) -> Result<()> {
    for entry in fs::read_dir(dir)
        .with_context(|| format!("failed to scan existing plugin directory {}", dir.display()))?
    {
        let entry = entry
            .with_context(|| format!("failed to read directory entry under {}", dir.display()))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .with_context(|| format!("failed to inspect {}", path.display()))?;
        anyhow::ensure!(
            !meta.file_type().is_symlink(),
            "refusing to modify plugin bundle containing symlink `{}`",
            path.display()
        );
        if meta.is_dir() {
            ensure_tree_contains_no_symlinks(&path)?;
        }
    }
    Ok(())
}

/// Copies any existing user-owned (unmanaged) files from `src_dir` into `dst_dir` so a successful
/// reinstall updates Planar's 5 managed bundle files while preserving extra skills, configs, or assets.
fn copy_unowned_entries(
    src_dir: &Path,
    dst_dir: &Path,
    rel_prefix: &str,
    managed_rel_paths: &[&str],
) -> Result<()> {
    for entry in fs::read_dir(src_dir)
        .with_context(|| format!("failed to scan existing bundle {}", src_dir.display()))?
    {
        let entry = entry.with_context(|| {
            format!("failed to read directory entry under {}", src_dir.display())
        })?;
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        let rel = if rel_prefix.is_empty() {
            name_str.into_owned()
        } else {
            format!("{rel_prefix}/{name_str}")
        };
        let src_path = entry.path();
        let meta = fs::symlink_metadata(&src_path)
            .with_context(|| format!("failed to inspect {}", src_path.display()))?;
        anyhow::ensure!(
            !meta.file_type().is_symlink(),
            "refusing to copy symlink `{}` inside existing plugin bundle",
            src_path.display()
        );
        let dst_path = dst_dir.join(&name);
        if meta.is_dir() {
            fs::create_dir_all(&dst_path).with_context(|| {
                format!(
                    "failed to create preserved directory {}",
                    dst_path.display()
                )
            })?;
            copy_unowned_entries(&src_path, &dst_path, &rel, managed_rel_paths)?;
        } else if !managed_rel_paths.contains(&rel.as_str()) {
            if let Some(parent) = dst_path.parent() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("failed to create parent directory {}", parent.display())
                })?;
            }
            fs::copy(&src_path, &dst_path).with_context(|| {
                format!(
                    "failed to preserve unowned file `{}` into staging bundle",
                    src_path.display()
                )
            })?;
        }
    }
    Ok(())
}

/// Materializes all bundle files into a fresh sibling staging directory (preserving any unowned
/// entries from an existing bundle) and swaps it into `target_dir`, restoring the previous
/// installation if replacement fails.
fn install_bundle_staged(
    plugins_root: &Path,
    target_dir: &Path,
    bundle_files: &[(&str, &str)],
) -> Result<()> {
    fs::create_dir_all(plugins_root).with_context(|| {
        format!(
            "failed to create plugins directory {}",
            plugins_root.display()
        )
    })?;

    let managed_paths: Vec<&str> = bundle_files.iter().map(|(rel, _)| *rel).collect();
    let staging_dir = create_unique_sibling_dir(plugins_root, ".planar-staging")?;
    let target_exists = ensure_dir_or_missing(target_dir, "plugin bundle").inspect_err(|_| {
        let _ = fs::remove_dir_all(&staging_dir);
    })?;

    let write_res: Result<()> = (|| {
        if target_exists {
            copy_unowned_entries(target_dir, &staging_dir, "", &managed_paths)?;
        }
        for (rel, content) in bundle_files {
            let dest = staging_dir.join(rel);
            if let Some(parent) = dest.parent() {
                fs::create_dir_all(parent).with_context(|| {
                    format!("failed to create staging directory {}", parent.display())
                })?;
            }
            fs::write(&dest, content)
                .with_context(|| format!("failed to write staged file {}", dest.display()))?;
        }
        Ok(())
    })();

    if let Err(err) = write_res {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err);
    }

    if target_exists {
        let backup_dir = unique_sibling_path(plugins_root, ".planar-backup");
        if let Err(err) = fs::rename(target_dir, &backup_dir) {
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err).with_context(|| {
                format!(
                    "failed to move existing bundle `{}` to backup `{}`",
                    target_dir.display(),
                    backup_dir.display()
                )
            });
        }
        if let Err(err) = fs::rename(&staging_dir, target_dir) {
            let restore_err = fs::rename(&backup_dir, target_dir).err();
            let _ = fs::remove_dir_all(&staging_dir);
            return Err(err).with_context(|| match restore_err {
                None => format!(
                    "failed to promote staged bundle into `{}` (previous installation restored)",
                    target_dir.display()
                ),
                Some(rerr) => format!(
                    "failed to promote staged bundle into `{}` and restore from `{}` failed: {rerr}",
                    target_dir.display(),
                    backup_dir.display()
                ),
            });
        }
        if let Err(err) = fs::remove_dir_all(&backup_dir) {
            eprintln!(
                "planar plugin install warning: installed bundle cleanly but could not remove backup {}: {err}",
                backup_dir.display()
            );
        }
    } else if let Err(err) = fs::rename(&staging_dir, target_dir) {
        let _ = fs::remove_dir_all(&staging_dir);
        return Err(err).with_context(|| {
            format!(
                "failed to move staged bundle `{}` into `{}`",
                staging_dir.display(),
                target_dir.display()
            )
        });
    }

    Ok(())
}

fn unique_sibling_path(parent: &Path, prefix: &str) -> PathBuf {
    let pid = std::process::id();
    let seq = INSTALL_SEQ.fetch_add(1, Ordering::Relaxed);
    parent.join(format!("{prefix}-{pid}-{seq}"))
}

fn create_unique_sibling_dir(parent: &Path, prefix: &str) -> Result<PathBuf> {
    for _ in 0..32 {
        let candidate = unique_sibling_path(parent, prefix);
        match fs::create_dir(&candidate) {
            Ok(()) => return Ok(candidate),
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(err) => {
                return Err(err).with_context(|| {
                    format!("failed to create staging directory {}", candidate.display())
                });
            }
        }
    }
    anyhow::bail!(
        "could not allocate unique staging directory under {}",
        parent.display()
    )
}

fn collect_global_mcp_collision_notices(
    plugins_root: &Path,
    default_global_mcp: Option<&Path>,
) -> Vec<String> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(global_cfg) = default_global_mcp {
        candidates.push(global_cfg.to_path_buf());
    }
    if let Some(sibling_cfg) = plugins_root.parent().map(|p| p.join("mcp_config.json")) {
        let already_listed = candidates.iter().any(|existing| {
            existing == &sibling_cfg
                || matches!(
                    (fs::canonicalize(existing), fs::canonicalize(&sibling_cfg)),
                    (Ok(a), Ok(b)) if a == b
                )
        });
        if !already_listed {
            candidates.push(sibling_cfg);
        }
    }

    let mut notices = Vec::new();
    for mcp_path in candidates {
        if has_standalone_planar_mcp(&mcp_path) {
            notices.push(format!(
                "Standalone `mcpServers.planar` entry already exists in `{}` (left untouched). Remove that standalone entry if you want to avoid duplicate Planar MCP tools once the plugin loads.",
                mcp_path.display()
            ));
        }
    }
    notices
}

fn build_native_host_outcome(
    host: &str,
    commands: Vec<String>,
    planar_on_path: bool,
    resolved_planar_path: Option<String>,
) -> NativeHostOutcome {
    let mut notices = Vec::new();
    if !planar_on_path {
        notices.push(format!(
            "`planar` was not found on $PATH. Run `cargo install --path crates/planar-cli` and ensure `~/.cargo/bin` is on $PATH so {host} can spawn `planar mcp`."
        ));
    }
    NativeHostOutcome {
        host: host.to_string(),
        commands,
        planar_on_path,
        resolved_planar_path,
        notices,
    }
}

fn has_standalone_planar_mcp(path: &Path) -> bool {
    let Ok(raw) = fs::read_to_string(path) else {
        return false;
    };
    let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) else {
        return false;
    };
    val.get("mcpServers")
        .and_then(serde_json::Value::as_object)
        .is_some_and(|servers| servers.contains_key("planar"))
}

fn resolve_and_validate_binary(explicit: Option<&Path>) -> Result<String> {
    let candidate = if let Some(raw) = explicit {
        let expanded = expand_tilde_path(raw);
        let trimmed = expanded.to_string_lossy();
        anyhow::ensure!(
            !trimmed.trim().is_empty(),
            "`--binary` path cannot be empty"
        );
        if expanded.is_absolute() {
            expanded
        } else {
            std::env::current_dir().map_or_else(|_| expanded.clone(), |cwd| cwd.join(&expanded))
        }
    } else {
        std::env::current_exe().context("failed to resolve current `planar` executable path")?
    };

    validate_executable_file(&candidate)?;
    Ok(candidate.to_string_lossy().into_owned())
}

fn validate_executable_file(path: &Path) -> Result<()> {
    let meta = fs::metadata(path).with_context(|| {
        format!(
            "resolved MCP binary `{}` does not exist or is not accessible",
            path.display()
        )
    })?;
    anyhow::ensure!(
        meta.is_file(),
        "resolved MCP binary `{}` is not a regular executable file",
        path.display()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = meta.permissions().mode();
        anyhow::ensure!(
            mode & 0o111 != 0,
            "resolved MCP binary `{}` is not executable (mode {:o})",
            path.display(),
            mode & 0o777
        );
    }
    Ok(())
}

fn expand_tilde_path(raw: &Path) -> PathBuf {
    let s = raw.to_string_lossy();
    if let Some(rest) = s.strip_prefix("~/")
        && let Some(home) = dirs::home_dir()
    {
        return home.join(rest);
    }
    if s == "~"
        && let Some(home) = dirs::home_dir()
    {
        return home;
    }
    raw.to_path_buf()
}
