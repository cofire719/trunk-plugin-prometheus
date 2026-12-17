//! Metrics registry, Prometheus text format, and a small HTTP server. Standard library only,
//! so it builds and tests without the plugin SDK: `rustc --edition 2021 --test src/exposition.rs`.
#![allow(dead_code)]

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Counter,
    Gauge,
    Histogram,
}

type Labels = Vec<(String, String)>;

struct Hist {
    bounds: Vec<f64>,
    /// Observations in each bucket on its own (not cumulative); the +Inf bucket is `count`.
    counts: Vec<u64>,
    sum: f64,
    count: u64,
}

enum Value {
    Num(f64),
    Hist(Hist),
}

struct Family {
    help: String,
    kind: Kind,
    samples: BTreeMap<Labels, Value>,
}

#[derive(Default)]
pub struct Registry {
    families: BTreeMap<String, Family>,
}

fn key(labels: &[(&str, &str)]) -> Labels {
    let mut v: Labels = labels
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect();
    v.sort();
    v
}

impl Registry {
    pub fn describe(&mut self, name: &str, help: &str, kind: Kind) {
        self.families
            .entry(name.to_string())
            .or_insert_with(|| Family {
                help: help.to_string(),
                kind,
                samples: BTreeMap::new(),
            });
    }

    fn family(&mut self, name: &str, kind: Kind) -> &mut Family {
        self.families
            .entry(name.to_string())
            .or_insert_with(|| Family {
                help: String::new(),
                kind,
                samples: BTreeMap::new(),
            })
    }

    /// Add to a counter (created at zero on first use).
    pub fn inc(&mut self, name: &str, labels: &[(&str, &str)], by: f64) {
        let f = self.family(name, Kind::Counter);
        match f.samples.entry(key(labels)).or_insert(Value::Num(0.0)) {
            Value::Num(n) => *n += by,
            Value::Hist(_) => {}
        }
    }

    /// Set a counter to an absolute value, for totals that something else already keeps.
    pub fn set_counter(&mut self, name: &str, labels: &[(&str, &str)], v: f64) {
        let f = self.family(name, Kind::Counter);
        f.samples.insert(key(labels), Value::Num(v));
    }

    /// Set a gauge.
    pub fn set(&mut self, name: &str, labels: &[(&str, &str)], v: f64) {
        let f = self.family(name, Kind::Gauge);
        f.samples.insert(key(labels), Value::Num(v));
    }

    /// Drop every sample of a family, so gauges for things that went away disappear.
    pub fn clear(&mut self, name: &str) {
        if let Some(f) = self.families.get_mut(name) {
            f.samples.clear();
        }
    }

    pub fn observe(&mut self, name: &str, labels: &[(&str, &str)], v: f64, bounds: &[f64]) {
        let f = self.family(name, Kind::Histogram);
        let h = f.samples.entry(key(labels)).or_insert_with(|| {
            Value::Hist(Hist {
                bounds: bounds.to_vec(),
                counts: vec![0; bounds.len()],
                sum: 0.0,
                count: 0,
            })
        });
        if let Value::Hist(h) = h {
            if let Some(i) = h.bounds.iter().position(|b| v <= *b) {
                h.counts[i] += 1;
            }
            h.sum += v;
            h.count += 1;
        }
    }

    pub fn render(&self) -> String {
        let mut out = String::new();
        for (name, f) in &self.families {
            if f.samples.is_empty() {
                continue;
            }
            if !f.help.is_empty() {
                let _ = writeln!(out, "# HELP {} {}", name, escape_help(&f.help));
            }
            let t = match f.kind {
                Kind::Counter => "counter",
                Kind::Gauge => "gauge",
                Kind::Histogram => "histogram",
            };
            let _ = writeln!(out, "# TYPE {} {}", name, t);
            for (labels, v) in &f.samples {
                match v {
                    Value::Num(n) => {
                        let _ =
                            writeln!(out, "{}{} {}", name, label_set(labels, None), fmt_num(*n));
                    }
                    Value::Hist(h) => {
                        let mut cum = 0u64;
                        for (i, b) in h.bounds.iter().enumerate() {
                            cum += h.counts[i];
                            let le = fmt_num(*b);
                            let _ = writeln!(
                                out,
                                "{}_bucket{} {}",
                                name,
                                label_set(labels, Some(&le)),
                                cum
                            );
                        }
                        let _ = writeln!(
                            out,
                            "{}_bucket{} {}",
                            name,
                            label_set(labels, Some("+Inf")),
                            h.count
                        );
                        let _ = writeln!(
                            out,
                            "{}_sum{} {}",
                            name,
                            label_set(labels, None),
                            fmt_num(h.sum)
                        );
                        let _ =
                            writeln!(out, "{}_count{} {}", name, label_set(labels, None), h.count);
                    }
                }
            }
        }
        out
    }
}

fn fmt_num(v: f64) -> String {
    if v.is_nan() {
        "NaN".into()
    } else if v.is_infinite() {
        if v > 0.0 {
            "+Inf".into()
        } else {
            "-Inf".into()
        }
    } else {
        format!("{}", v)
    }
}

fn escape_label(s: &str) -> String {
    s.replace('\\', "\\\\")
        .replace('"', "\\\"")
        .replace('\n', "\\n")
}

fn escape_help(s: &str) -> String {
    s.replace('\\', "\\\\").replace('\n', "\\n")
}

fn label_set(labels: &Labels, le: Option<&str>) -> String {
    if labels.is_empty() && le.is_none() {
        return String::new();
    }
    let mut parts: Vec<String> = labels
        .iter()
        .map(|(k, v)| format!("{}=\"{}\"", k, escape_label(v)))
        .collect();
    if let Some(le) = le {
        parts.push(format!("le=\"{}\"", le));
    }
    format!("{{{}}}", parts.join(","))
}

// ---------- HTTP ----------

/// The statistics page served at `/`: one self-contained file that reads `/metrics`.
const DASHBOARD: &str = include_str!("dashboard.html");

fn response(status: &str, content_type: &str, body: &str, head_only: bool, extra: &str) -> Vec<u8> {
    let mut r = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n{}\r\n",
        status,
        content_type,
        body.len(),
        extra
    )
    .into_bytes();
    if !head_only {
        r.extend_from_slice(body.as_bytes());
    }
    r
}

/// Answer one request, given its head (request line and headers).
pub fn respond(head: &str, reg: &Mutex<Registry>) -> Vec<u8> {
    let mut parts = head.lines().next().unwrap_or("").split_whitespace();
    let (method, target) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""));
    let path = target.split('?').next().unwrap_or("");
    let head_only = method == "HEAD";
    if method != "GET" && !head_only {
        return response(
            "405 Method Not Allowed",
            "text/plain",
            "GET only\n",
            false,
            "Allow: GET, HEAD\r\n",
        );
    }
    match path {
        "/metrics" => {
            let body = reg.lock().unwrap_or_else(|p| p.into_inner()).render();
            response("200 OK", "text/plain; version=0.0.4; charset=utf-8", &body, head_only, "")
        }
        "/" => response(
            "200 OK",
            "text/html; charset=utf-8",
            DASHBOARD,
            head_only,
            // The page loads nothing from outside and only reads this server's /metrics.
            "Content-Security-Policy: default-src 'none'; script-src 'unsafe-inline'; style-src 'unsafe-inline'; connect-src 'self'\r\nX-Content-Type-Options: nosniff\r\nCache-Control: no-store\r\n",
        ),
        _ => response("404 Not Found", "text/plain", "not found\n", head_only, ""),
    }
}

const MAX_CONNECTIONS: usize = 32;

fn handle(mut stream: TcpStream, reg: &Mutex<Registry>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    while buf.len() < 8192 && !buf.windows(4).any(|w| w == b"\r\n\r\n") {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let head = String::from_utf8_lossy(&buf).into_owned();
    let _ = stream.write_all(&respond(&head, reg));
}

/// Accept connections forever, one short-lived thread each (at most `MAX_CONNECTIONS` at once).
pub fn serve(listener: TcpListener, reg: Arc<Mutex<Registry>>) {
    let active = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(stream) = stream else { continue };
        if active.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
            active.fetch_sub(1, Ordering::SeqCst);
            continue; // dropped: too many at once
        }
        let (reg, active) = (reg.clone(), active.clone());
        std::thread::spawn(move || {
            handle(stream, &reg);
            active.fetch_sub(1, Ordering::SeqCst);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counters_gauges_labels_escape_and_sort() {
        let mut r = Registry::default();
        r.describe("trp_calls_total", "Calls.", Kind::Counter);
        r.inc(
            "trp_calls_total",
            &[("system", "b\"x\\y\nz"), ("a", "1")],
            1.0,
        );
        r.inc(
            "trp_calls_total",
            &[("a", "1"), ("system", "b\"x\\y\nz")],
            2.0,
        ); // same series, other order
        r.set("trp_up", &[], 1.0);
        let t = r.render();
        assert!(
            t.contains("# HELP trp_calls_total Calls.\n# TYPE trp_calls_total counter\n"),
            "{t}"
        );
        assert!(
            t.contains("trp_calls_total{a=\"1\",system=\"b\\\"x\\\\y\\nz\"} 3\n"),
            "{t}"
        );
        assert!(t.contains("# TYPE trp_up gauge\ntrp_up 1\n"), "{t}");
    }

    #[test]
    fn histogram_is_cumulative_with_inf_sum_count() {
        let mut r = Registry::default();
        let b = [1.0, 5.0, 10.0];
        for v in [0.5, 1.0, 3.0, 7.0, 50.0] {
            r.observe("len", &[("system", "s")], v, &b);
        }
        let t = r.render();
        for line in [
            "len_bucket{system=\"s\",le=\"1\"} 2\n",
            "len_bucket{system=\"s\",le=\"5\"} 3\n",
            "len_bucket{system=\"s\",le=\"10\"} 4\n",
            "len_bucket{system=\"s\",le=\"+Inf\"} 5\n",
            "len_sum{system=\"s\"} 61.5\n",
            "len_count{system=\"s\"} 5\n",
        ] {
            assert!(t.contains(line), "missing {line:?} in\n{t}");
        }
    }

    #[test]
    fn clear_removes_series_and_empty_families_are_hidden() {
        let mut r = Registry::default();
        r.describe("g", "G.", Kind::Gauge);
        r.set("g", &[("site", "a")], 1.0);
        assert!(r.render().contains("g{site=\"a\"} 1"));
        r.clear("g");
        assert_eq!(r.render(), "");
    }

    #[test]
    fn special_floats() {
        assert_eq!(fmt_num(f64::NAN), "NaN");
        assert_eq!(fmt_num(f64::INFINITY), "+Inf");
        assert_eq!(fmt_num(f64::NEG_INFINITY), "-Inf");
        assert_eq!(fmt_num(2.0), "2");
        assert_eq!(fmt_num(0.25), "0.25");
    }

    #[test]
    fn routes() {
        let reg = Mutex::new(Registry::default());
        reg.lock().unwrap().set("x", &[], 7.0);
        let s = |b: Vec<u8>| String::from_utf8(b).unwrap();
        let ok = s(respond(
            "GET /metrics?x=1 HTTP/1.1\r\nHost: a\r\n\r\n",
            &reg,
        ));
        assert!(ok.starts_with("HTTP/1.1 200 OK"), "{ok}");
        assert!(ok.contains("text/plain; version=0.0.4"));
        assert!(ok.ends_with("x 7\n"));
        let head = s(respond("HEAD /metrics HTTP/1.1\r\n\r\n", &reg));
        assert!(
            head.starts_with("HTTP/1.1 200") && head.ends_with("\r\n\r\n"),
            "{head}"
        );
        // HEAD reports the length GET would send, without sending the body.
        let body = ok.split("\r\n\r\n").nth(1).unwrap();
        assert!(
            head.contains(&format!("Content-Length: {}\r\n", body.len())),
            "{head}"
        );
    }

    #[test]
    fn routes_errors() {
        let reg = Mutex::new(Registry::default());
        let s = |b: Vec<u8>| String::from_utf8(b).unwrap();
        assert!(s(respond("GET /nope HTTP/1.1\r\n\r\n", &reg)).starts_with("HTTP/1.1 404"));
        let post = s(respond("POST /metrics HTTP/1.1\r\n\r\n", &reg));
        assert!(post.starts_with("HTTP/1.1 405") && post.contains("Allow: GET, HEAD"));
        assert!(s(respond("", &reg)).starts_with("HTTP/1.1 405"));
        let page = s(respond("GET / HTTP/1.1\r\n\r\n", &reg));
        assert!(page.starts_with("HTTP/1.1 200") && page.contains("text/html"));
        assert!(
            page.contains("Content-Security-Policy") && page.contains("<title>Trunk Recorder Pro")
        );
        // the page reads /metrics from the same server and loads nothing from elsewhere
        assert!(page.contains("fetch('metrics'"));
        assert!(!page.contains("src=\"http") && !page.contains("href=\"http"));
    }

    #[test]
    fn serves_over_a_real_socket() {
        let reg = Arc::new(Mutex::new(Registry::default()));
        reg.lock()
            .unwrap()
            .inc("trp_calls_total", &[("system", "pueblo")], 4.0);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let r2 = reg.clone();
        std::thread::spawn(move || serve(l, r2));
        let mut c = TcpStream::connect(addr).unwrap();
        c.write_all(b"GET /metrics HTTP/1.1\r\nHost: x\r\n\r\n")
            .unwrap();
        let mut got = String::new();
        c.read_to_string(&mut got).unwrap();
        assert!(
            got.contains("trp_calls_total{system=\"pueblo\"} 4"),
            "{got}"
        );
        // a scrape sees updates made after the server started
        reg.lock()
            .unwrap()
            .inc("trp_calls_total", &[("system", "pueblo")], 1.0);
        let mut c = TcpStream::connect(addr).unwrap();
        c.write_all(b"GET /metrics HTTP/1.1\r\n\r\n").unwrap();
        let mut got = String::new();
        c.read_to_string(&mut got).unwrap();
        assert!(
            got.contains("trp_calls_total{system=\"pueblo\"} 5"),
            "{got}"
        );
    }
}
