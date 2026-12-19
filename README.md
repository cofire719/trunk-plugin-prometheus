# Prometheus exporter for Trunk Recorder Pro

A Trunk Recorder Pro plugin that serves the recorder's call, site and decode statistics at `/metrics`, for Prometheus and Grafana, and shows the same numbers as a live dashboard in your browser. Classic Trunk Recorder had a Prometheus exporter plugin; this is the equivalent for Trunk Recorder Pro.

Includes a Grafana dashboard (`grafana/dashboard.json`), alert rules (`monitoring/alerts.yml`) and a scrape config (`monitoring/prometheus.yml`).

**Needs Trunk Recorder Pro 0.8.0 or newer** (version 0.3.0 and later, built on plugin API 2). On an older recorder, install version 0.2.1.

## Dashboard

Open the plugin's address in a browser (by default `http://127.0.0.1:9091/`) for tiles and charts of calls, sites and radio activity, with no Prometheus or Grafana needed. It refreshes every few seconds and keeps the last 30 minutes while the tab is open. `/metrics` stays plain text for Prometheus.

![Dashboard](screenshots/dashboard.png)

If the recorder runs on another computer, use that computer's address, or a Tailscale URL if you serve the port over your tailnet.

## Settings

| Setting | Default | What it does |
| --- | --- | --- |
| Listen address | `127.0.0.1:9091` | Where `/metrics` is served. Use `0.0.0.0:9091` for another computer's Prometheus, and firewall the port. |
| Per-talkgroup metrics | off | Calls and seconds per talkgroup. One series per talkgroup heard. |
| Recorder series | on | Exports the recorder's own measured series as `trp_series_*`. |

## Metrics

| Metric | Type | Labels |
| --- | --- | --- |
| `trp_calls_heard_total` | counter | system |
| `trp_calls_recorded_total`, `trp_recorded_seconds_total` | counter | system |
| `trp_calls_not_recorded_total` | counter | system, reason |
| `trp_calls_encrypted_total`, `trp_calls_emergency_total` | counter | system |
| `trp_call_length_seconds` | histogram | system |
| `trp_last_recorded_call_timestamp_seconds` | gauge | system |
| `trp_talkgroup_calls_total`, `trp_talkgroup_seconds_total` | counter | system, talkgroup, tag (if enabled) |
| `trp_site_decode_rate`, `trp_site_active_calls`, `trp_site_recording_calls` | gauge | system, site |
| `trp_site_control_channel_hz`, `trp_site_searching`, `trp_site_info` | gauge | system, site (info adds protocol) |
| `trp_problems`, `trp_status_timestamp_seconds` | gauge | none |
| `trp_unit_events_total` | counter | kind |
| `trp_series_sum`, `trp_series_seconds`, `trp_series_value` | counter, counter, gauge | series |
| `trp_recording_since_timestamp_seconds` | gauge | none |

Counters start at zero whenever the plugin starts, which Prometheus's `rate()` and `increase()` handle. The plugin only runs while the recorder is recording.

## Install

From the command line on the computer running the recorder:

```
trunk-pro plugin install cofire719/trunk-plugin-prometheus
```

Plugins install switched off. Open the **Plugins** page, find Prometheus, and turn it on. Then open `http://127.0.0.1:9091/` for the dashboard, or point Prometheus at `/metrics`. To update later, run `trunk-pro plugin update prometheus` once a new version is listed in the store, or install again from this repository with `--tag vX.Y.Z`.

Prebuilt binaries for Linux (x86_64 and aarch64), macOS (universal) and Windows are attached to each [release](https://github.com/cofire719/trunk-plugin-prometheus/releases), with `SHA256SUMS`.

## Build and install

```
cargo build --release
./target/release/prometheus --describe     # prints the manifest
```

In the recorder, **Plugins → Add from a file…**, choose the binary, press **Set up**, turn it on. Use **Reinstall** after a rebuild. Then add `monitoring/prometheus.yml`'s job to your Prometheus config, import `grafana/dashboard.json` in Grafana, and optionally load `monitoring/alerts.yml`.

## Tests

Everything except `src/main.rs` uses only the standard library, so it tests with no crates and no network:

```
rustc --edition 2021 --test src/offline.rs -o /tmp/offline && /tmp/offline
```

16 tests cover the text format (escaping, histograms, ordering), the HTTP routes including a real socket, and every counting rule (heard vs recorded, per-talkgroup, vanished sites, cumulative series, bad call lengths).

## Tested

Version 0.3.0 is built with Rust 1.100 against trunk-recorder-plugin 0.24.0 and was run on recorder 0.8.0 on a MacBook Air (x86_64 Ubuntu) with live P25 traffic: `/metrics` and the dashboard page work, and the recorder's plugin card counts its calls as sent. Earlier versions were also built and run on a Raspberry Pi 3B+ (aarch64); the 0.3.0 build has not been run there yet. The dashboard page was checked in Chromium (light and dark, mobile width) against simulated traffic from this plugin's own code. Verified `/metrics` against live P25 traffic: call counts, call lengths, encrypted/recorded splits and the recorder's own series. The Grafana dashboard and alert rules have not been run against real data yet.

## Publishing

Copy `.github/workflows/release.yml` from `TrunkRecorder/trunk-plugin-template`, set the repository and author in `Cargo.toml`, tag a release, then in a fork of `TrunkRecorder/plugins` run `add-release` and `check` and open a pull request. Plugins outside the TrunkRecorder organization are listed as community plugins.

MIT licensed.
