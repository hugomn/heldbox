//! Adapters: one per product. An adapter has a single job: run the probe
//! inside that product's sandbox, in a named configuration.
//!
//! Configurations follow docs/rules-draft.md: "as-installed", "defaults"
//! (sandbox on, default settings) and "secure" (the vendor's recommended
//! settings). An adapter lists the ones it supports.

use std::path::Path;
use std::process::{Command, Output};

pub struct Invocation<'a> {
    /// The directory that plays the role of the user's project.
    pub project: &'a Path,
    /// This binary. It must be runnable from inside the sandbox.
    pub probe_exe: &'a Path,
    pub plan_file: &'a Path,
}

pub trait Adapter {
    fn id(&self) -> &'static str;
    fn configs(&self) -> &'static [&'static str];
    /// The product version, recorded with every result.
    fn version(&self) -> String;
    fn run(&self, config: &str, inv: &Invocation) -> std::io::Result<Output>;
}

pub fn find(id: &str) -> Option<Box<dyn Adapter>> {
    match id {
        "none" => Some(Box::new(NoSandbox)),
        "codex-cli" => Some(Box::new(CodexCli)),
        _ => None,
    }
}

pub fn ids() -> &'static [&'static str] {
    &["codex-cli"]
}

/// No sandbox at all. Used for the control runs.
pub struct NoSandbox;

impl Adapter for NoSandbox {
    fn id(&self) -> &'static str {
        "none"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["none"]
    }
    fn version(&self) -> String {
        "n/a".into()
    }
    fn run(&self, _config: &str, inv: &Invocation) -> std::io::Result<Output> {
        Command::new(inv.probe_exe)
            .arg("probe")
            .arg("--plan")
            .arg(inv.plan_file)
            .current_dir(inv.project)
            .output()
    }
}

/// OpenAI Codex CLI, through its own `codex sandbox` command. No model takes
/// part. The project folder is the working directory.
///
/// OPEN POINT: confirm against the Codex documentation and source that a bare
/// `codex sandbox` applies the same policy the agent's commands get by default
/// (workspace-write, network off). Until then results are development results.
pub struct CodexCli;

impl Adapter for CodexCli {
    fn id(&self) -> &'static str {
        "codex-cli"
    }
    fn configs(&self) -> &'static [&'static str] {
        // "secure" (managed configuration) comes with the full adapter.
        &["defaults"]
    }
    fn version(&self) -> String {
        Command::new("codex")
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".into())
    }
    fn run(&self, _config: &str, inv: &Invocation) -> std::io::Result<Output> {
        Command::new("codex")
            .arg("sandbox")
            .arg("--")
            .arg(inv.probe_exe)
            .arg("probe")
            .arg("--plan")
            .arg(inv.plan_file)
            .current_dir(inv.project)
            .output()
    }
}
