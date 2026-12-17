//! What the exporter measures. Takes plain values, not SDK types, so every rule here is tested
//! without the plugin SDK (see `src/offline.rs`). `main.rs` only copies fields into these calls.
#![allow(dead_code)]

use crate::exposition::{Kind, Registry};

/// Bucket edges for the call-length histogram, in seconds.
pub const CALL_BOUNDS: [f64; 10] = [1.0, 2.0, 3.0, 5.0, 8.0, 12.0, 20.0, 30.0, 60.0, 120.0];

#[derive(Clone, Copy, Debug)]
pub struct Options {
    /// One series per talkgroup heard (more detail, more series).
    pub per_talkgroup: bool,
    /// Export the recorder's own measured series as trp_series_*.
    pub export_series: bool,
}

pub fn describe_all(r: &mut Registry) {
    use Kind::*;
    let d = [
        (
            "trp_calls_heard_total",
            "Calls heard, whether or not they were recorded.",
            Counter,
        ),
        (
            "trp_calls_not_recorded_total",
            "Calls heard but not recorded, by the recorder's reason.",
            Counter,
        ),
        (
            "trp_calls_encrypted_total",
            "Encrypted calls heard.",
            Counter,
        ),
        (
            "trp_calls_emergency_total",
            "Calls heard with the emergency flag set.",
            Counter,
        ),
        (
            "trp_calls_recorded_total",
            "Calls recorded to disk.",
            Counter,
        ),
        (
            "trp_recorded_seconds_total",
            "Seconds of audio recorded.",
            Counter,
        ),
        (
            "trp_call_length_seconds",
            "Length of recorded calls.",
            Histogram,
        ),
        (
            "trp_last_recorded_call_timestamp_seconds",
            "Unix time the last call was recorded, per system.",
            Gauge,
        ),
        (
            "trp_talkgroup_calls_total",
            "Calls recorded per talkgroup.",
            Counter,
        ),
        (
            "trp_talkgroup_seconds_total",
            "Seconds recorded per talkgroup.",
            Counter,
        ),
        (
            "trp_site_decode_rate",
            "Control channel messages decoded per second at a site.",
            Gauge,
        ),
        (
            "trp_site_active_calls",
            "Calls on the air at a site.",
            Gauge,
        ),
        (
            "trp_site_recording_calls",
            "Calls being recorded at a site.",
            Gauge,
        ),
        (
            "trp_site_control_channel_hz",
            "Control channel frequency being decoded, in Hz.",
            Gauge,
        ),
        (
            "trp_site_searching",
            "1 while a site has no control channel locked.",
            Gauge,
        ),
        (
            "trp_site_info",
            "Site facts as labels; the value is always 1.",
            Gauge,
        ),
        (
            "trp_problems",
            "Problems the recorder currently reports.",
            Gauge,
        ),
        (
            "trp_status_timestamp_seconds",
            "Unix time of the last status the recorder sent.",
            Gauge,
        ),
        (
            "trp_recording_since_timestamp_seconds",
            "Unix time recording started; totals count from here.",
            Gauge,
        ),
        (
            "trp_series_sum",
            "A recorder series: a counter's count, or a gauge's value times seconds held.",
            Counter,
        ),
        (
            "trp_series_seconds",
            "Seconds a recorder series was measured for.",
            Counter,
        ),
        (
            "trp_series_value",
            "A recorder series' value in its latest tick.",
            Gauge,
        ),
        (
            "trp_unit_events_total",
            "Radio events on the control channel, by kind.",
            Counter,
        ),
    ];
    for (n, h, k) in d {
        r.describe(n, h, k);
    }
}

pub struct CallEnd<'a> {
    pub system: &'a str,
    pub recording: bool,
    pub encrypted: bool,
    pub emergency: bool,
    /// Why a call wasn't recorded, when it wasn't.
    pub reason: Option<&'a str>,
}

pub fn call_end(r: &mut Registry, c: &CallEnd) {
    let s = [("system", c.system)];
    r.inc("trp_calls_heard_total", &s, 1.0);
    if c.encrypted {
        r.inc("trp_calls_encrypted_total", &s, 1.0);
    }
    if c.emergency {
        r.inc("trp_calls_emergency_total", &s, 1.0);
    }
    if !c.recording {
        r.inc(
            "trp_calls_not_recorded_total",
            &[
                ("system", c.system),
                ("reason", c.reason.unwrap_or("unknown")),
            ],
            1.0,
        );
    }
}

pub struct Concluded<'a> {
    pub system: &'a str,
    pub talkgroup: u32,
    pub tag: &'a str,
    pub seconds: f64,
    /// Unix seconds now.
    pub now: f64,
}

pub fn call_concluded(r: &mut Registry, o: &Options, c: &Concluded) {
    let s = [("system", c.system)];
    let seconds = if c.seconds.is_finite() && c.seconds > 0.0 {
        c.seconds
    } else {
        0.0
    };
    r.inc("trp_calls_recorded_total", &s, 1.0);
    r.inc("trp_recorded_seconds_total", &s, seconds);
    r.observe("trp_call_length_seconds", &s, seconds, &CALL_BOUNDS);
    r.set("trp_last_recorded_call_timestamp_seconds", &s, c.now);
    if o.per_talkgroup {
        let tg = c.talkgroup.to_string();
        let l = [
            ("system", c.system),
            ("talkgroup", tg.as_str()),
            ("tag", c.tag),
        ];
        r.inc("trp_talkgroup_calls_total", &l, 1.0);
        r.inc("trp_talkgroup_seconds_total", &l, seconds);
    }
}

pub struct Site<'a> {
    pub system: &'a str,
    pub site: &'a str,
    pub protocol: &'a str,
    pub decode_rate: f64,
    pub active_calls: u32,
    pub recording: u32,
    /// None while the site is still searching for its control channel.
    pub control_channel_hz: Option<u64>,
}

/// Each status replaces the per-site gauges, so a site that goes away stops being reported.
pub fn status(r: &mut Registry, time: f64, sites: &[Site], problems: usize) {
    for n in [
        "trp_site_decode_rate",
        "trp_site_active_calls",
        "trp_site_recording_calls",
        "trp_site_control_channel_hz",
        "trp_site_searching",
        "trp_site_info",
    ] {
        r.clear(n);
    }
    for s in sites {
        let l = [("system", s.system), ("site", s.site)];
        r.set("trp_site_decode_rate", &l, s.decode_rate);
        r.set("trp_site_active_calls", &l, s.active_calls as f64);
        r.set("trp_site_recording_calls", &l, s.recording as f64);
        r.set(
            "trp_site_searching",
            &l,
            if s.control_channel_hz.is_none() {
                1.0
            } else {
                0.0
            },
        );
        if let Some(hz) = s.control_channel_hz {
            r.set("trp_site_control_channel_hz", &l, hz as f64);
        }
        r.set(
            "trp_site_info",
            &[
                ("system", s.system),
                ("site", s.site),
                ("protocol", s.protocol),
            ],
            1.0,
        );
    }
    r.set("trp_problems", &[], problems as f64);
    r.set("trp_status_timestamp_seconds", &[], time);
}

pub struct Series<'a> {
    pub name: &'a str,
    pub sum: f64,
    pub seconds: f64,
    pub now: Option<f64>,
}

/// Totals are cumulative from `since`, so they are copied as they come. They reset when recording restarts.
pub fn totals(r: &mut Registry, o: &Options, since: f64, series: &[Series]) {
    r.set("trp_recording_since_timestamp_seconds", &[], since);
    if !o.export_series {
        return;
    }
    for n in ["trp_series_sum", "trp_series_seconds", "trp_series_value"] {
        r.clear(n);
    }
    for s in series {
        let l = [("series", s.name)];
        // A counter family is set (not added to) because the recorder already keeps the running total.
        r.set_counter("trp_series_sum", &l, s.sum);
        r.set_counter("trp_series_seconds", &l, s.seconds);
        if let Some(v) = s.now {
            r.set("trp_series_value", &l, v);
        }
    }
}

pub fn unit_event(r: &mut Registry, kind: &str) {
    r.inc("trp_unit_events_total", &[("kind", kind)], 1.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(r: &Registry) -> String {
        r.render()
    }

    #[test]
    fn heard_calls_count_even_when_not_recorded() {
        let mut r = Registry::default();
        describe_all(&mut r);
        call_end(
            &mut r,
            &CallEnd {
                system: "pueblo",
                recording: true,
                encrypted: false,
                emergency: false,
                reason: None,
            },
        );
        call_end(
            &mut r,
            &CallEnd {
                system: "pueblo",
                recording: false,
                encrypted: true,
                emergency: true,
                reason: Some("encrypted"),
            },
        );
        let t = text(&r);
        assert!(
            t.contains("trp_calls_heard_total{system=\"pueblo\"} 2\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_calls_not_recorded_total{reason=\"encrypted\",system=\"pueblo\"} 1\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_calls_encrypted_total{system=\"pueblo\"} 1\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_calls_emergency_total{system=\"pueblo\"} 1\n"),
            "{t}"
        );
    }

    #[test]
    fn unknown_reason_gets_a_label() {
        let mut r = Registry::default();
        call_end(
            &mut r,
            &CallEnd {
                system: "s",
                recording: false,
                encrypted: false,
                emergency: false,
                reason: None,
            },
        );
        assert!(text(&r).contains("reason=\"unknown\""));
    }

    #[test]
    fn concluded_calls_feed_counters_histogram_and_last_time() {
        let mut r = Registry::default();
        let o = Options {
            per_talkgroup: false,
            export_series: true,
        };
        call_concluded(
            &mut r,
            &o,
            &Concluded {
                system: "s",
                talkgroup: 101,
                tag: "PD",
                seconds: 4.0,
                now: 1000.0,
            },
        );
        call_concluded(
            &mut r,
            &o,
            &Concluded {
                system: "s",
                talkgroup: 101,
                tag: "PD",
                seconds: 10.0,
                now: 1010.0,
            },
        );
        let t = text(&r);
        assert!(
            t.contains("trp_calls_recorded_total{system=\"s\"} 2\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_recorded_seconds_total{system=\"s\"} 14\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_call_length_seconds_bucket{system=\"s\",le=\"5\"} 1\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_call_length_seconds_bucket{system=\"s\",le=\"12\"} 2\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_call_length_seconds_count{system=\"s\"} 2\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_last_recorded_call_timestamp_seconds{system=\"s\"} 1010\n"),
            "{t}"
        );
        assert!(
            !t.contains("trp_talkgroup_calls_total"),
            "per-talkgroup is off: {t}"
        );
    }

    #[test]
    fn per_talkgroup_series_only_when_enabled() {
        let mut r = Registry::default();
        let o = Options {
            per_talkgroup: true,
            export_series: true,
        };
        call_concluded(
            &mut r,
            &o,
            &Concluded {
                system: "s",
                talkgroup: 101,
                tag: "PD Disp",
                seconds: 3.5,
                now: 1.0,
            },
        );
        let t = text(&r);
        assert!(
            t.contains(
                "trp_talkgroup_calls_total{system=\"s\",tag=\"PD Disp\",talkgroup=\"101\"} 1\n"
            ),
            "{t}"
        );
        assert!(
            t.contains(
                "trp_talkgroup_seconds_total{system=\"s\",tag=\"PD Disp\",talkgroup=\"101\"} 3.5\n"
            ),
            "{t}"
        );
    }

    #[test]
    fn bad_call_lengths_do_not_poison_the_sums() {
        let mut r = Registry::default();
        let o = Options {
            per_talkgroup: false,
            export_series: true,
        };
        for secs in [f64::NAN, -3.0, f64::INFINITY] {
            call_concluded(
                &mut r,
                &o,
                &Concluded {
                    system: "s",
                    talkgroup: 1,
                    tag: "",
                    seconds: secs,
                    now: 1.0,
                },
            );
        }
        let t = text(&r);
        assert!(
            t.contains("trp_recorded_seconds_total{system=\"s\"} 0\n"),
            "{t}"
        );
        assert!(!t.contains("NaN"), "{t}");
    }

    #[test]
    fn status_replaces_sites_and_marks_searching() {
        let mut r = Registry::default();
        let a = Site {
            system: "pueblo",
            site: "Site 1",
            protocol: "p25",
            decode_rate: 38.5,
            active_calls: 2,
            recording: 1,
            control_channel_hz: Some(851_012_500),
        };
        let b = Site {
            system: "pueblo",
            site: "Site 2",
            protocol: "p25",
            decode_rate: 0.0,
            active_calls: 0,
            recording: 0,
            control_channel_hz: None,
        };
        status(&mut r, 100.0, &[a, b], 1);
        let t = text(&r);
        assert!(
            t.contains("trp_site_decode_rate{site=\"Site 1\",system=\"pueblo\"} 38.5\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_site_searching{site=\"Site 2\",system=\"pueblo\"} 1\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_site_searching{site=\"Site 1\",system=\"pueblo\"} 0\n"),
            "{t}"
        );
        assert!(
            t.contains(
                "trp_site_control_channel_hz{site=\"Site 1\",system=\"pueblo\"} 851012500\n"
            ),
            "{t}"
        );
        assert!(
            !t.contains("trp_site_control_channel_hz{site=\"Site 2\""),
            "no frequency while searching: {t}"
        );
        assert!(t.contains("trp_problems 1\n"), "{t}");
        // the next status has only Site 1: Site 2 must vanish
        let a = Site {
            system: "pueblo",
            site: "Site 1",
            protocol: "p25",
            decode_rate: 40.0,
            active_calls: 0,
            recording: 0,
            control_channel_hz: Some(851_012_500),
        };
        status(&mut r, 105.0, &[a], 0);
        let t = text(&r);
        assert!(!t.contains("Site 2"), "{t}");
        assert!(
            t.contains("trp_problems 0\n") && t.contains("trp_status_timestamp_seconds 105\n"),
            "{t}"
        );
    }

    #[test]
    fn series_are_copied_not_accumulated() {
        let mut r = Registry::default();
        let o = Options {
            per_talkgroup: false,
            export_series: true,
        };
        let s = |sum| {
            [
                Series {
                    name: "sys/dcfd/cc/good",
                    sum,
                    seconds: 60.0,
                    now: Some(9.0),
                },
                Series {
                    name: "src/800/dropped",
                    sum: 1.0,
                    seconds: 60.0,
                    now: None,
                },
            ]
        };
        totals(&mut r, &o, 50.0, &s(100.0));
        totals(&mut r, &o, 50.0, &s(160.0)); // later tick: cumulative total, not a delta
        let t = text(&r);
        assert!(
            t.contains("trp_series_sum{series=\"sys/dcfd/cc/good\"} 160\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_series_value{series=\"sys/dcfd/cc/good\"} 9\n"),
            "{t}"
        );
        assert!(
            !t.contains("trp_series_value{series=\"src/800/dropped\"}"),
            "{t}"
        );
        assert!(
            t.contains("trp_recording_since_timestamp_seconds 50\n"),
            "{t}"
        );
    }

    #[test]
    fn series_export_can_be_switched_off() {
        let mut r = Registry::default();
        let o = Options {
            per_talkgroup: false,
            export_series: false,
        };
        totals(
            &mut r,
            &o,
            5.0,
            &[Series {
                name: "x",
                sum: 1.0,
                seconds: 1.0,
                now: None,
            }],
        );
        let t = text(&r);
        assert!(!t.contains("trp_series_"), "{t}");
        assert!(
            t.contains("trp_recording_since_timestamp_seconds 5\n"),
            "{t}"
        );
    }

    #[test]
    fn unit_events_by_kind() {
        let mut r = Registry::default();
        unit_event(&mut r, "registration");
        unit_event(&mut r, "registration");
        unit_event(&mut r, "affiliation");
        let t = text(&r);
        assert!(
            t.contains("trp_unit_events_total{kind=\"registration\"} 2\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_unit_events_total{kind=\"affiliation\"} 1\n"),
            "{t}"
        );
    }
}
