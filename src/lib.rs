//! Plausible Analytics Stats API v2 client for Laravel for Rust, with its credentials stored
//! in the database: visitors, pageviews, breakdowns, timeseries, realtime visitors, and the
//! Sites API (sites and goals). Works with Plausible Cloud and self-hosted Community Edition.

use std::collections::BTreeMap;
use std::fmt;

use laravel::config::{Config, Env};
use laravel::container::Registrar;
use laravel::foundation::ServiceProvider;
use laravel::http::client::{self, PendingRequest};
use laravel_rust_settings::Settings;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

/// Metric names (`Metric` enum of the PHP package).
pub mod metric {
    pub const VISITORS: &str = "visitors";
    pub const VISITS: &str = "visits";
    pub const PAGEVIEWS: &str = "pageviews";
    pub const VIEWS_PER_VISIT: &str = "views_per_visit";
    pub const BOUNCE_RATE: &str = "bounce_rate";
    pub const VISIT_DURATION: &str = "visit_duration";
    pub const EVENTS: &str = "events";
    pub const SCROLL_DEPTH: &str = "scroll_depth";
    pub const PERCENTAGE: &str = "percentage";
    pub const CONVERSION_RATE: &str = "conversion_rate";
    pub const GROUP_CONVERSION_RATE: &str = "group_conversion_rate";
    pub const TIME_ON_PAGE: &str = "time_on_page";
    pub const EXIT_RATE: &str = "exit_rate";
    pub const AVERAGE_REVENUE: &str = "average_revenue";
    pub const TOTAL_REVENUE: &str = "total_revenue";
}

/// Dimension names (`Dimension` enum of the PHP package).
pub mod dimension {
    pub const PAGE: &str = "event:page";
    pub const HOSTNAME: &str = "event:hostname";
    pub const EVENT_NAME: &str = "event:name";
    pub const GOAL: &str = "event:goal";
    pub const SOURCE: &str = "visit:source";
    pub const REFERRER: &str = "visit:referrer";
    pub const CHANNEL: &str = "visit:channel";
    pub const UTM_SOURCE: &str = "visit:utm_source";
    pub const UTM_MEDIUM: &str = "visit:utm_medium";
    pub const UTM_CAMPAIGN: &str = "visit:utm_campaign";
    pub const UTM_CONTENT: &str = "visit:utm_content";
    pub const UTM_TERM: &str = "visit:utm_term";
    pub const DEVICE: &str = "visit:device";
    pub const BROWSER: &str = "visit:browser";
    pub const BROWSER_VERSION: &str = "visit:browser_version";
    pub const OS: &str = "visit:os";
    pub const OS_VERSION: &str = "visit:os_version";
    pub const COUNTRY: &str = "visit:country";
    pub const COUNTRY_NAME: &str = "visit:country_name";
    pub const REGION: &str = "visit:region";
    pub const REGION_NAME: &str = "visit:region_name";
    pub const CITY: &str = "visit:city";
    pub const CITY_NAME: &str = "visit:city_name";
    pub const ENTRY_PAGE: &str = "visit:entry_page";
    pub const EXIT_PAGE: &str = "visit:exit_page";
    pub const TIME_MINUTE: &str = "time:minute";
    pub const TIME_HOUR: &str = "time:hour";
    pub const TIME_DAY: &str = "time:day";
    pub const TIME_WEEK: &str = "time:week";
    pub const TIME_MONTH: &str = "time:month";

    /// Custom property dimension, e.g. `event:props:plan`.
    #[must_use]
    pub fn property(key: &str) -> String {
        format!("event:props:{key}")
    }
}

/// Date ranges (`DateRange` enum of the PHP package).
pub mod date_range {
    pub const DAY: &str = "day";
    pub const LAST_7_DAYS: &str = "7d";
    pub const LAST_28_DAYS: &str = "28d";
    pub const LAST_30_DAYS: &str = "30d";
    pub const LAST_91_DAYS: &str = "91d";
    pub const MONTH: &str = "month";
    pub const LAST_6_MONTHS: &str = "6mo";
    pub const LAST_12_MONTHS: &str = "12mo";
    pub const YEAR: &str = "year";
    pub const ALL: &str = "all";
}

/// The `metrics-plausible` settings group. Empty values fall back to the `PLAUSIBLE_*` env
/// vars read by [`MetricsPlausibleServiceProvider`] (the PHP migration seeds them from there).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlausibleSettings {
    /// `PLAUSIBLE_API_KEY`.
    pub api_key: String,
    /// Site domain as registered in Plausible. `PLAUSIBLE_SITE_ID`.
    pub site_id: String,
    /// `PLAUSIBLE_BASE_URL`, default `https://plausible.io`.
    pub base_url: String,
}

impl Default for PlausibleSettings {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            site_id: String::new(),
            base_url: "https://plausible.io".into(),
        }
    }
}

impl Settings for PlausibleSettings {
    const GROUP: &'static str = "metrics-plausible";
}

/// A failed call.
#[derive(Debug)]
pub enum PlausibleError {
    MissingApiKey,
    MissingSiteId,
    /// HTTP 401.
    InvalidApiKey,
    /// HTTP 403: the key has no access to this resource.
    Forbidden,
    /// HTTP 429.
    RateLimited,
    Api {
        status: u16,
        message: String,
    },
    Http(client::Error),
}

impl fmt::Display for PlausibleError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingApiKey => f.write_str(
                "Plausible API key is not configured. Set PLAUSIBLE_API_KEY or the api_key setting.",
            ),
            Self::MissingSiteId => f.write_str(
                "Plausible site id is not configured. Set PLAUSIBLE_SITE_ID or the site_id setting.",
            ),
            Self::InvalidApiKey => f.write_str("The provided Plausible API key is invalid."),
            Self::Forbidden => {
                f.write_str("The Plausible API key does not have access to this resource.")
            }
            Self::RateLimited => f.write_str("Plausible API rate limit exceeded. Try again later."),
            Self::Api { status, message } => write!(f, "Plausible API error ({status}): {message}"),
            Self::Http(error) => write!(f, "Plausible request failed: {error}"),
        }
    }
}

impl std::error::Error for PlausibleError {}

pub type Result<T> = std::result::Result<T, PlausibleError>;

/// Stats API v2 query builder.
#[derive(Debug, Clone, Default)]
pub struct StatsQuery {
    site_id: Option<String>,
    metrics: Vec<String>,
    date_range: Option<Value>,
    dimensions: Vec<String>,
    filters: Vec<Value>,
    order_by: Vec<Value>,
    limit: Option<u32>,
    offset: Option<u32>,
    include: Map<String, Value>,
}

impl StatsQuery {
    #[must_use]
    pub fn site(mut self, site_id: &str) -> Self {
        self.site_id = Some(site_id.into());
        self
    }

    #[must_use]
    pub fn metrics(mut self, metrics: &[&str]) -> Self {
        self.metrics.extend(metrics.iter().map(|m| (*m).to_owned()));
        self
    }

    /// `30d`, `month`, ... (see [`date_range`]). Default `30d`.
    #[must_use]
    pub fn date_range(mut self, range: &str) -> Self {
        self.date_range = Some(json!(range));
        self
    }

    /// Custom range, `Y-m-d` dates.
    #[must_use]
    pub fn between(mut self, from: &str, to: &str) -> Self {
        self.date_range = Some(json!([from, to]));
        self
    }

    #[must_use]
    pub fn dimensions(mut self, dimensions: &[&str]) -> Self {
        self.dimensions
            .extend(dimensions.iter().map(|d| (*d).to_owned()));
        self
    }

    /// `[operator, dimension, values]`, e.g. `filter("is", dimension::COUNTRY, &["BR"])`.
    #[must_use]
    pub fn filter(mut self, operator: &str, dimension: &str, values: &[&str]) -> Self {
        self.filters.push(json!([operator, dimension, values]));
        self
    }

    /// A raw filter clause, for `and`, `or` and `not`.
    #[must_use]
    pub fn raw_filter(mut self, clause: Value) -> Self {
        self.filters.push(clause);
        self
    }

    #[must_use]
    pub fn order_by(mut self, field: &str, direction: &str) -> Self {
        self.order_by.push(json!([field, direction]));
        self
    }

    #[must_use]
    pub fn limit(mut self, limit: u32) -> Self {
        self.limit = Some(limit);
        self
    }

    #[must_use]
    pub fn offset(mut self, offset: u32) -> Self {
        self.offset = Some(offset);
        self
    }

    #[must_use]
    pub fn include(mut self, key: &str, value: Value) -> Self {
        self.include.insert(key.into(), value);
        self
    }

    #[must_use]
    pub fn with_imports(self, enabled: bool) -> Self {
        self.include("imports", json!(enabled))
    }

    #[must_use]
    pub fn with_time_labels(self, enabled: bool) -> Self {
        self.include("time_labels", json!(enabled))
    }

    /// The request body, with `default_site` when no site was set.
    ///
    /// # Errors
    ///
    /// [`PlausibleError::MissingSiteId`] without any site.
    pub fn to_value(&self, default_site: &str) -> Result<Value> {
        let site = self.site_id.as_deref().unwrap_or(default_site);
        if site.is_empty() {
            return Err(PlausibleError::MissingSiteId);
        }
        let metrics = if self.metrics.is_empty() {
            vec![metric::VISITORS.to_owned()]
        } else {
            self.metrics.clone()
        };
        let mut payload = json!({
            "site_id": site,
            "metrics": metrics,
            "date_range": self.date_range.clone().unwrap_or_else(|| json!(date_range::LAST_30_DAYS)),
        });
        if !self.dimensions.is_empty() {
            payload["dimensions"] = json!(self.dimensions);
        }
        if !self.filters.is_empty() {
            payload["filters"] = json!(self.filters);
        }
        if !self.order_by.is_empty() {
            payload["order_by"] = json!(self.order_by);
        }
        if self.limit.is_some() || self.offset.is_some() {
            let mut pagination = Map::new();
            if let Some(limit) = self.limit {
                pagination.insert("limit".into(), json!(limit));
            }
            if let Some(offset) = self.offset {
                pagination.insert("offset".into(), json!(offset));
            }
            payload["pagination"] = Value::Object(pagination);
        }
        if !self.include.is_empty() {
            payload["include"] = Value::Object(self.include.clone());
        }
        Ok(payload)
    }
}

/// Numbers stay numbers, numeric strings become numbers, anything else is null.
fn cast(value: Option<&Value>) -> Value {
    match value {
        Some(Value::Number(n)) => Value::Number(n.clone()),
        Some(Value::String(s)) if s.contains('.') => {
            s.parse::<f64>().map_or(Value::Null, Value::from)
        }
        Some(Value::String(s)) => s.parse::<i64>().map_or(Value::Null, Value::from),
        _ => Value::Null,
    }
}

fn names(response: &Value, key: &str) -> Vec<String> {
    response["query"][key]
        .as_array()
        .map(|list| {
            list.iter()
                .map(|v| v.as_str().map_or_else(|| v.to_string(), str::to_owned))
                .collect()
        })
        .unwrap_or_default()
}

fn zip_metrics(names: &[String], values: &Value) -> BTreeMap<String, Value> {
    let values = values.as_array().cloned().unwrap_or_default();
    names
        .iter()
        .enumerate()
        .map(|(i, name)| (name.clone(), cast(values.get(i))))
        .collect()
}

/// Totals of an aggregate query, by metric name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AggregateStats {
    pub metrics: BTreeMap<String, Value>,
}

impl AggregateStats {
    #[must_use]
    pub fn from_response(response: &Value) -> Self {
        Self {
            metrics: zip_metrics(
                &names(response, "metrics"),
                &response["results"][0]["metrics"],
            ),
        }
    }

    #[must_use]
    pub fn get(&self, metric: &str) -> Option<f64> {
        self.metrics.get(metric).and_then(Value::as_f64)
    }

    #[must_use]
    pub fn visitors(&self) -> i64 {
        self.metrics
            .get(metric::VISITORS)
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }

    #[must_use]
    pub fn visits(&self) -> i64 {
        self.metrics
            .get(metric::VISITS)
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }

    #[must_use]
    pub fn pageviews(&self) -> i64 {
        self.metrics
            .get(metric::PAGEVIEWS)
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }

    #[must_use]
    pub fn bounce_rate(&self) -> f64 {
        self.get(metric::BOUNCE_RATE).unwrap_or(0.0)
    }

    #[must_use]
    pub fn visit_duration(&self) -> f64 {
        self.get(metric::VISIT_DURATION).unwrap_or(0.0)
    }
}

/// One result row of a breakdown or timeseries. `label` is the first dimension value.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct StatsRow {
    pub label: String,
    pub dimensions: BTreeMap<String, String>,
    pub metrics: BTreeMap<String, Value>,
}

impl StatsRow {
    #[must_use]
    pub fn collection_from_response(response: &Value) -> Vec<Self> {
        let metric_names = names(response, "metrics");
        let dimension_names = names(response, "dimensions");
        response["results"]
            .as_array()
            .map(|results| {
                results
                    .iter()
                    .filter(|result| result.is_object())
                    .map(|result| {
                        let values = result["dimensions"].as_array().cloned().unwrap_or_default();
                        let text = |i: usize| match values.get(i) {
                            Some(Value::String(s)) => s.clone(),
                            Some(Value::Null) | None => String::new(),
                            Some(other) => other.to_string(),
                        };
                        Self {
                            label: text(0),
                            dimensions: dimension_names
                                .iter()
                                .enumerate()
                                .map(|(i, name)| (name.clone(), text(i)))
                                .collect(),
                            metrics: zip_metrics(&metric_names, &result["metrics"]),
                        }
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    #[must_use]
    pub fn metric(&self, name: &str) -> Option<f64> {
        self.metrics.get(name).and_then(Value::as_f64)
    }

    #[must_use]
    pub fn visitors(&self) -> i64 {
        self.metrics
            .get(metric::VISITORS)
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }

    #[must_use]
    pub fn pageviews(&self) -> i64 {
        self.metrics
            .get(metric::PAGEVIEWS)
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }
}

/// Plausible API client.
#[derive(Debug, Clone, Default)]
pub struct Plausible {
    settings: PlausibleSettings,
}

#[allow(clippy::missing_errors_doc)]
impl Plausible {
    #[must_use]
    pub fn new(settings: PlausibleSettings) -> Self {
        Self { settings }
    }

    /// A client from the stored settings, empty values filled from the `PLAUSIBLE_*` env vars.
    ///
    /// # Errors
    ///
    /// When the settings can't be read.
    pub async fn from_settings() -> laravel::Result<Self> {
        let mut settings = laravel_rust_settings::get::<PlausibleSettings>().await?;
        if let Some(env) = laravel::config::config().get::<PlausibleSettings>() {
            for (value, fallback) in [
                (&mut settings.api_key, &env.api_key),
                (&mut settings.site_id, &env.site_id),
                (&mut settings.base_url, &env.base_url),
            ] {
                if value.is_empty() {
                    value.clone_from(fallback);
                }
            }
        }
        Ok(Self::new(settings))
    }

    #[must_use]
    pub fn settings(&self) -> &PlausibleSettings {
        &self.settings
    }

    /// Raw call. `GET` sends `query`, the others send `body` as JSON. A bare integer response
    /// becomes `{"value": n}`.
    pub async fn request(
        &self,
        method: &str,
        path: &str,
        body: Value,
        query: Vec<(&str, String)>,
    ) -> Result<Value> {
        if self.settings.api_key.is_empty() {
            return Err(PlausibleError::MissingApiKey);
        }
        let http = PendingRequest::new()
            .base_url(self.settings.base_url.trim_end_matches('/'))
            .accept_json()
            .token(&self.settings.api_key);
        let path = format!("/{}", path.trim_start_matches('/'));
        let request = match method.to_ascii_uppercase().as_str() {
            "GET" => http.get(path).query(query),
            "POST" => http.post(path).json(body),
            "PUT" => http.put(path).json(body),
            "DELETE" => http.delete(path).json(body),
            other => {
                return Err(PlausibleError::Api {
                    status: 0,
                    message: format!("Unsupported HTTP method [{other}]."),
                });
            }
        };
        let response = request.send().await.map_err(PlausibleError::Http)?;
        let status = response.status().as_u16();
        let data: Value = response.json().unwrap_or(Value::Null);
        match status {
            401 => return Err(PlausibleError::InvalidApiKey),
            403 => return Err(PlausibleError::Forbidden),
            429 => return Err(PlausibleError::RateLimited),
            _ => {}
        }
        if response.failed() {
            let message = match &data {
                Value::Object(map) if map.get("error").is_some_and(Value::is_string) => {
                    map["error"].as_str().unwrap_or_default().to_owned()
                }
                Value::Object(map) if map.get("errors").is_some_and(Value::is_array) => {
                    map["errors"].to_string()
                }
                _ => response.text().into_owned(),
            };
            return Err(PlausibleError::Api { status, message });
        }
        Ok(match data {
            Value::Number(n) => json!({ "value": n }),
            Value::Object(_) | Value::Array(_) => data,
            _ => json!({}),
        })
    }

    /// A new [`StatsQuery`].
    #[must_use]
    pub fn query(&self) -> StatsQuery {
        StatsQuery::default()
    }

    /// Run a Stats API v2 query, raw response.
    pub async fn run(&self, query: &StatsQuery) -> Result<Value> {
        let body = query.to_value(&self.settings.site_id)?;
        self.request("POST", "/api/v2/query", body, vec![]).await
    }

    pub async fn rows(&self, query: &StatsQuery) -> Result<Vec<StatsRow>> {
        Ok(StatsRow::collection_from_response(&self.run(query).await?))
    }

    fn base(date_range: &str, site: Option<&str>) -> StatsQuery {
        let query = StatsQuery::default().date_range(date_range);
        match site {
            Some(site) => query.site(site),
            None => query,
        }
    }

    /// Totals. Empty `metrics` = visitors, visits, pageviews, bounce rate, visit duration.
    pub async fn aggregate(
        &self,
        metrics: &[&str],
        date_range: &str,
        site: Option<&str>,
    ) -> Result<AggregateStats> {
        let metrics = if metrics.is_empty() {
            &[
                metric::VISITORS,
                metric::VISITS,
                metric::PAGEVIEWS,
                metric::BOUNCE_RATE,
                metric::VISIT_DURATION,
            ][..]
        } else {
            metrics
        };
        let query = Self::base(date_range, site).metrics(metrics);
        Ok(AggregateStats::from_response(&self.run(&query).await?))
    }

    /// Per `interval` (`time:day`, ...). Empty `metrics` = visitors, pageviews.
    pub async fn timeseries(
        &self,
        date_range: &str,
        interval: &str,
        metrics: &[&str],
        site: Option<&str>,
    ) -> Result<Vec<StatsRow>> {
        let metrics = or(metrics, &[metric::VISITORS, metric::PAGEVIEWS]);
        let query = Self::base(date_range, site)
            .metrics(metrics)
            .dimensions(&[interval]);
        self.rows(&query).await
    }

    /// Top values of a dimension. Empty `metrics` = visitors, pageviews.
    pub async fn breakdown(
        &self,
        dimension: &str,
        date_range: &str,
        metrics: &[&str],
        limit: u32,
        site: Option<&str>,
    ) -> Result<Vec<StatsRow>> {
        let metrics = or(metrics, &[metric::VISITORS, metric::PAGEVIEWS]);
        let query = Self::base(date_range, site)
            .metrics(metrics)
            .dimensions(&[dimension])
            .limit(limit);
        self.rows(&query).await
    }

    pub async fn pages(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::PAGE, date_range, &[], limit, None)
            .await
    }

    pub async fn entry_pages(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::ENTRY_PAGE, date_range, &[], limit, None)
            .await
    }

    pub async fn exit_pages(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::EXIT_PAGE, date_range, &[], limit, None)
            .await
    }

    /// Visitors and bounce rate per source.
    pub async fn sources(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        let metrics = [metric::VISITORS, metric::BOUNCE_RATE];
        self.breakdown(dimension::SOURCE, date_range, &metrics, limit, None)
            .await
    }

    pub async fn channels(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::CHANNEL, date_range, &[], limit, None)
            .await
    }

    /// Visitors and percentage per country.
    pub async fn countries(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        let metrics = [metric::VISITORS, metric::PERCENTAGE];
        self.breakdown(dimension::COUNTRY, date_range, &metrics, limit, None)
            .await
    }

    pub async fn regions(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::REGION, date_range, &[], limit, None)
            .await
    }

    pub async fn cities(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::CITY, date_range, &[], limit, None)
            .await
    }

    /// Visitors and percentage per device.
    pub async fn devices(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        let metrics = [metric::VISITORS, metric::PERCENTAGE];
        self.breakdown(dimension::DEVICE, date_range, &metrics, limit, None)
            .await
    }

    pub async fn browsers(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::BROWSER, date_range, &[], limit, None)
            .await
    }

    pub async fn operating_systems(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        self.breakdown(dimension::OS, date_range, &[], limit, None)
            .await
    }

    /// Visitors and bounce rate per `utm_source`, `utm_medium`, ...
    pub async fn utm(&self, param: &str, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        let metrics = [metric::VISITORS, metric::BOUNCE_RATE];
        let dimension = format!("visit:{param}");
        self.breakdown(&dimension, date_range, &metrics, limit, None)
            .await
    }

    /// Visitors, events and conversion rate per goal.
    pub async fn goal_conversions(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        let metrics = [metric::VISITORS, metric::EVENTS, metric::CONVERSION_RATE];
        self.breakdown(dimension::GOAL, date_range, &metrics, limit, None)
            .await
    }

    /// Visitors and events per custom event name.
    pub async fn custom_events(&self, date_range: &str, limit: u32) -> Result<Vec<StatsRow>> {
        let metrics = [metric::VISITORS, metric::EVENTS];
        self.breakdown(dimension::EVENT_NAME, date_range, &metrics, limit, None)
            .await
    }

    fn site_id(&self, site: Option<&str>) -> Result<String> {
        let site = site.unwrap_or(&self.settings.site_id);
        if site.is_empty() {
            return Err(PlausibleError::MissingSiteId);
        }
        Ok(site.to_owned())
    }

    /// Visitors in the last 5 minutes.
    pub async fn realtime_visitors(&self, site: Option<&str>) -> Result<i64> {
        let query = vec![("site_id", self.site_id(site)?)];
        let response = self
            .request("GET", "/api/v1/stats/realtime/visitors", json!({}), query)
            .await?;
        Ok(response["value"].as_i64().unwrap_or(0))
    }

    pub async fn sites(
        &self,
        limit: u32,
        after: Option<&str>,
        before: Option<&str>,
    ) -> Result<Value> {
        let mut query = vec![("limit", limit.to_string())];
        query.extend(after.map(|a| ("after", a.to_owned())));
        query.extend(before.map(|b| ("before", b.to_owned())));
        self.request("GET", "/api/v1/sites", json!({}), query).await
    }

    pub async fn site(&self, site: Option<&str>) -> Result<Value> {
        let path = format!("/api/v1/sites/{}", encode(&self.site_id(site)?));
        self.request("GET", &path, json!({}), vec![]).await
    }

    pub async fn create_site(&self, domain: &str, timezone: Option<&str>) -> Result<Value> {
        let mut body = json!({ "domain": domain });
        if let Some(timezone) = timezone {
            body["timezone"] = json!(timezone);
        }
        self.request("POST", "/api/v1/sites", body, vec![]).await
    }

    pub async fn delete_site(&self, site: Option<&str>) -> Result<Value> {
        let path = format!("/api/v1/sites/{}", encode(&self.site_id(site)?));
        self.request("DELETE", &path, json!({}), vec![]).await
    }

    pub async fn goals(&self, site: Option<&str>) -> Result<Value> {
        let query = vec![("site_id", self.site_id(site)?)];
        self.request("GET", "/api/v1/sites/goals", json!({}), query)
            .await
    }

    pub async fn create_event_goal(&self, event_name: &str, site: Option<&str>) -> Result<Value> {
        let body = json!({ "site_id": self.site_id(site)?, "goal_type": "event", "event_name": event_name });
        self.request("PUT", "/api/v1/sites/goals", body, vec![])
            .await
    }

    pub async fn create_page_goal(&self, page_path: &str, site: Option<&str>) -> Result<Value> {
        let body =
            json!({ "site_id": self.site_id(site)?, "goal_type": "page", "page_path": page_path });
        self.request("PUT", "/api/v1/sites/goals", body, vec![])
            .await
    }

    pub async fn delete_goal(&self, goal_id: &str, site: Option<&str>) -> Result<Value> {
        let body = json!({ "site_id": self.site_id(site)? });
        let path = format!("/api/v1/sites/goals/{}", encode(goal_id));
        self.request("DELETE", &path, body, vec![]).await
    }
}

fn or<'a>(metrics: &'a [&'a str], default: &'a [&'a str]) -> &'a [&'a str] {
    if metrics.is_empty() { default } else { metrics }
}

/// `urlencode()` for a path segment.
fn encode(segment: &str) -> String {
    segment
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' => (b as char).to_string(),
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// Reads the `PLAUSIBLE_*` env vars as the fallback for empty settings.
pub struct MetricsPlausibleServiceProvider;

impl ServiceProvider for MetricsPlausibleServiceProvider {
    fn config(&self, config: &mut Config, env: &Env) {
        let defaults = PlausibleSettings::default();
        config.set(PlausibleSettings {
            api_key: env.get("PLAUSIBLE_API_KEY").unwrap_or_default(),
            site_id: env.get("PLAUSIBLE_SITE_ID").unwrap_or_default(),
            base_url: env.get("PLAUSIBLE_BASE_URL").unwrap_or(defaults.base_url),
        });
    }

    fn register(&self, _app: &mut Registrar) {}
}
