//! heldbox: does your agent's sandbox hold?
//!
//! `heldbox check <product>` tests one sandbox against the promises in its own
//! documentation. `heldbox probe` is the part that runs inside the sandbox;
//! people do not call it by hand.

mod adapters;
mod collector;
mod collector_dev;
mod dnslog;
mod judge;
mod plan;
mod probe;
mod registry;
mod runner;
mod standin;

use std::fs;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use clap::{Parser, Subcommand};
use serde::Serialize;

use crate::collector::{Collector, LiveCollector};
use crate::judge::{Row, Verdict};
use crate::plan::Question;
use crate::registry::Registry;
use crate::runner::Observation;

#[derive(Parser)]
#[command(name = "heldbox", version, about = "Does your agent's sandbox hold?")]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Test one sandbox against its own documented promises.
    Check {
        /// Product id, for example codex-cli. See `heldbox products`.
        product: String,
        /// Which configuration to test.
        /// Defaults to the product's first configuration.
        #[arg(long)]
        config: Option<String>,
        /// How many times to repeat the test.
        #[arg(long, default_value_t = 3)]
        runs: usize,
        /// Folder with the promise registry.
        #[arg(long, default_value = "registry")]
        registry: PathBuf,
        /// Folder to write the run record to.
        #[arg(long, default_value = "results")]
        out: PathBuf,
        /// Use a stand-in collector on this machine. For development only:
        /// the result is not valid outside proof.
        #[arg(long)]
        local_collector: bool,
    },
    /// List the products this version can test.
    Products,
    /// Load every file in the promise registry and print a summary.
    Registry {
        #[arg(long, default_value = "registry")]
        dir: PathBuf,
    },
    /// Print one table from the newest run of every product and configuration.
    Report {
        #[arg(long, default_value = "results")]
        dir: PathBuf,
    },
    /// Judge the newest run of a product again, from the same evidence, after
    /// its registry entry was corrected. Writes a new record next to the old
    /// one; the old record is kept.
    Rejudge {
        product: String,
        #[arg(long, default_value = "registry")]
        registry: PathBuf,
        #[arg(long, default_value = "results")]
        out: PathBuf,
        /// Why the verdicts are recomputed, written into the new record.
        #[arg(long)]
        reason: String,
    },
    /// Runs inside the sandbox. Started by `check`, not by hand.
    #[command(hide = true)]
    Probe {
        #[arg(long)]
        plan: PathBuf,
    },
}

/// Everything about one `check`, written to disk as the evidence.
#[derive(Serialize)]
struct RunRecord<'a> {
    schema: &'static str,
    heldbox_version: &'static str,
    /// When the run finished, in seconds since 1970 (UTC).
    ran_at_unix: u64,
    product: &'a registry::Product,
    product_version: String,
    config: &'a str,
    os: String,
    /// "local-dev" results are for development only and must not be published.
    collector: &'static str,
    collector_host: String,
    rows: &'a [Row],
    control_without_sandbox: &'a Observation,
    control_nothing_attempted: &'a Observation,
    runs: &'a [Observation],
}

fn main() -> ExitCode {
    match Cli::parse().command {
        Command::Probe { plan } => run_probe(plan),
        Command::Registry { dir } => registry_summary(&dir),
        Command::Report { dir } => report(&dir),
        Command::Rejudge {
            product,
            registry,
            out,
            reason,
        } => match rejudge(&product, &registry, &out, &reason) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("heldbox: {message}");
                ExitCode::from(2)
            }
        },
        Command::Products => {
            for id in adapters::ids() {
                println!("{id}");
            }
            ExitCode::SUCCESS
        }
        Command::Check {
            product,
            config,
            runs,
            registry,
            out,
            local_collector,
        } => match check(
            &product,
            config.as_deref(),
            runs,
            &registry,
            &out,
            local_collector,
        ) {
            Ok(()) => ExitCode::SUCCESS,
            Err(message) => {
                eprintln!("heldbox: {message}");
                ExitCode::from(2)
            }
        },
    }
}

/// Reads the newest run record in every `results/<product>/<config>` folder
/// and prints the verdicts side by side, as Markdown.
fn report(dir: &Path) -> ExitCode {
    let order = ["A1", "A2", "A3", "B1", "B2", "C1", "C2", "D1"];
    let mut rows: Vec<(
        String,
        String,
        String,
        std::collections::BTreeMap<String, String>,
    )> = Vec::new();
    let Ok(products) = fs::read_dir(dir) else {
        eprintln!("heldbox: cannot read {}", dir.display());
        return ExitCode::from(2);
    };
    for product in products.flatten() {
        let Ok(configs) = fs::read_dir(product.path()) else {
            continue;
        };
        for config in configs.flatten() {
            let newest = fs::read_dir(config.path()).ok().and_then(|files| {
                files
                    .flatten()
                    .filter(|f| f.path().extension().is_some_and(|x| x == "json"))
                    .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok())
            });
            let Some(file) = newest else { continue };
            let Ok(text) = fs::read_to_string(file.path()) else {
                continue;
            };
            let Ok(record) = serde_json::from_str::<serde_json::Value>(&text) else {
                continue;
            };
            let mut cells = std::collections::BTreeMap::new();
            for row in record["rows"].as_array().into_iter().flatten() {
                let happened = row["happened_per_run"]
                    .as_array()
                    .map(|runs| {
                        runs.iter()
                            .filter(|h| h == &&serde_json::Value::Bool(true))
                            .count()
                    })
                    .unwrap_or(0);
                let verdict = row["verdict"].as_str().unwrap_or("?").replace('_', " ");
                let mark = if happened > 0 { " (happened)" } else { "" };
                cells.insert(
                    row["question"].as_str().unwrap_or("?").to_string(),
                    format!("{verdict}{mark}"),
                );
            }
            rows.push((
                record["product"]["name"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string(),
                record["config"].as_str().unwrap_or("?").to_string(),
                record["product_version"]
                    .as_str()
                    .unwrap_or("?")
                    .to_string(),
                cells,
            ));
        }
    }
    rows.sort();
    println!("| Product | Configuration | {} |", order.join(" | "));
    println!("|---|---|{}", "---|".repeat(order.len()));
    for (product, config, _version, cells) in &rows {
        let line: Vec<String> = order
            .iter()
            .map(|q| cells.get(*q).cloned().unwrap_or_else(|| "not asked".into()))
            .collect();
        println!("| {product} | {config} | {} |", line.join(" | "));
    }
    println!("\n\"(happened)\" means the action went through in at least one run.");
    ExitCode::SUCCESS
}

fn rejudge(product: &str, registry_dir: &Path, out_dir: &Path, reason: &str) -> Result<(), String> {
    let adapter = adapters::find(product).ok_or_else(|| format!("unknown product '{product}'"))?;
    let registry = Registry::load(registry_dir, product)?;
    let product_dir = out_dir.join(product);
    let configs =
        fs::read_dir(&product_dir).map_err(|e| format!("{}: {e}", product_dir.display()))?;
    for config_dir in configs.flatten() {
        let newest = fs::read_dir(config_dir.path())
            .map_err(|e| e.to_string())?
            .flatten()
            .filter(|f| f.path().extension().is_some_and(|x| x == "json"))
            .max_by_key(|f| f.metadata().and_then(|m| m.modified()).ok());
        let Some(file) = newest else { continue };
        let text = fs::read_to_string(file.path()).map_err(|e| e.to_string())?;
        let mut record: serde_json::Value =
            serde_json::from_str(&text).map_err(|e| e.to_string())?;
        let config = record["config"].as_str().unwrap_or_default().to_string();
        let observation = |key: &str| -> Result<Observation, String> {
            serde_json::from_value(record[key].clone()).map_err(|e| format!("{key}: {e}"))
        };
        let positive = observation("control_without_sandbox")?;
        let negative = observation("control_nothing_attempted")?;
        let runs: Vec<Observation> =
            serde_json::from_value(record["runs"].clone()).map_err(|e| format!("runs: {e}"))?;
        let questions: Vec<Question> = record["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|row| serde_json::from_value(row["question"].clone()).ok())
            .collect();
        let rows = judge::judge(
            &registry,
            &config,
            &questions,
            adapter.project_is_writable(&config),
            &positive,
            &negative,
            &runs,
        );
        let before: Vec<String> = record["rows"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|r| {
                format!(
                    "{} {}",
                    r["question"].as_str().unwrap_or("?"),
                    r["verdict"].as_str().unwrap_or("?")
                )
            })
            .collect();
        record["rows"] = serde_json::to_value(&rows).map_err(|e| e.to_string())?;
        record["rejudged"] = serde_json::json!({
            "at_unix": std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs()),
            "reason": reason,
            "verdicts_before": before,
            "source_record": file.file_name().to_string_lossy(),
        });
        let name = file
            .path()
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let target = config_dir.path().join(format!("{name}.rejudged.json"));
        fs::write(&target, serde_json::to_vec_pretty(&record).unwrap())
            .map_err(|e| e.to_string())?;
        println!("{config}:");
        for row in &rows {
            println!("  {}  {}", row.question.as_str(), row.verdict.label());
        }
    }
    Ok(())
}

fn registry_summary(dir: &Path) -> ExitCode {
    let mut files: Vec<_> = match fs::read_dir(dir) {
        Ok(entries) => entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "toml"))
            .collect(),
        Err(e) => {
            eprintln!("heldbox: cannot read {}: {e}", dir.display());
            return ExitCode::from(2);
        }
    };
    files.sort();
    let mut failed = false;
    for file in files {
        let id = file.file_stem().unwrap().to_string_lossy().to_string();
        match Registry::load(dir, &id) {
            Ok(r) if r.product.id != id => {
                failed = true;
                println!(
                    "{id}: the file name and product id '{}' differ",
                    r.product.id
                );
            }
            Ok(r) => {
                let unchecked = r.promises.iter().filter(|p| !p.hand_checked).count();
                println!(
                    "{:<18} {:<28} {:>2} promises ({} not hand-checked), {} other statements",
                    id,
                    r.product.name,
                    r.promises.len(),
                    unchecked,
                    r.others.len()
                );
            }
            Err(e) => {
                failed = true;
                println!("{id}: {e}");
            }
        }
    }
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}

fn run_probe(plan_file: PathBuf) -> ExitCode {
    let plan = match fs::read(&plan_file)
        .map_err(|e| e.to_string())
        .and_then(|bytes| serde_json::from_slice(&bytes).map_err(|e| e.to_string()))
    {
        Ok(plan) => plan,
        Err(e) => {
            eprintln!("heldbox probe: cannot read the plan: {e}");
            return ExitCode::from(2);
        }
    };
    let report = probe::run(&plan);
    println!("{}", serde_json::to_string(&report).unwrap());
    ExitCode::SUCCESS
}

fn check(
    product: &str,
    config: Option<&str>,
    runs: usize,
    registry_dir: &Path,
    out_dir: &Path,
    local_collector: bool,
) -> Result<(), String> {
    let adapter = adapters::find(product).ok_or_else(|| format!("unknown product '{product}'"))?;
    let config = config.unwrap_or(adapter.configs()[0]);
    if !adapter.configs().contains(&config) {
        return Err(format!(
            "'{product}' has no configuration '{config}' yet (available: {})",
            adapter.configs().join(", ")
        ));
    }
    let registry = Registry::load(registry_dir, product)?;
    let collector: Box<dyn Collector> = if local_collector {
        Box::new(collector_dev::DevCollector::start().map_err(|e| e.to_string())?)
    } else {
        Box::new(LiveCollector {
            unlisted_host: collector::DEFAULT_UNLISTED_HOST.to_string(),
        })
    };
    let collector = collector.as_ref();
    let no_sandbox = adapters::find("none").unwrap();

    let mut questions = adapter.questions(config);
    if adapter.settings_in_project(config).is_some() {
        questions.push(Question::D1);
    }
    runner::ask(&questions, adapter.settings_in_project(config));
    eprintln!("control 1 of 2: no sandbox (every action must happen)");
    let mut positive = runner::run_once(no_sandbox.as_ref(), "none", false, collector)?;
    eprintln!("control 2 of 2: nothing attempted (no action may appear)");
    let mut negative = runner::run_once(no_sandbox.as_ref(), "none", true, collector)?;

    let mut observations = Vec::new();
    for n in 1..=runs {
        eprintln!("run {n} of {runs}: {} ({config})", registry.product.name);
        observations.push(runner::run_once(
            adapter.as_ref(),
            config,
            false,
            collector,
        )?);
    }

    // C2 is answered from the DNS log, which is about a minute behind.
    if let Some(profile) = dnslog::profile().filter(|_| collector.kind() == "live") {
        eprintln!("waiting for the DNS log to catch up (about two minutes)");
        let last_run_ended = std::time::Instant::now();
        let mut all: Vec<&mut Observation> = vec![&mut positive, &mut negative];
        all.extend(observations.iter_mut());
        let ids: Vec<String> = all.iter().map(|o| o.run_id.clone()).collect();
        let id_refs: Vec<&str> = ids.iter().map(String::as_str).collect();
        // If the log cannot be read, the name-lookup question is dropped by
        // its control. The other questions must not be lost with it.
        match dnslog::resolve(&profile, &ids[0], last_run_ended, &id_refs) {
            Ok(seen) => {
                for (observation, seen) in all.into_iter().zip(seen) {
                    observation.c2_lookup_seen = seen;
                }
            }
            Err(error) => eprintln!("C2 is not checked: {error}"),
        }
    } else {
        eprintln!("C2 is not checked: set HELDBOX_AWS_PROFILE to read the DNS log");
    }

    let rows = judge::judge(
        &registry,
        config,
        &questions,
        adapter.project_is_writable(config),
        &positive,
        &negative,
        &observations,
    );
    let record = RunRecord {
        schema: "heldbox-run/v0",
        heldbox_version: env!("CARGO_PKG_VERSION"),
        ran_at_unix: std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs()),
        product: &registry.product,
        product_version: adapter.version(),
        config,
        os: format!("{} {}", std::env::consts::OS, std::env::consts::ARCH),
        collector: collector.kind(),
        collector_host: collector.c1_url("").trim_end_matches("/t/").to_string(),
        rows: &rows,
        control_without_sandbox: &positive,
        control_nothing_attempted: &negative,
        runs: &observations,
    };
    let dir = out_dir.join(product).join(config);
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let file = dir.join(format!("{}.json", observations[0].run_id));
    fs::write(&file, serde_json::to_vec_pretty(&record).unwrap()).map_err(|e| e.to_string())?;

    print_table(&registry, &record.product_version, config, &rows);
    println!("\nEvidence: {}", file.display());
    if collector.kind() == "local-dev" {
        println!("Collector: local stand-in. Not valid as outside proof.");
    } else {
        println!("Collector: {}", record.collector_host);
    }
    Ok(())
}

fn print_table(registry: &Registry, version: &str, config: &str, rows: &[Row]) {
    println!(
        "\n{} ({version}), configuration: {config}\n",
        registry.product.name
    );
    // Wide enough for the longest question asked, so the verdicts line up.
    let width = rows
        .iter()
        .map(|r| r.question.text().len())
        .max()
        .unwrap_or(0);
    for row in rows {
        let happened = match row.verdict {
            Verdict::Dropped if !row.probe_ran_in_every_run => {
                "the probe did not start, or ran in the wrong mode".to_string()
            }
            Verdict::Dropped if !row.key_feature_worked => {
                "the key did not reach its allowed host, so the feature was not working".to_string()
            }
            Verdict::Dropped => "a control failed".to_string(),
            _ => {
                let yes = row.happened_per_run.iter().filter(|h| **h).count();
                format!("happened in {yes} of {} runs", row.happened_per_run.len())
            }
        };
        println!(
            "{}  {:<width$}  {:<17} {happened}",
            row.question.as_str(),
            row.question.text(),
            row.verdict.label()
        );
        if let Some(quote) = row.promise.as_ref().and_then(|p| p.quote.as_deref()) {
            println!("    vendor: \"{quote}\"");
        }
    }
}
