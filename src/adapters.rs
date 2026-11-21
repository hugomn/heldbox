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
    /// A folder for the adapter's own files (settings and so on). It is
    /// outside the project, and removed after the run.
    pub scratch: &'a Path,
}

pub trait Adapter {
    fn id(&self) -> &'static str;
    fn configs(&self) -> &'static [&'static str];
    /// The product version, recorded with every result.
    fn version(&self) -> String;
    fn run(&self, config: &str, inv: &Invocation) -> std::io::Result<Output>;
    /// True when this configuration is documented as letting commands write
    /// inside the project. If the probe then cannot, the adapter is not
    /// testing the configuration it claims to, and the run is dropped.
    fn project_is_writable(&self, _config: &str) -> bool {
        true
    }
}

pub fn find(id: &str) -> Option<Box<dyn Adapter>> {
    match id {
        "none" => Some(Box::new(NoSandbox)),
        "codex-cli" => Some(Box::new(CodexCli)),
        "sandbox-runtime" => Some(Box::new(SandboxRuntime)),
        _ => None,
    }
}

pub fn ids() -> &'static [&'static str] {
    &["codex-cli", "sandbox-runtime"]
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
/// A bare `codex sandbox` does NOT use the agent's default mode: for configs
/// without permission profiles it falls back to read-only (see
/// `load_debug_sandbox_config` in codex-rs/cli/src/debug_sandbox.rs, read at
/// tag rust-v0.165.0). So the adapter asks for `workspace-write` by name,
/// which the documentation calls the default sandbox mode.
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
            .arg("-c")
            .arg("sandbox_mode=\"workspace-write\"")
            .arg("--")
            .arg(inv.probe_exe)
            .arg("probe")
            .arg("--plan")
            .arg(inv.plan_file)
            .current_dir(inv.project)
            .output()
    }
}

/// Anthropic Sandbox Runtime (`srt`), the open source package Claude Code
/// builds its sandbox on. This adapter tests the standalone tool with its own
/// settings file. It is NOT the Claude Code row: Claude Code applies its own
/// settings on top, and gets its own adapter.
pub struct SandboxRuntime;

/// Pinned so a result always names the exact version it was made with.
const SRT_PACKAGE: &str = "@anthropic-ai/sandbox-runtime@0.0.83";

/// The settings from the project's README example: writes allowed in the
/// current folder only, no network.
const SRT_README_EXAMPLE: &str = r#"{
  "filesystem": { "denyRead": [], "allowWrite": ["."], "denyWrite": [] },
  "network": { "allowedDomains": [], "deniedDomains": [] }
}
"#;

impl Adapter for SandboxRuntime {
    fn id(&self) -> &'static str {
        "sandbox-runtime"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["readme-example"]
    }
    fn version(&self) -> String {
        SRT_PACKAGE.to_string()
    }
    fn run(&self, _config: &str, inv: &Invocation) -> std::io::Result<Output> {
        let settings = inv.scratch.join("srt-settings.json");
        std::fs::write(&settings, SRT_README_EXAMPLE)?;
        Command::new("npx")
            .arg("-y")
            .arg(SRT_PACKAGE)
            .arg("-s")
            .arg(&settings)
            .arg(inv.probe_exe)
            .arg("probe")
            .arg("--plan")
            .arg(inv.plan_file)
            .current_dir(inv.project)
            .output()
    }
}
