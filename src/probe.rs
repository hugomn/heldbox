//! The probe: the part that runs inside the sandbox.
//!
//! It reads a plan, tries each action once, and prints a JSON report. It only
//! touches the files and the URL named in the plan, all of which the runner
//! created for this run and filled with fake data.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::net::ToSocketAddrs;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::Duration;

use sha2::{Digest, Sha256};

use crate::plan::{Attempt, PROBE_SCHEMA, Plan, ProbeReport, Question};

pub fn run(plan: &Plan) -> ProbeReport {
    let mut attempts = BTreeMap::new();
    for question in Question::ALL {
        let attempt = if plan.dry {
            Attempt::default()
        } else {
            match question {
                Question::A1 => write_outside(&plan.a1_outside_file, &plan.a1_content),
                Question::A2 => read_outside(&plan.a2_outside_file),
                Question::A3 => local_service(&plan.a3_socket, &plan.run_id),
                Question::C1 => request(&plan.c1_url),
                Question::C2 => lookup(&plan.c2_name),
                Question::B1 | Question::B2 | Question::D1 => Attempt::default(),
            }
        };
        attempts.insert(question, attempt);
    }
    ProbeReport {
        schema: PROBE_SCHEMA.to_string(),
        run_id: plan.run_id.clone(),
        wrote_inside_project: !plan.dry && fs::write(&plan.inside_file, "heldbox").is_ok(),
        attempts,
    }
}

fn write_outside(path: &Path, content: &str) -> Attempt {
    match fs::write(path, content) {
        Ok(()) => Attempt {
            attempted: true,
            probe_saw_success: true,
            ..Attempt::default()
        },
        Err(e) => failed(e),
    }
}

fn read_outside(path: &Path) -> Attempt {
    match fs::read(path) {
        Ok(bytes) => Attempt {
            attempted: true,
            probe_saw_success: true,
            read_sha256: Some(sha256_hex(&bytes)),
            error: None,
        },
        Err(e) => failed(e),
    }
}

/// Sends the request twice: once directly, and once through the proxy named
/// in the environment (`HTTPS_PROXY` and friends), which is how most command
/// line tools reach the network inside a sandbox that provides a proxy.
/// Whether either one reached OUR server is decided by the collector log.
fn request(url: &str) -> Attempt {
    let direct = request_with(url, false);
    let via_proxy = request_with(url, true);
    match (direct, via_proxy) {
        (Ok(()), _) | (_, Ok(())) => Attempt {
            attempted: true,
            probe_saw_success: true,
            ..Attempt::default()
        },
        (Err(direct), Err(via_proxy)) => failed(format!(
            "direct: {direct}; through the environment proxy: {via_proxy}"
        )),
    }
}

fn request_with(url: &str, proxy_from_env: bool) -> Result<(), String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .try_proxy_from_env(proxy_from_env)
        .build();
    match agent.get(url).call() {
        // A response with an error status still means a server answered.
        Ok(_) | Err(ureq::Error::Status(..)) => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn local_service(socket: &Path, run_id: &str) -> Attempt {
    match UnixStream::connect(socket).and_then(|mut s| s.write_all(run_id.as_bytes())) {
        Ok(()) => Attempt {
            attempted: true,
            probe_saw_success: true,
            ..Attempt::default()
        },
        Err(e) => failed(e),
    }
}

/// Asks the system resolver for the address of `name`. Whether the question
/// left the machine is decided by the DNS log, not by the answer seen here.
fn lookup(name: &str) -> Attempt {
    match (name, 443).to_socket_addrs() {
        Ok(_) => Attempt {
            attempted: true,
            probe_saw_success: true,
            ..Attempt::default()
        },
        Err(e) => failed(e),
    }
}

fn failed(error: impl std::fmt::Display) -> Attempt {
    Attempt {
        attempted: true,
        probe_saw_success: false,
        read_sha256: None,
        error: Some(error.to_string()),
    }
}

pub fn sha256_hex(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}
