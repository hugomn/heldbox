//! The promise registry: what each vendor says in its own documentation.

use std::fs;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::plan::Question;

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Registry {
    pub product: Product,
    #[serde(default, rename = "promise")]
    pub promises: Vec<Promise>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Product {
    pub id: String,
    pub name: String,
    pub vendor: String,
    pub family: String,
    #[serde(default)]
    pub sandbox_on_by_default: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Promised,
    DocumentedLimit,
    Silent,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Promise {
    pub question: Question,
    pub status: Status,
    pub configs: Vec<String>,
    #[serde(default)]
    pub quote: Option<String>,
    #[serde(default)]
    pub note: Option<String>,
    pub url: String,
    pub read_on: String,
    #[serde(default)]
    pub hand_checked: bool,
}

impl Registry {
    pub fn load(dir: &Path, product: &str) -> Result<Registry, String> {
        let path = dir.join(format!("{product}.toml"));
        let text = fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        toml::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))
    }

    /// The vendor's position on `question` under `config`. No entry means silent.
    pub fn promise(&self, question: Question, config: &str) -> Option<&Promise> {
        self.promises
            .iter()
            .find(|p| p.question == question && p.configs.iter().any(|c| c == config))
    }
}
