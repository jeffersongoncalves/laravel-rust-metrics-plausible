![Laravel Rust Metrics Plausible](banners/laravel-rust-metrics-plausible.png)

# Laravel Rust Metrics Plausible

[![Release](https://img.shields.io/github/v/release/jeffersongoncalves/laravel-rust-metrics-plausible?style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-metrics-plausible/releases)
[![Tests](https://img.shields.io/github/actions/workflow/status/jeffersongoncalves/laravel-rust-metrics-plausible/tests.yml?branch=main&label=tests&style=flat-square)](https://github.com/jeffersongoncalves/laravel-rust-metrics-plausible/actions/workflows/tests.yml)
[![License](https://img.shields.io/github/license/jeffersongoncalves/laravel-rust-metrics-plausible?style=flat-square)](LICENSE.md)

[Plausible Analytics](https://plausible.io) Stats API v2 client for [Laravel for Rust](https://laravel.com/rust). Fetch visitors, pageviews, sources, countries, devices, goal conversions and realtime visitors, and manage sites and goals. Works with Plausible Cloud and self-hosted Plausible Community Edition.

The credentials are stored in the database with [laravel-rust-settings](https://github.com/jeffersongoncalves/laravel-rust-settings), in the same rows as the PHP package (group `metrics-plausible`).

Rust port of [jeffersongoncalves/laravel-metrics-plausible](https://github.com/jeffersongoncalves/laravel-metrics-plausible).

> Laravel for Rust is in beta (0.x). This crate follows it and may break with it until 1.0.

> Looking for the tracking script instead? Use [laravel-rust-plausible](https://github.com/jeffersongoncalves/laravel-rust-plausible).

## Installation

```toml
[dependencies]
jeffersongoncalves-laravel-rust-metrics-plausible = "0.1"
jeffersongoncalves-laravel-rust-settings = "0.1"
```

```rust
use laravel_rust_metrics_plausible::MetricsPlausibleServiceProvider;
use laravel_rust_settings::SettingsServiceProvider;

providers.add(SettingsServiceProvider);
providers.add(MetricsPlausibleServiceProvider);
```

## Configuration

| Setting | Env fallback | Default |
|---|---|---|
| `api_key` | `PLAUSIBLE_API_KEY` | |
| `site_id` | `PLAUSIBLE_SITE_ID` | |
| `base_url` | `PLAUSIBLE_BASE_URL` | `https://plausible.io` |

An empty setting uses its env var, like the PHP settings migration that seeds them from `.env`. Change them with `laravel_rust_settings::save(&PlausibleSettings { .. })`.

## Usage

```rust
use laravel_rust_metrics_plausible::{Plausible, date_range, dimension, metric};

let plausible = Plausible::from_settings().await?;

let stats = plausible.aggregate(&[], date_range::LAST_30_DAYS, None).await?;
stats.visitors(); stats.pageviews(); stats.bounce_rate();

let days = plausible.timeseries(date_range::MONTH, dimension::TIME_DAY, &[], None).await?;
let pages = plausible.pages(date_range::LAST_7_DAYS, 10).await?; // Vec<StatsRow>
pages[0].label; pages[0].visitors();

// any v2 query
let query = plausible
    .query()
    .metrics(&[metric::VISITORS, metric::CONVERSION_RATE])
    .between("2026-01-01", "2026-01-31")
    .dimensions(&[dimension::GOAL])
    .filter("is", dimension::COUNTRY, &["BR"])
    .limit(20);
let rows = plausible.rows(&query).await?; // or run() for the raw JSON

plausible.realtime_visitors(None).await?;
plausible.sites(100, None, None).await?;
plausible.create_event_goal("Signup", None).await?;
```

Breakdowns: `pages`, `entry_pages`, `exit_pages`, `sources`, `channels`, `countries`, `regions`, `cities`, `devices`, `browsers`, `operating_systems`, `utm`, `goal_conversions`, `custom_events` (default metrics as in the PHP package; `breakdown` takes custom metrics and a site). Sites API: `sites`, `site`, `create_site`, `delete_site`, `goals`, `create_event_goal`, `create_page_goal`, `delete_goal`.

## Errors

Calls return `Result<T, PlausibleError>`: `MissingApiKey`, `MissingSiteId`, `InvalidApiKey` (401), `Forbidden` (403), `RateLimited` (429), `Api { status, message }` and `Http`.

## Testing

```bash
cargo test
```

## License

The MIT License (MIT). See [LICENSE](LICENSE.md).
