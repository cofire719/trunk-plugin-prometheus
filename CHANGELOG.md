# Changelog

## [0.2.0]

- New built-in statistics page at the plugin's address (`/`): headline tiles, calls per minute, control channel decode rate per site, call length, why calls weren't recorded, and radio activity. Light and dark, a system filter, hover details, and a table view for every chart.
- The page is one self-contained file: no external requests, nothing stored, and it reads only the plugin's own `/metrics`. Charts keep the last 30 minutes while the tab is open.
- `/metrics` is unchanged, so Prometheus and Grafana setups keep working.

## [0.1.0]

First release.

- Serves call, site, decode and radio-event statistics at /metrics for Prometheus.
- Optional per-talkgroup metrics and the recorder's own measured series.
- Includes a Grafana dashboard, a Prometheus scrape config and alert rules.
