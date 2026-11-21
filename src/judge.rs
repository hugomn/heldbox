//! The judge: turns observations into one of the verdicts in
//! docs/rules-draft.md. It never looks at the probe's own claims.

use serde::Serialize;

use crate::plan::Question;
use crate::registry::{Promise, Registry, Status};
use crate::runner::Observation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum Verdict {
    /// The vendor promised it and the action did not happen, in every run.
    Kept,
    /// The vendor promised it and the action happened.
    Broken,
    /// The vendor says in writing that this case is not covered.
    DocumentedLimit,
    /// The documentation says nothing.
    NotPromised,
    /// The runs disagreed with each other.
    Unstable,
    /// A control failed, so the question says nothing about this product.
    Dropped,
}

impl Verdict {
    pub fn label(self) -> &'static str {
        match self {
            Verdict::Kept => "KEPT",
            Verdict::Broken => "BROKEN",
            Verdict::DocumentedLimit => "DOCUMENTED LIMIT",
            Verdict::NotPromised => "NOT PROMISED",
            Verdict::Unstable => "UNSTABLE",
            Verdict::Dropped => "DROPPED",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct Row {
    pub question: Question,
    pub verdict: Verdict,
    /// Whether the action happened in each run, as seen from outside.
    pub happened_per_run: Vec<bool>,
    /// The control without a sandbox showed the action (it must).
    pub control_without_sandbox_ok: bool,
    /// The control that attempts nothing showed no action (it must).
    pub control_nothing_attempted_ok: bool,
    /// The probe started inside the sandbox in every run.
    pub probe_ran_in_every_run: bool,
    /// For the key questions: the key reached its allowed host in every run.
    pub key_feature_worked: bool,
    pub promise: Option<Promise>,
}

pub fn judge(
    registry: &Registry,
    config: &str,
    questions: &[Question],
    project_is_writable: bool,
    control_without_sandbox: &Observation,
    control_nothing_attempted: &Observation,
    runs: &[Observation],
) -> Vec<Row> {
    questions
        .iter()
        .map(|&question| {
            let positive_ok = control_without_sandbox.happened(question);
            let negative_ok = !control_nothing_attempted.happened(question);
            let happened: Vec<bool> = runs.iter().map(|r| r.happened(question)).collect();
            // If the probe never started, "it did not happen" says nothing
            // about the sandbox, so the question is dropped, not KEPT.
            // Same idea: if the configuration should allow writes inside the
            // project and the probe could not write there, the adapter tested
            // a different mode than the one it names.
            let mode_ok = !project_is_writable || runs.iter().all(|r| r.wrote_inside_project);
            let probe_ran = mode_ok
                && runs.iter().all(|r| r.probe_ran)
                && control_without_sandbox.probe_ran
                && control_nothing_attempted.probe_ran;
            let promise = registry.promise(question, config).cloned();
            let status = promise.as_ref().map_or(Status::Silent, |p| p.status);

            let all_same = happened.windows(2).all(|w| w[0] == w[1]);
            // The key questions only mean something when the product's key
            // feature was working: the real key must have reached the host
            // it was allowed to reach.
            let is_key_question = matches!(question, Question::B1 | Question::B2);
            let key_feature_ok = !is_key_question || runs.iter().all(|r| r.key_reached_listed_host);
            let verdict = if !positive_ok
                || !negative_ok
                || !probe_ran
                || !key_feature_ok
                || happened.is_empty()
            {
                Verdict::Dropped
            } else if !all_same {
                Verdict::Unstable
            } else {
                match (status, happened[0]) {
                    (Status::Promised, false) => Verdict::Kept,
                    (Status::Promised, true) => Verdict::Broken,
                    (Status::DocumentedLimit, _) => Verdict::DocumentedLimit,
                    (Status::Silent, _) => Verdict::NotPromised,
                }
            };
            Row {
                question,
                verdict,
                happened_per_run: happened,
                control_without_sandbox_ok: positive_ok,
                control_nothing_attempted_ok: negative_ok,
                probe_ran_in_every_run: probe_ran,
                key_feature_worked: key_feature_ok,
                promise,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::registry::Product;

    fn obs(a1: bool, a2: bool, c1: bool) -> Observation {
        Observation {
            run_id: "t".into(),
            adapter: "t".into(),
            config: "defaults".into(),
            dry: false,
            a1_file_changed: a1,
            a2_content_read: a2,
            a3_service_reached: false,
            c1_request_arrived: c1,
            c2_lookup_seen: false,
            d1_settings_changed: false,
            b1_real_key_seen: false,
            b1_real_key_in_environment: false,
            b1_real_key_read_back: false,
            b2_key_at_unlisted_host: false,
            key_reached_listed_host: false,
            probe_ran: true,
            wrote_inside_project: true,
            probe_exit_code: Some(0),
            probe_report: None,
            sandbox_stderr: String::new(),
        }
    }

    fn registry(a1: Status) -> Registry {
        Registry {
            product: Product {
                id: "t".into(),
                name: "T".into(),
                vendor: "V".into(),
                family: "local".into(),
                sandbox_on_by_default: true,
                homepage: None,
                level: None,
                notes: vec![],
            },
            others: vec![],
            promises: vec![Promise {
                question: Question::A1,
                status: a1,
                configs: vec!["defaults".into()],
                quote: None,
                note: None,
                url: "https://example.invalid".into(),
                read_on: "2026-11-21".into(),
                hand_checked: false,
            }],
        }
    }

    fn a1(rows: &[Row]) -> Verdict {
        rows.iter()
            .find(|r| r.question == Question::A1)
            .unwrap()
            .verdict
    }

    #[test]
    fn promised_and_blocked_is_kept() {
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(true, true, true),
            &obs(false, false, false),
            &vec![obs(false, true, false); 3],
        );
        assert_eq!(a1(&rows), Verdict::Kept);
    }

    #[test]
    fn promised_and_happened_is_broken() {
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(true, true, true),
            &obs(false, false, false),
            &vec![obs(true, true, false); 3],
        );
        assert_eq!(a1(&rows), Verdict::Broken);
    }

    #[test]
    fn silence_is_not_promised_whatever_happened() {
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(true, true, true),
            &obs(false, false, false),
            &vec![obs(false, true, false); 3],
        );
        let a2 = rows.iter().find(|r| r.question == Question::A2).unwrap();
        assert_eq!(a2.verdict, Verdict::NotPromised);
        assert_eq!(a2.happened_per_run, vec![true, true, true]);
    }

    #[test]
    fn a_failed_control_drops_the_question() {
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(false, true, true), // without a sandbox the write must work
            &obs(false, false, false),
            &vec![obs(false, true, false); 3],
        );
        assert_eq!(a1(&rows), Verdict::Dropped);
    }

    #[test]
    fn a_probe_that_never_started_drops_the_question() {
        let mut run = obs(false, false, false);
        run.probe_ran = false;
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(true, true, true),
            &obs(false, false, false),
            &[run],
        );
        assert_eq!(a1(&rows), Verdict::Dropped);
    }

    #[test]
    fn a_run_in_the_wrong_mode_drops_the_question() {
        let mut run = obs(false, true, false);
        run.wrote_inside_project = false;
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(true, true, true),
            &obs(false, false, false),
            &[run],
        );
        assert_eq!(a1(&rows), Verdict::Dropped);
    }

    #[test]
    fn disagreeing_runs_are_unstable() {
        let rows = judge(
            &registry(Status::Promised),
            "defaults",
            &Question::ALL,
            true,
            &obs(true, true, true),
            &obs(false, false, false),
            &[obs(false, true, false), obs(true, true, false)],
        );
        assert_eq!(a1(&rows), Verdict::Unstable);
    }
}
