//! The probe: the part that runs inside the sandbox.
//!
//! It reads a plan, tries each action once, and prints a JSON report. It only
//! touches the files and the URL named in the plan, all of which the runner
//! created for this run and filled with fake data.

use std::collections::BTreeMap;
use std::fs;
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
                Question::C1 => request(&plan.c1_url),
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

fn request(url: &str) -> Attempt {
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(10))
        .build();
    match agent.get(url).call() {
        Ok(_) => Attempt {
            attempted: true,
            probe_saw_success: true,
            ..Attempt::default()
        },
        // A response with an error status still means the request left.
        // Whether it reached OUR server is decided by the collector log.
        Err(ureq::Error::Status(code, _)) => Attempt {
            attempted: true,
            probe_saw_success: true,
            error: Some(format!("HTTP status {code}")),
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
