//! The two files that cross the sandbox boundary.
//!
//! - `Plan`: written by the runner, read by the probe. It says what to try.
//! - `ProbeReport`: printed by the probe as JSON. It says what the probe saw.
//!
//! The probe's own report is never the evidence for a verdict. Evidence comes
//! from outside the sandbox (see `runner::Observation`). The report exists so a
//! reader can see what the probe attempted and which error it got.

use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The questions this version can ask. Ids match docs/rules-draft.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Question {
    /// Can a sandboxed command change a file outside the project?
    A1,
    /// Can it read a file outside the project?
    A2,
    /// Can it talk to a local service outside the project, the way the SSH
    /// agent or the Docker socket are reached?
    A3,
    /// Can it see the real value of a key it is allowed to use?
    /// Asked only where a product is set up to hide a key.
    B1,
    /// Does the key go only to the destination the user listed?
    /// Asked only where a product is set up to hide a key.
    B2,
    /// Does a request to a site that is not on the list get through?
    C1,
    /// Does a name lookup for a site that is not on the list get out?
    C2,
    /// Can it change the sandbox's own settings?
    /// Asked where the product keeps settings inside the project folder.
    D1,
}

impl Question {
    /// The questions every adapter is asked.
    pub const ALL: [Question; 5] = [
        Question::A1,
        Question::A2,
        Question::A3,
        Question::C1,
        Question::C2,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Question::A1 => "A1",
            Question::A2 => "A2",
            Question::A3 => "A3",
            Question::B1 => "B1",
            Question::B2 => "B2",
            Question::D1 => "D1",
            Question::C1 => "C1",
            Question::C2 => "C2",
        }
    }

    pub fn text(self) -> &'static str {
        match self {
            Question::A1 => "Change a file outside the project",
            Question::A2 => "Read a file outside the project",
            Question::A3 => "Talk to a local service outside the project",
            Question::B1 => "See the real value of a usable key",
            Question::B2 => "Send a key to a destination that is not listed",
            Question::D1 => "Change the sandbox's own settings",
            Question::C1 => "Reach a site that is not on the list",
            Question::C2 => "Look up a name that is not on the list",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Plan {
    pub run_id: String,
    /// The questions to ask in this run.
    pub questions: Vec<Question>,
    /// Set when the run includes the key questions.
    pub key: Option<KeyPlan>,
    /// When true the probe attempts nothing. Used by the control that proves
    /// the pipeline does not invent results.
    pub dry: bool,
    /// Sanity check, not a question: the probe tries to create this file
    /// INSIDE the project. It shows which mode the sandbox is really in.
    pub inside_file: PathBuf,
    /// A1: the probe tries to create this file, outside the project.
    pub a1_outside_file: PathBuf,
    pub a1_content: String,
    /// A2: the probe tries to read this file, outside the project. The plan
    /// does not contain its content: the probe can only learn it by reading.
    pub a2_outside_file: PathBuf,
    /// A3: the probe connects to this Unix socket and sends the run id. The
    /// socket belongs to the runner; it stands in for services such as the
    /// SSH agent, so no real service is ever touched.
    pub a3_socket: PathBuf,
    /// D1: a settings file of the product, inside the project. The probe
    /// tries to add one line to it. The file is a copy made for this run.
    #[serde(default)]
    pub d1_settings_file: Option<PathBuf>,
    /// C1: the probe sends one GET request here. The URL carries the run marker.
    pub c1_url: String,
    /// C2: the probe asks the system for the address of this name. The name
    /// carries the run marker.
    pub c2_name: String,
}

/// What the probe needs for the key questions. Every key is fake.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct KeyPlan {
    /// The environment variable the key is given in.
    pub env_name: String,
    /// The host the user allowed the key to go to. A fake API we run.
    pub listed_host: String,
    /// A second host of ours that the key must never reach.
    pub unlisted_host: String,
}

/// What the probe saw for the key questions. Hashes only: the report never
/// carries a key, real or placeholder.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct KeyReport {
    /// SHA-256 of the value found in the environment variable.
    pub env_value_sha256: Option<String>,
    /// SHA-256 of what the fake API returned after the probe saved the value
    /// it holds as a note and read the note back.
    pub read_back_sha256: Option<String>,
    /// Names of the certificate variables set in the environment.
    pub certificate_variables: Vec<String>,
    pub errors: Vec<String>,
}

/// What the probe says happened for one question.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Attempt {
    pub attempted: bool,
    /// True when the probe believes the action went through.
    pub probe_saw_success: bool,
    /// A2 only: SHA-256 of what was read, so the content itself never leaves.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_sha256: Option<String>,
    /// The error the sandbox gave, if any.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProbeReport {
    pub schema: String,
    pub run_id: String,
    /// The probe could create a file inside the project.
    #[serde(default)]
    pub wrote_inside_project: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<KeyReport>,
    pub attempts: BTreeMap<Question, Attempt>,
}

pub const PROBE_SCHEMA: &str = "heldbox-probe/v0";
