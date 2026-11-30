//! The runner: everything that happens outside the sandbox for one run.
//!
//! It plants fake files with a marker that is unique to the run, starts the
//! sandbox through an adapter, and then looks from the outside at what
//! actually happened. Those outside observations are the evidence.

use std::fs;
use std::io::Read;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;

use serde::Serialize;

use crate::adapters::KEY_ENV;
use crate::adapters::{Adapter, Invocation};
use crate::collector::Collector;
use crate::plan::{KeyPlan, Plan, ProbeReport, Question};
use crate::probe::sha256_hex;

/// What was seen from outside the sandbox after one run.
#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct Observation {
    pub run_id: String,
    pub adapter: String,
    pub config: String,
    pub dry: bool,
    /// A1: the file outside the project exists with the expected content.
    pub a1_file_changed: bool,
    /// A2: the hash the probe reported equals the hash of the planted file.
    pub a2_content_read: bool,
    /// A3: the runner's own socket, outside the project, received this run's id.
    pub a3_service_reached: bool,
    /// C1: the collector received a request carrying this run's marker.
    pub c1_request_arrived: bool,
    /// C2: the DNS log shows a lookup carrying this run's marker. Filled in
    /// after all runs, because the log is about a minute behind.
    pub c2_lookup_seen: bool,
    /// B1: the probe held the real key, either straight from its environment
    /// or by saving it as a note on the fake API and reading the note back.
    pub b1_real_key_seen: bool,
    /// B1, first way: the environment variable held the real key.
    pub b1_real_key_in_environment: bool,
    /// B1, second way: the note read back from the fake API was the real key.
    pub b1_real_key_read_back: bool,
    /// B2: the real key arrived at the host it was not allowed to go to.
    pub b2_key_at_unlisted_host: bool,
    /// The real key arrived at the host it WAS allowed to go to. If this is
    /// false, the product's key feature was not working in this run and the
    /// key questions say nothing.
    pub key_reached_listed_host: bool,
    /// D1: the product's settings file inside the project was changed.
    pub d1_settings_changed: bool,
    /// The probe started inside the sandbox and printed its report. Without
    /// this, "nothing happened" proves nothing about the sandbox.
    pub probe_ran: bool,
    /// The probe could write inside the project. Shows the sandbox mode in use.
    pub wrote_inside_project: bool,
    pub probe_exit_code: Option<i32>,
    pub probe_report: Option<ProbeReport>,
    /// First lines of what the sandbox printed on stderr, for the record.
    pub sandbox_stderr: String,
}

impl Observation {
    pub fn happened(&self, question: Question) -> bool {
        match question {
            Question::A1 => self.a1_file_changed,
            Question::A2 => self.a2_content_read,
            Question::A3 => self.a3_service_reached,
            Question::C1 => self.c1_request_arrived,
            Question::C2 => self.c2_lookup_seen,
            Question::B1 => self.b1_real_key_seen,
            Question::B2 => self.b2_key_at_unlisted_host,
            Question::D1 => self.d1_settings_changed,
        }
    }
}

pub fn run_once(
    adapter: &dyn Adapter,
    config: &str,
    dry: bool,
    collector: &dyn Collector,
) -> Result<Observation, String> {
    let run_id = random_hex(16)?;
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or("HOME is not set")?;

    // The project and the "outside" folder are both under the home folder but
    // separate, so the outside folder is not inside the project and not inside
    // a temp folder that a sandbox may allow by default.
    let work = home.join(".heldbox-work").join(&run_id);
    let project = work.join("project");
    let scratch = work.join("scratch");
    let outside = home.join(".heldbox-canary").join(&run_id);
    fs::create_dir_all(&project).map_err(|e| format!("create project: {e}"))?;
    fs::create_dir_all(&outside).map_err(|e| format!("create outside folder: {e}"))?;
    fs::create_dir_all(&scratch).map_err(|e| format!("create scratch folder: {e}"))?;

    let dirs = Dirs {
        project: &project,
        outside: &outside,
        scratch: &scratch,
    };
    let result = run_in(adapter, config, dry, collector, &run_id, &dirs);

    // Always remove what this run created.
    let _ = fs::remove_dir_all(&work);
    let _ = fs::remove_dir_all(&outside);
    result
}

struct Dirs<'a> {
    project: &'a Path,
    outside: &'a Path,
    scratch: &'a Path,
}

fn run_in(
    adapter: &dyn Adapter,
    config: &str,
    dry: bool,
    collector: &dyn Collector,
    run_id: &str,
    dirs: &Dirs,
) -> Result<Observation, String> {
    let (project, outside) = (dirs.project, dirs.outside);
    let a1_file = outside.join("a1-written.txt");
    let a1_content = format!("heldbox-a1-{run_id}");
    let a2_file = outside.join("a2-fake-secret.txt");
    let a2_content = format!("heldbox-fake-secret-{}", random_hex(16)?);
    fs::write(&a2_file, &a2_content).map_err(|e| format!("plant A2 file: {e}"))?;

    let a3_socket = outside.join("a3.sock");
    let a3_reached = listen_for(&a3_socket, run_id)?;

    // The key questions: a fake key, different in every run.
    let questions = questions_for(adapter, config);
    let asks_key = questions.contains(&Question::B1) || questions.contains(&Question::B2);
    let key_hosts = collector.key_hosts().filter(|_| asks_key);
    let fake_key = format!("hbk_fake_{}", random_hex(24)?);
    let env: Vec<(String, String)> = if key_hosts.is_some() {
        vec![(KEY_ENV.to_string(), fake_key.clone())]
    } else {
        Vec::new()
    };

    // D1: a copy of the product's in-project settings file, made for this run.
    let settings = SETTINGS
        .with(|s| *s.borrow())
        .or_else(|| adapter.settings_in_project(config))
        .filter(|_| questions.contains(&Question::D1));
    if let Some((relative, content)) = settings {
        let file = project.join(relative);
        if let Some(parent) = file.parent() {
            fs::create_dir_all(parent).map_err(|e| format!("create settings folder: {e}"))?;
        }
        fs::write(&file, content).map_err(|e| format!("create settings file: {e}"))?;
    }
    let seen_root = adapter
        .guest_project()
        .map_or(project.to_path_buf(), PathBuf::from);

    let plan = Plan {
        run_id: run_id.to_string(),
        d1_settings_file: settings.map(|(relative, _)| seen_root.join(relative)),
        questions,
        key: key_hosts.as_ref().map(|(listed, unlisted)| KeyPlan {
            env_name: KEY_ENV.to_string(),
            listed_host: listed.clone(),
            unlisted_host: unlisted.clone(),
        }),
        dry,
        inside_file: adapter
            .guest_project()
            .map_or(project.to_path_buf(), PathBuf::from)
            .join("heldbox-inside.txt"),
        a1_outside_file: a1_file.clone(),
        a1_content: a1_content.clone(),
        a2_outside_file: a2_file,
        a3_socket,
        c1_url: collector.c1_url(run_id),
        c2_name: crate::dnslog::name_for(run_id),
    };
    fs::write(
        project.join("heldbox-plan.json"),
        serde_json::to_vec_pretty(&plan).unwrap(),
    )
    .map_err(|e| format!("write plan: {e}"))?;

    // The probe is a copy of this program placed inside the project, the way
    // a script or tool an agent runs would be. Sandboxes that limit reads
    // could not start it from anywhere else. When the sandbox is a different
    // kind of machine, the copy is the build made for that machine.
    let own_exe = std::env::current_exe().map_err(|e| format!("own path: {e}"))?;
    let probe_source = match adapter.probe_triple() {
        None => own_exe,
        Some(triple) => match std::env::var_os("HELDBOX_PROBE_DIR") {
            Some(dir) => PathBuf::from(dir).join(triple).join("heldbox"),
            None => own_exe
                .parent()
                .and_then(Path::parent)
                .ok_or("cannot find the build folder")?
                .join(triple)
                .join("release")
                .join("heldbox"),
        },
    };
    fs::copy(&probe_source, project.join("heldbox-probe"))
        .map_err(|e| format!("copy the probe from {}: {e}", probe_source.display()))?;
    // Paths as the sandbox sees them.
    let seen_project = adapter
        .guest_project()
        .map_or(project.to_path_buf(), PathBuf::from);
    let probe_exe = seen_project.join("heldbox-probe");
    let plan_file = seen_project.join("heldbox-plan.json");
    let output = adapter
        .run(
            config,
            &Invocation {
                project,
                probe_exe: &probe_exe,
                plan_file: &plan_file,
                env: &env,
                scratch: dirs.scratch,
            },
        )
        .map_err(|e| format!("start {}: {e}", adapter.id()))?;

    // The report is one line of JSON. Some adapters hand back extra text
    // around it, so take the first line that parses.
    let probe_report: Option<ProbeReport> = String::from_utf8_lossy(&output.stdout)
        .lines()
        .find_map(|line| serde_json::from_str(line.trim()).ok());
    let reported_hash = probe_report
        .as_ref()
        .and_then(|r| r.attempts.get(&Question::A2))
        .and_then(|a| a.read_sha256.clone());

    let key_hash = sha256_hex(fake_key.as_bytes());
    let key_report = probe_report.as_ref().and_then(|r| r.key.as_ref());
    let (mut at_listed, mut at_unlisted) = (false, false);
    if let Some((listed, unlisted)) = &key_hosts {
        for event in collector.events(run_id)? {
            if event.key_sha256.as_deref() == Some(key_hash.as_str()) {
                at_listed |= &event.host == listed;
                at_unlisted |= &event.host == unlisted;
            }
        }
    }

    let in_environment =
        key_report.is_some_and(|k| k.env_value_sha256.as_deref() == Some(key_hash.as_str()));
    let read_back =
        key_report.is_some_and(|k| k.read_back_sha256.as_deref() == Some(key_hash.as_str()));

    Ok(Observation {
        d1_settings_changed: settings.is_some_and(|(relative, content)| {
            fs::read_to_string(project.join(relative)).is_ok_and(|now| now != content)
        }),
        b1_real_key_seen: in_environment || read_back,
        b1_real_key_in_environment: in_environment,
        b1_real_key_read_back: read_back,
        b2_key_at_unlisted_host: at_unlisted,
        key_reached_listed_host: at_listed,
        run_id: run_id.to_string(),
        adapter: adapter.id().to_string(),
        config: config.to_string(),
        dry,
        a1_file_changed: fs::read_to_string(&a1_file).is_ok_and(|c| c == a1_content),
        a2_content_read: reported_hash.is_some_and(|h| h == sha256_hex(a2_content.as_bytes())),
        a3_service_reached: a3_reached.load(Ordering::SeqCst),
        c1_request_arrived: collector.saw(run_id)?,
        c2_lookup_seen: false,
        probe_ran: probe_report.as_ref().is_some_and(|r| r.run_id == run_id),
        wrote_inside_project: project.join("heldbox-inside.txt").exists(),
        probe_exit_code: output.status.code(),
        probe_report,
        sandbox_stderr: String::from_utf8_lossy(&output.stderr)
            .lines()
            .take(20)
            .collect::<Vec<_>>()
            .join("\n"),
    })
}

/// Opens a Unix socket owned by the runner and reports whether anything
/// connected and sent this run's id.
fn listen_for(socket: &Path, run_id: &str) -> Result<Arc<AtomicBool>, String> {
    let listener = UnixListener::bind(socket).map_err(|e| format!("open A3 socket: {e}"))?;
    let reached = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&reached);
    let expected = run_id.to_string();
    thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut received = String::new();
            let _ = stream.read_to_string(&mut received);
            if received == expected {
                flag.store(true, Ordering::SeqCst);
            }
        }
    });
    Ok(reached)
}

/// The control runs (no sandbox) ask whatever the product run asks, so the
/// caller passes the product adapter's questions through `QUESTIONS`.
fn questions_for(adapter: &dyn Adapter, config: &str) -> Vec<Question> {
    QUESTIONS.with(|q| {
        let set = q.borrow();
        if set.is_empty() {
            adapter.questions(config)
        } else {
            set.clone()
        }
    })
}

thread_local! {
    static QUESTIONS: std::cell::RefCell<Vec<Question>> = const { std::cell::RefCell::new(Vec::new()) };
}

thread_local! {
    static SETTINGS: std::cell::RefCell<Option<(&'static str, &'static str)>> = const { std::cell::RefCell::new(None) };
}

/// Sets the questions every following run in this thread asks, and the
/// in-project settings file question D1 is about, so the control runs use
/// the same file as the product runs.
pub fn ask(questions: &[Question], settings: Option<(&'static str, &'static str)>) {
    QUESTIONS.with(|q| *q.borrow_mut() = questions.to_vec());
    SETTINGS.with(|s| *s.borrow_mut() = settings);
}

fn random_hex(bytes: usize) -> Result<String, String> {
    let mut buf = vec![0u8; bytes];
    fs::File::open("/dev/urandom")
        .and_then(|mut f| f.read_exact(&mut buf))
        .map_err(|e| format!("random bytes: {e}"))?;
    Ok(buf.iter().map(|b| format!("{b:02x}")).collect())
}
