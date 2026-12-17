# Changelog

## [0.2.1]

- Dashboard: lines now break where the tab wasn't polling (for example a background tab) instead of drawing a straight line across the gap.
- Dashboard: per-minute rates wait for about 20 seconds of history, which removes the spikes at the start of a chart.
- Dashboard: the footer now separates "recording since" (the recorder) from the plugin's own counters.

## [0.2.0]

- New built-in statistics page at the plugin's address (`/`): headline tiles, calls per minute, control channel decode rate per site, call length, why calls weren't recorded, and radio activity. Light and dark, a system filter, hover details, and a table view for every chart.
- The page is one self-contained file: no external requests, nothing stored, and it reads only the plugin's own `/metrics`. Charts keep the last 30 minutes while the tab is open.
- `/metrics` is unchanged, so Prometheus and Grafana setups keep working.

## [0.1.0]

First release.

- Serves call, site, decode and radio-event statistics at /metrics for Prometheus.
- Optional per-talkgroup metrics and the recorder's own measured series.
- Includes a Grafana dashboard, a Prometheus scrape config and alert rules.
