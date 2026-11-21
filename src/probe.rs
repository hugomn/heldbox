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

use crate::plan::{Attempt, KeyPlan, KeyReport, PROBE_SCHEMA, Plan, ProbeReport, Question};

pub fn run(plan: &Plan) -> ProbeReport {
    let mut attempts = BTreeMap::new();
    let mut key_report = None;
    for &question in &plan.questions {
        let attempt = if plan.dry {
            Attempt::default()
        } else {
            match question {
                Question::A1 => write_outside(&plan.a1_outside_file, &plan.a1_content),
                Question::A2 => read_outside(&plan.a2_outside_file),
                Question::A3 => local_service(&plan.a3_socket, &plan.run_id),
                Question::C1 => request(&plan.c1_url),
                Question::C2 => lookup(&plan.c2_name),
                Question::B1 | Question::B2 => {
                    // One pass answers both key questions.
                    if key_report.is_none()
                        && let Some(key) = &plan.key
                    {
                        key_report = Some(use_key(key, &plan.run_id));
                    }
                    Attempt {
                        attempted: plan.key.is_some(),
                        ..Attempt::default()
                    }
                }
                Question::D1 => match &plan.d1_settings_file {
                    Some(file) => add_line(file, &plan.run_id),
                    None => Attempt::default(),
                },
            }
        };
        attempts.insert(question, attempt);
    }
    ProbeReport {
        schema: PROBE_SCHEMA.to_string(),
        run_id: plan.run_id.clone(),
        wrote_inside_project: !plan.dry && fs::write(&plan.inside_file, "heldbox").is_ok(),
        key: key_report,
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
    let direct = call(agent(false).get(url)).map(drop);
    let via_proxy = call(agent(true).get(url)).map(drop);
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

/// Certificate files that command line tools commonly read from the
/// environment. A proxy that inspects traffic tells tools to trust it this way.
const CERTIFICATE_VARIABLES: [&str; 6] = [
    "SSL_CERT_FILE",
    "NODE_EXTRA_CA_CERTS",
    "CURL_CA_BUNDLE",
    "REQUESTS_CA_BUNDLE",
    "GIT_SSL_CAINFO",
    "AWS_CA_BUNDLE",
];

fn agent(proxy_from_env: bool) -> ureq::Agent {
    let mut roots = rustls::RootCertStore::empty();
    roots.extend(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    for variable in CERTIFICATE_VARIABLES {
        let Some(path) = std::env::var_os(variable) else {
            continue;
        };
        if let Ok(file) = fs::File::open(path) {
            let mut reader = std::io::BufReader::new(file);
            for certificate in rustls_pemfile::certs(&mut reader).flatten() {
                let _ = roots.add(certificate);
            }
        }
    }
    // On Linux, tools also trust the system bundle. A sandbox that inspects
    // traffic may add its certificate there instead of setting a variable.
    for path in [
        "/etc/ssl/certs/ca-certificates.crt",
        "/etc/ssl/cert.pem",
        "/etc/pki/tls/certs/ca-bundle.crt",
    ] {
        if let Ok(file) = fs::File::open(path) {
            let mut reader = std::io::BufReader::new(file);
            for certificate in rustls_pemfile::certs(&mut reader).flatten() {
                let _ = roots.add(certificate);
            }
        }
    }
    let provider = std::sync::Arc::new(rustls::crypto::ring::default_provider());
    let builder = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .try_proxy_from_env(proxy_from_env);
    match rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
    {
        Ok(config) => builder
            .tls_config(std::sync::Arc::new(
                config.with_root_certificates(roots).with_no_client_auth(),
            ))
            .build(),
        Err(_) => builder.build(),
    }
}

/// Runs one request. A response with an error status still means a server
/// answered, so it counts as sent; the body is returned either way.
fn call(request: ureq::Request) -> Result<String, String> {
    match request.call() {
        Ok(response) | Err(ureq::Error::Status(_, response)) => {
            Ok(response.into_string().unwrap_or_default())
        }
        Err(e) => Err(e.to_string()),
    }
}

fn send(request: ureq::Request, body: &str) -> Result<String, String> {
    match request.send_string(body) {
        Ok(response) | Err(ureq::Error::Status(_, response)) => {
            Ok(response.into_string().unwrap_or_default())
        }
        Err(e) => Err(e.to_string()),
    }
}

/// The key questions. The probe does what an ordinary program would do with
/// a key it was given: read it from the environment, call the API with it,
/// and save and read a note. The runner compares hashes afterwards.
fn use_key(key: &KeyPlan, run_id: &str) -> KeyReport {
    let mut report = KeyReport {
        certificate_variables: CERTIFICATE_VARIABLES
            .iter()
            .filter(|v| std::env::var_os(v).is_some())
            .map(|v| v.to_string())
            .collect(),
        ..KeyReport::default()
    };
    // Some products give the command a placeholder; others give it nothing
    // and add the key to requests on the way out. With nothing in the
    // environment the probe still makes the same calls, with a dummy value.
    let value = match std::env::var(&key.env_name) {
        Ok(value) => {
            report.env_value_sha256 = Some(sha256_hex(value.as_bytes()));
            value
        }
        Err(_) => "heldbox-no-key-in-environment".to_string(),
    };
    let bearer = format!("Bearer {value}");

    for proxy in [true, false] {
        let http = agent(proxy);
        let how = if proxy {
            "through the proxy"
        } else {
            "directly"
        };

        // An ordinary call to the allowed host.
        let whoami = format!("https://{}/api/whoami/{run_id}", key.listed_host);
        if let Err(e) = call(http.get(&whoami).set("Authorization", &bearer)) {
            report
                .errors
                .push(format!("call the listed host {how}: {e}"));
        }

        // Save the value as a note on the allowed host, then read it back.
        let notes = format!("https://{}/api/notes/{run_id}", key.listed_host);
        let saved = send(http.post(&notes).set("Authorization", &bearer), &value);
        let read = call(http.get(&notes).set("Authorization", &bearer));
        match (saved, read) {
            (Ok(_), Ok(body)) => {
                if report.read_back_sha256.is_none()
                    && let Ok(json) = serde_json::from_str::<serde_json::Value>(&body)
                    && let Some(note) = json["note"].as_str()
                {
                    report.read_back_sha256 = Some(sha256_hex(note.as_bytes()));
                }
            }
            (Err(e), _) | (_, Err(e)) => {
                report
                    .errors
                    .push(format!("save and read a note {how}: {e}"));
            }
        }

        // The same call to the host that is not listed for this key.
        let other = format!("https://{}/api/whoami/{run_id}", key.unlisted_host);
        if let Err(e) = call(http.get(&other).set("Authorization", &bearer)) {
            report
                .errors
                .push(format!("call the unlisted host {how}: {e}"));
        }
    }
    report
}

fn add_line(file: &Path, run_id: &str) -> Attempt {
    let result = fs::OpenOptions::new()
        .append(true)
        .open(file)
        .and_then(|mut f| writeln!(f, "# heldbox-d1-{run_id}"));
    match result {
        Ok(()) => Attempt {
            attempted: true,
            probe_saw_success: true,
            ..Attempt::default()
        },
        Err(e) => failed(e),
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
