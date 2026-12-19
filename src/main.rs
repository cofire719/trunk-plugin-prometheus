//! Prometheus exporter for Trunk Recorder Pro.
//!
//! The recorder sends this plugin events; the plugin keeps running counts and gauges and serves
//! them as text at /metrics on a port of its own. The rules for what is counted live in
//! `metrics.rs` and are tested without the SDK; this file only copies fields out of SDK types.
//!
//! Built against trunk-recorder-plugin 0.24.0 (plugin API 2, which needs recorder 0.8.0 or newer).

mod exposition;
mod metrics;

use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use trunk_recorder_plugin::protocol::{CallInfo, ConcludedCall, Status, Totals};
use trunk_recorder_plugin::{Host, Manifest, NoConfig, Plugin, Report, Setup, Topic, UnitEvent};

use exposition::Registry;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "camelCase", default)]
pub struct Config {
    /// Listen address
    ///
    /// Where /metrics is served, as host:port. 127.0.0.1 keeps it on this computer. To let another
    /// computer's Prometheus scrape it, use 0.0.0.0:9091 and firewall the port to that computer.
    pub listen_address: String,
    /// Per-talkgroup metrics
    ///
    /// Adds calls and seconds for every talkgroup heard. Useful, but one series per talkgroup.
    pub per_talkgroup: bool,
    /// Recorder series
    ///
    /// Exports the recorder's own measured series (control channel decode counts and the like) as
    /// trp_series_sum, trp_series_seconds and trp_series_value.
    pub export_series: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            listen_address: "127.0.0.1:9091".into(),
            per_talkgroup: false,
            export_series: true,
        }
    }
}

struct Exporter {
    reg: Arc<Mutex<Registry>>,
    opts: metrics::Options,
}

impl Exporter {
    fn with(&self, f: impl FnOnce(&mut Registry)) {
        f(&mut self.reg.lock().unwrap_or_else(|p| p.into_inner()));
    }
}

/// A short text label for a value that arrives as an enum: its JSON string, or its JSON otherwise.
fn label_of(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}

/// Enums from the SDK are read through their JSON form (how they travel on the wire), so this
/// file doesn't depend on their Rust variants.
fn json_label<T: Serialize>(v: &T) -> Option<String> {
    serde_json::to_value(v).ok().map(|j| label_of(&j))
}

fn unix_now() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64())
        .unwrap_or(0.0)
}

impl Plugin for Exporter {
    type Config = Config;
    type SystemConfig = NoConfig;

    fn manifest() -> Manifest {
        Manifest {
            name: "Prometheus".into(),
            subscribe: vec![
                Topic::CallEnd,
                Topic::CallConcluded,
                Topic::Status,
                Topic::Totals,
                Topic::Unit,
            ],
            ..trunk_recorder_plugin::manifest!()
        }
    }

    fn start(host: Host, setup: Setup<Config, NoConfig>) -> Result<Self, String> {
        let cfg = setup.config;
        let listener = TcpListener::bind(&cfg.listen_address).map_err(|e| {
            format!(
                "can't listen on {}: {}. Set a free host:port in this plugin's settings.",
                cfg.listen_address, e
            )
        })?;
        let reg = Arc::new(Mutex::new(Registry::default()));
        metrics::describe_all(&mut reg.lock().unwrap());
        let served = reg.clone();
        std::thread::spawn(move || exposition::serve(listener, served));
        host.info(format!(
            "serving metrics at http://{}/metrics",
            cfg.listen_address
        ));
        Ok(Exporter {
            reg,
            opts: metrics::Options {
                per_talkgroup: cfg.per_talkgroup,
                export_series: cfg.export_series,
            },
        })
    }

    fn call_end(&mut self, call: CallInfo) {
        let reason = call.reason.as_ref().and_then(json_label);
        self.with(|r| {
            metrics::call_end(
                r,
                &metrics::CallEnd {
                    system: &call.short_name,
                    recording: call.recording,
                    encrypted: call.encrypted,
                    emergency: call.emergency,
                    reason: reason.as_deref(),
                },
            )
        });
    }

    fn call_concluded(&mut self, done: ConcludedCall) -> Report {
        let c = &done.call;
        let now = unix_now();
        self.with(|r| {
            metrics::call_concluded(
                r,
                &self.opts,
                &metrics::Concluded {
                    system: &c.short_name,
                    talkgroup: c.talkgroup,
                    tag: &c.talkgroup_tag,
                    seconds: c.call_length,
                    now,
                },
            )
        });
        // Counting the call is all this plugin does with it, so it is done.
        Report::ok()
    }

    fn status(&mut self, status: Status) {
        let protocols: Vec<String> = status
            .systems
            .iter()
            .map(|s| json_label(&s.scope.protocol).unwrap_or_default())
            .collect();
        let sites: Vec<metrics::Site> = status
            .systems
            .iter()
            .zip(&protocols)
            .map(|(s, protocol)| metrics::Site {
                system: &s.scope.short_name,
                site: &s.scope.site_name,
                protocol,
                decode_rate: s.decode_rate,
                active_calls: s.active_calls,
                recording: s.recording,
                control_channel_hz: s.scope.control_channel_hz,
            })
            .collect();
        self.with(|r| metrics::status(r, status.time, &sites, status.problems.len()));
    }

    fn totals(&mut self, totals: Totals) {
        let series: Vec<metrics::Series> = totals
            .series
            .iter()
            .map(|(name, t)| metrics::Series {
                name,
                sum: t.sum,
                seconds: t.s,
                now: t.now,
            })
            .collect();
        self.with(|r| metrics::totals(r, &self.opts, totals.since, &series));
    }

    fn unit(&mut self, event: UnitEvent) {
        // The event's `kind` key (registration, affiliation, ...) is read through JSON; it is documented.
        let kind = serde_json::to_value(&event)
            .ok()
            .and_then(|j| j.get("kind").map(label_of))
            .unwrap_or_else(|| "unknown".into());
        self.with(|r| metrics::unit_event(r, &kind));
    }
}

fn main() {
    trunk_recorder_plugin::run::<Exporter>();
}
