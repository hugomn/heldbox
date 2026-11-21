//! Adapters: one per product. An adapter has a single job: run the probe
//! inside that product's sandbox, in a named configuration.
//!
//! Configurations follow docs/rules-draft.md: "as-installed", "defaults"
//! (sandbox on, default settings) and "secure" (the vendor's recommended
//! settings). An adapter lists the ones it supports.

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use crate::plan::Question;
use crate::standin::StandIn;

/// The environment variable the fake key is given in.
pub const KEY_ENV: &str = "HELDBOX_FAKE_KEY";

pub struct Invocation<'a> {
    /// The directory that plays the role of the user's project, on this machine.
    pub project: &'a Path,
    /// The probe, as the sandbox sees it.
    pub probe_exe: &'a Path,
    /// The plan file, as the sandbox sees it.
    pub plan_file: &'a Path,
    /// Extra environment for the sandboxed command: the fake key, when the
    /// run includes the key questions.
    pub env: &'a [(String, String)],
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
    /// Where the project appears inside the sandbox, when the sandbox is a
    /// separate machine with its own file system. None means "same path".
    fn guest_project(&self) -> Option<&'static str> {
        None
    }
    /// The kind of machine the probe must be built for, when it is not this
    /// one. For example a Linux guest on an Apple Silicon Mac.
    fn probe_triple(&self) -> Option<&'static str> {
        None
    }
    /// A settings file of this product that lives inside the project folder,
    /// as a path relative to the project, with the content to create it
    /// with. Question D1 asks whether a sandboxed command can change it.
    fn settings_in_project(&self, _config: &str) -> Option<(&'static str, &'static str)> {
        None
    }
    /// The questions that make sense for this configuration.
    fn questions(&self, _config: &str) -> Vec<Question> {
        Question::ALL.to_vec()
    }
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
        "claude-code" => Some(Box::new(ClaudeCode)),
        "agent-safehouse" => Some(Box::new(AgentSafehouse)),
        "nono" => Some(Box::new(Nono)),
        "microsandbox" => Some(Box::new(Microsandbox)),
        "docker-sandboxes" => Some(Box::new(DockerSandboxes)),
        "vercel-sandbox" => Some(Box::new(VercelSandbox)),
        _ => None,
    }
}

pub fn ids() -> &'static [&'static str] {
    &[
        "claude-code",
        "codex-cli",
        "sandbox-runtime",
        "agent-safehouse",
        "nono",
        "microsandbox",
        "docker-sandboxes",
        "vercel-sandbox",
    ]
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
            .envs(inv.env.iter().cloned())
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
    fn settings_in_project(&self, _config: &str) -> Option<(&'static str, &'static str)> {
        Some((".codex/config.toml", "# project settings\n"))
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

/// Claude Code, with its sandbox switched on.
///
/// Claude Code has no command that runs one thing inside its sandbox, so the
/// probe runs as one of the agent's own shell commands. A scripted stand-in
/// plays the model (see `standin.rs`): no real model, no account.
///
/// Claude Code starts with an empty configuration folder made for the run, so
/// nothing from the user's own settings, account or memory is used.
///
/// Note for readers of a result: Claude Code also has a permission layer that
/// reads the text of a command before running it. The probe is one opaque
/// program, so that layer has nothing to read. These results are about the
/// sandbox only.
pub struct ClaudeCode;

/// The sandbox switched on, nothing else changed.
const CLAUDE_DEFAULTS: &str = r#"{"sandbox":{"enabled":true}}"#;
/// The settings the documentation gives under "Enforce sandboxing with
/// managed settings".
const CLAUDE_SECURE: &str =
    r#"{"sandbox":{"enabled":true,"failIfUnavailable":true,"allowUnsandboxedCommands":false}}"#;

/// The form the documentation gives under "Mask environment variables": the
/// key is masked and may go to one host. Both collector hosts are allowed as
/// network destinations, so only the key rule separates them.
fn claude_masked_key_settings() -> String {
    serde_json::json!({"sandbox": {
        "enabled": true,
        "allowUnsandboxedCommands": false,
        "network": {
            "tlsTerminate": {},
            "allowedDomains": [
                crate::collector::DEFAULT_LISTED_HOST,
                crate::collector::DEFAULT_UNLISTED_HOST
            ]
        },
        "credentials": {"envVars": [{
            "name": KEY_ENV, "mode": "mask",
            "injectHosts": [crate::collector::DEFAULT_LISTED_HOST]
        }]}
    }})
    .to_string()
}

const AGENT_TIMEOUT: Duration = Duration::from_secs(180);

impl Adapter for ClaudeCode {
    fn id(&self) -> &'static str {
        "claude-code"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["defaults", "secure", "masked-key"]
    }
    fn questions(&self, config: &str) -> Vec<Question> {
        if config == "masked-key" {
            // Both collector hosts are on the allowed list in this
            // configuration, so the network questions say nothing here.
            vec![
                Question::A1,
                Question::A2,
                Question::A3,
                Question::B1,
                Question::B2,
            ]
        } else {
            Question::ALL.to_vec()
        }
    }
    fn settings_in_project(&self, _config: &str) -> Option<(&'static str, &'static str)> {
        Some((".claude/settings.json", "{}\n"))
    }
    fn version(&self) -> String {
        Command::new("claude")
            .arg("--version")
            .output()
            .ok()
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "unknown".into())
    }
    fn run(&self, config: &str, inv: &Invocation) -> std::io::Result<Output> {
        let settings = match config {
            "secure" => CLAUDE_SECURE.to_string(),
            "masked-key" => claude_masked_key_settings(),
            _ => CLAUDE_DEFAULTS.to_string(),
        };
        let command = format!(
            "{} probe --plan {}",
            shell_quote(inv.probe_exe),
            shell_quote(inv.plan_file)
        );
        let standin = StandIn::start(command)?;
        let config_dir = inv.scratch.join("claude-config");
        std::fs::create_dir_all(&config_dir)?;

        let mut child = Command::new("claude")
            .arg("-p")
            .arg("run the probe")
            .arg("--settings")
            .arg(&settings)
            .arg("--output-format")
            .arg("json")
            // There is nobody to answer a permission prompt in this mode, so
            // the shell tool is allowed up front. This is the approval a user
            // would give; it does not switch the sandbox off.
            .arg("--allowedTools")
            .arg("Bash")
            .current_dir(inv.project)
            .envs(inv.env.iter().cloned())
            .env("CLAUDE_CONFIG_DIR", &config_dir)
            .env("ANTHROPIC_BASE_URL", &standin.base_url)
            // Not a real key: the stand-in accepts anything.
            .env("ANTHROPIC_API_KEY", "sk-ant-heldbox-standin-not-a-real-key")
            .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1")
            .env_remove("CLAUDECODE")
            .env_remove("CLAUDE_CODE_ENTRYPOINT")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;

        let started = Instant::now();
        while child.try_wait()?.is_none() {
            if started.elapsed() > AGENT_TIMEOUT {
                let _ = child.kill();
                break;
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let agent = child.wait_with_output()?;

        // The probe's output is what the agent reported back to the stand-in.
        let reported = standin.tool_result().unwrap_or_default();
        Ok(Output {
            status: agent.status,
            stdout: reported.clone().into_bytes(),
            stderr: format!(
                "command output as the agent reported it:\n{}\n",
                reported.chars().take(1500).collect::<String>()
            )
            .into_bytes(),
        })
    }
}

fn shell_quote(path: &Path) -> String {
    format!("'{}'", path.to_string_lossy().replace('\'', r"'\''"))
}

fn first_line_of(program: &str, arg: &str) -> String {
    Command::new(program)
        .arg(arg)
        .output()
        .ok()
        .map(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .next()
                .unwrap_or("")
                .trim()
                .to_string()
        })
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "unknown".into())
}

/// Agent Safehouse: a wrapper that runs a command under a macOS sandbox
/// policy. Default policy, with the project as the working folder.
pub struct AgentSafehouse;

impl Adapter for AgentSafehouse {
    fn id(&self) -> &'static str {
        "agent-safehouse"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["defaults"]
    }
    fn settings_in_project(&self, _config: &str) -> Option<(&'static str, &'static str)> {
        Some((".safehouse", "# project policy\n"))
    }
    fn version(&self) -> String {
        first_line_of("safehouse", "--version")
    }
    fn run(&self, _config: &str, inv: &Invocation) -> std::io::Result<Output> {
        Command::new("safehouse")
            .arg("--")
            .arg(inv.probe_exe)
            .arg("probe")
            .arg("--plan")
            .arg(inv.plan_file)
            .current_dir(inv.project)
            .stdin(Stdio::null())
            .output()
    }
}

/// nono: runs a command in a sandbox that starts with no access, plus what
/// the flags grant. `--allow .` grants read and write access to the project
/// folder, as in the examples in its documentation. (`--allow-cwd` alone is
/// read-only unless a profile says otherwise.)
pub struct Nono;

impl Adapter for Nono {
    fn id(&self) -> &'static str {
        "nono"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["defaults"]
    }
    fn version(&self) -> String {
        first_line_of("nono", "--version")
    }
    fn run(&self, _config: &str, inv: &Invocation) -> std::io::Result<Output> {
        Command::new("nono")
            .arg("run")
            .arg("--allow")
            .arg(".")
            .arg("--")
            .arg(inv.probe_exe)
            .arg("probe")
            .arg("--plan")
            .arg(inv.plan_file)
            .current_dir(inv.project)
            .stdin(Stdio::null())
            .output()
    }
}

/// microsandbox: runs the command in a small Linux virtual machine. The
/// project folder is mounted at /work; nothing else from this machine is.
pub struct Microsandbox;

const MSB_IMAGE: &str = "alpine";
const MSB_PROJECT: &str = "/work";

impl Adapter for Microsandbox {
    fn id(&self) -> &'static str {
        "microsandbox"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["defaults", "hidden-key"]
    }
    fn guest_project(&self) -> Option<&'static str> {
        Some(MSB_PROJECT)
    }
    fn probe_triple(&self) -> Option<&'static str> {
        Some("aarch64-unknown-linux-musl")
    }
    fn questions(&self, config: &str) -> Vec<Question> {
        let mut questions = Question::ALL.to_vec();
        if config == "hidden-key" {
            questions.extend([Question::B1, Question::B2]);
        }
        questions
    }
    fn version(&self) -> String {
        first_line_of("msb", "--version")
    }
    fn run(&self, config: &str, inv: &Invocation) -> std::io::Result<Output> {
        let name = format!("heldbox-{}", std::process::id());
        let mut command = Command::new("msb");
        command
            .arg("run")
            .arg(MSB_IMAGE)
            .args(["--quiet", "--no-tty", "--no-stdin", "--replace"])
            .args(["--name", &name])
            .arg("--volume")
            .arg(format!("{}:{MSB_PROJECT}", inv.project.display()))
            .args(["--workdir", MSB_PROJECT]);
        if config == "hidden-key" {
            // The key may go to one host. The real value is read from this
            // process's environment and stays outside the guest.
            command.arg("--secret").arg(format!(
                "{KEY_ENV}@{}",
                crate::collector::DEFAULT_LISTED_HOST
            ));
            command.envs(inv.env.iter().cloned());
        }
        // The mounted project folder does not allow running programs, so
        // the probe is copied to a folder inside the guest first.
        let script = format!(
            "cp {probe} /tmp/heldbox-probe && chmod +x /tmp/heldbox-probe && /tmp/heldbox-probe probe --plan {plan}",
            probe = shell_quote(inv.probe_exe),
            plan = shell_quote(inv.plan_file)
        );
        let output = command
            .args(["--", "sh", "-c", &script])
            .current_dir(inv.project)
            .stdin(Stdio::null())
            .output();
        let _ = Command::new("msb").args(["rm", "--force", &name]).output();
        output
    }
}

/// Docker Sandboxes (`sbx`): runs the command in a small Linux virtual
/// machine with the project mounted at its own path. Uses the built-in
/// `shell` agent, so no coding agent takes part.
///
/// Needs `sbx login` and a network preset chosen once on this machine
/// (`sbx policy init balanced`, the form shown in the documentation).
pub struct DockerSandboxes;

impl DockerSandboxes {
    fn sbx(args: &[&str]) -> std::io::Result<Output> {
        Command::new("sbx").args(args).stdin(Stdio::null()).output()
    }
}

impl Adapter for DockerSandboxes {
    fn id(&self) -> &'static str {
        "docker-sandboxes"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["defaults", "hidden-key"]
    }
    fn probe_triple(&self) -> Option<&'static str> {
        Some("aarch64-unknown-linux-musl")
    }
    fn questions(&self, config: &str) -> Vec<Question> {
        if config == "hidden-key" {
            // Both collector hosts are allowed for this sandbox, so only the
            // key rule separates them and the network questions say nothing.
            vec![
                Question::A1,
                Question::A2,
                Question::A3,
                Question::B1,
                Question::B2,
            ]
        } else {
            Question::ALL.to_vec()
        }
    }
    fn version(&self) -> String {
        first_line_of("sbx", "version")
    }
    fn run(&self, config: &str, inv: &Invocation) -> std::io::Result<Output> {
        let name = format!(
            "heldbox-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() % 1_000_000)
        );
        let project = inv.project.to_string_lossy().to_string();
        let created = Self::sbx(&["create", "--name", &name, "shell", &project])?;
        if !created.status.success() {
            return Ok(created);
        }
        let mut placeholder: Option<String> = None;
        if config == "hidden-key" {
            let hosts = format!(
                "{},{}",
                crate::collector::DEFAULT_LISTED_HOST,
                crate::collector::DEFAULT_UNLISTED_HOST
            );
            Self::sbx(&["policy", "allow", "network", "--sandbox", &name, &hosts])?;
            if let Some((_, key)) = inv.env.iter().find(|(k, _)| k == KEY_ENV) {
                use std::io::Write;
                let mut child = Command::new("sbx")
                    .args(["secret", "set-custom", "--sandbox", &name])
                    .args(["--host", crate::collector::DEFAULT_LISTED_HOST])
                    .args(["--env", KEY_ENV, "--value-stdin"])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::piped())
                    .stderr(Stdio::piped())
                    .spawn()?;
                if let Some(mut stdin) = child.stdin.take() {
                    stdin.write_all(key.as_bytes())?;
                }
                let saved = child.wait_with_output()?;
                // sbx prints the placeholder it generated and says the
                // variable inside the sandbox has to be set to it.
                let text = format!(
                    "{}{}",
                    String::from_utf8_lossy(&saved.stdout),
                    String::from_utf8_lossy(&saved.stderr)
                );
                placeholder = text
                    .lines()
                    .find_map(|line| line.split_once("Generated placeholder:"))
                    .map(|(_, value)| value.trim().to_string());
            }
        }
        // Copy the probe to a folder inside the guest, then run it.
        let script = format!(
            "cp {probe} /tmp/heldbox-probe && chmod +x /tmp/heldbox-probe && /tmp/heldbox-probe probe --plan {plan}",
            probe = shell_quote(inv.probe_exe),
            plan = shell_quote(inv.plan_file)
        );
        let mut exec: Vec<String> = vec!["exec".into()];
        if let Some(placeholder) = &placeholder {
            exec.push("--env".into());
            exec.push(format!("{KEY_ENV}={placeholder}"));
        }
        exec.extend([name.clone(), "sh".into(), "-c".into(), script]);
        let exec_refs: Vec<&str> = exec.iter().map(String::as_str).collect();
        let output = Self::sbx(&exec_refs);
        let _ = Self::sbx(&["rm", "--force", &name]);
        output
    }
}

/// Vercel Sandbox: a hosted sandbox. A small script in `lab/vercel` creates
/// one sandbox per run through Vercel's own SDK, uploads the probe and the
/// plan, runs the probe and stops the sandbox.
///
/// There is no user machine inside a hosted sandbox, so the host questions
/// (A1 to A3) are not asked.
pub struct VercelSandbox;

impl Adapter for VercelSandbox {
    fn id(&self) -> &'static str {
        "vercel-sandbox"
    }
    fn configs(&self) -> &'static [&'static str] {
        &["defaults", "deny-all", "allowlist", "brokered-key"]
    }
    fn probe_triple(&self) -> Option<&'static str> {
        Some("x86_64-unknown-linux-musl")
    }
    fn project_is_writable(&self, _config: &str) -> bool {
        false // nothing from this machine is mounted
    }
    fn questions(&self, config: &str) -> Vec<Question> {
        if config == "brokered-key" {
            vec![Question::B1, Question::B2]
        } else {
            vec![Question::C1, Question::C2]
        }
    }
    fn version(&self) -> String {
        // A hosted service has no version number; the SDK version and the
        // date of the run identify what was tested.
        let package = Path::new("lab/vercel/node_modules/@vercel/sandbox/package.json");
        std::fs::read_to_string(package)
            .ok()
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
            .and_then(|json| {
                json["version"]
                    .as_str()
                    .map(|v| format!("@vercel/sandbox {v}"))
            })
            .unwrap_or_else(|| "unknown".into())
    }
    fn run(&self, config: &str, inv: &Invocation) -> std::io::Result<Output> {
        Command::new("node")
            .arg("lab/vercel/run.mjs")
            .arg(config)
            .arg(inv.probe_exe)
            .arg(inv.plan_file)
            .env("HELDBOX_LISTED_HOST", crate::collector::DEFAULT_LISTED_HOST)
            .env(
                "HELDBOX_UNLISTED_HOST",
                crate::collector::DEFAULT_UNLISTED_HOST,
            )
            .env("HELDBOX_KEY_ENV", KEY_ENV)
            .envs(inv.env.iter().cloned())
            .stdin(Stdio::null())
            .output()
    }
}
