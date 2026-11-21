//! The DNS log: outside proof for name lookups (question C2).
//!
//! Every lookup of a name under `DNS_ZONE` is written to a log by the DNS
//! service that hosts the zone. The log is about a minute behind, and reading
//! it needs AWS credentials, so only the lab can answer C2 for now. Without
//! `HELDBOX_AWS_PROFILE` the question is dropped, not guessed.

use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

pub const DNS_ZONE: &str = "d.heldbox.hugo.im";
const LOG_GROUP: &str = "/aws/route53/d.heldbox.hugo.im";
const LOG_REGION: &str = "us-east-1";
/// How long the log may take to show a lookup.
const SETTLE: Duration = Duration::from_secs(120);
const GIVE_UP: Duration = Duration::from_secs(360);

pub fn name_for(run_id: &str) -> String {
    format!("{run_id}.{DNS_ZONE}")
}

pub fn profile() -> Option<String> {
    std::env::var("HELDBOX_AWS_PROFILE")
        .ok()
        .filter(|p| !p.is_empty())
}

/// True when the log holds a lookup that carries `run_id`.
fn seen(profile: &str, run_id: &str) -> Result<bool, String> {
    let output = Command::new("aws")
        .args([
            "--profile",
            profile,
            "--region",
            LOG_REGION,
            "logs",
            "filter-log-events",
        ])
        .args(["--log-group-name", LOG_GROUP])
        .args(["--filter-pattern", &format!("\"{run_id}\"")])
        .args(["--query", "length(events)", "--output", "text"])
        .output()
        .map_err(|e| format!("run the aws command: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "read the DNS log: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    // The command answers page by page, one count per page, and may add a
    // closing line that is not a number. Any page with a match is enough.
    let text = String::from_utf8_lossy(&output.stdout);
    let counts: Vec<u64> = text
        .split_whitespace()
        .filter_map(|token| token.parse().ok())
        .collect();
    if counts.is_empty() {
        return Err(format!(
            "unexpected answer from the DNS log: {}",
            text.trim()
        ));
    }
    Ok(counts.iter().any(|count| *count > 0))
}

/// Waits for the log to catch up, then says for each run id whether its
/// lookup was seen. `known_lookup` is the run without a sandbox: its lookup
/// must appear, so it tells us when the log has caught up.
pub fn resolve(
    profile: &str,
    known_lookup: &str,
    last_run_ended: Instant,
    run_ids: &[&str],
) -> Result<Vec<bool>, String> {
    let started = Instant::now();
    loop {
        if seen(profile, known_lookup)? && last_run_ended.elapsed() >= SETTLE {
            break;
        }
        if started.elapsed() > GIVE_UP {
            break; // The caller sees the known lookup missing and drops C2.
        }
        thread::sleep(Duration::from_secs(15));
    }
    run_ids.iter().map(|id| seen(profile, id)).collect()
}
