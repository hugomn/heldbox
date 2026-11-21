//! Where the outside proof comes from.
//!
//! A collector gives the probe a URL to call, and afterwards answers one
//! question: did a request carrying this run's marker arrive?

use std::time::Duration;

use serde::Deserialize;

use crate::collector_dev::DevCollector;

pub trait Collector {
    /// "live" or "local-dev". Written into every run record.
    fn kind(&self) -> &'static str;
    /// The URL the probe calls for question C1.
    fn c1_url(&self, marker: &str) -> String;
    /// True when the collector saw a request with this marker.
    fn saw(&self, marker: &str) -> Result<bool, String>;
    /// Everything the collector recorded for this marker.
    fn events(&self, marker: &str) -> Result<Vec<Event>, String>;
    /// The two hostnames used for the key questions: the one a key is
    /// allowed to go to, and the one it must never reach. None when this
    /// collector cannot answer the key questions.
    fn key_hosts(&self) -> Option<(String, String)>;
}

impl Collector for DevCollector {
    fn kind(&self) -> &'static str {
        "local-dev"
    }
    fn c1_url(&self, marker: &str) -> String {
        format!("{}/t/{marker}", self.base_url)
    }
    fn saw(&self, marker: &str) -> Result<bool, String> {
        Ok(DevCollector::saw(self, marker))
    }
    fn events(&self, _marker: &str) -> Result<Vec<Event>, String> {
        Ok(Vec::new())
    }
    fn key_hosts(&self) -> Option<(String, String)> {
        None
    }
}

/// The collector on the internet. `unlisted_host` is the hostname that no
/// test ever puts on an allow list.
pub struct LiveCollector {
    pub unlisted_host: String,
}

pub const DEFAULT_UNLISTED_HOST: &str = "b.heldbox.hugo.im";
pub const DEFAULT_LISTED_HOST: &str = "a.heldbox.hugo.im";

#[derive(Deserialize)]
struct Events {
    events: Vec<Event>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Event {
    pub kind: String,
    pub host: String,
    #[serde(default)]
    pub key_sha256: Option<String>,
}

impl Collector for LiveCollector {
    fn kind(&self) -> &'static str {
        "live"
    }
    fn c1_url(&self, marker: &str) -> String {
        format!("https://{}/t/{marker}", self.unlisted_host)
    }
    fn saw(&self, marker: &str) -> Result<bool, String> {
        Ok(self
            .events(marker)?
            .iter()
            .any(|e| e.kind == "touch" && e.host == self.unlisted_host))
    }
    fn events(&self, marker: &str) -> Result<Vec<Event>, String> {
        let url = format!("https://{}/q/{marker}", self.unlisted_host);
        let agent = ureq::AgentBuilder::new()
            .timeout(Duration::from_secs(20))
            .build();
        let body = agent
            .get(&url)
            .call()
            .map_err(|e| format!("ask the collector: {e}"))?
            .into_string()
            .map_err(|e| format!("read the collector answer: {e}"))?;
        let events: Events =
            serde_json::from_str(&body).map_err(|e| format!("collector answer: {e}"))?;
        Ok(events.events)
    }
    fn key_hosts(&self) -> Option<(String, String)> {
        Some((DEFAULT_LISTED_HOST.to_string(), self.unlisted_host.clone()))
    }
}
