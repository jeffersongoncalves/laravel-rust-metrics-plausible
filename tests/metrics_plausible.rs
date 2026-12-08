use laravel::config::Env;
use laravel::http::client;
use laravel::testing::prelude::*;
use laravel_rust_metrics_plausible::{
    Plausible, PlausibleError, PlausibleSettings, StatsQuery, date_range, dimension, metric,
};
use serde_json::{Value, json};

fn plausible() -> Plausible {
    Plausible::new(PlausibleSettings {
        api_key: "key".into(),
        site_id: "example.com".into(),
        ..PlausibleSettings::default()
    })
}

fn app() -> Application {
    Application::configure()
        .replace_env(Env::default())
        .create()
}

#[test]
fn builds_the_query_body() {
    let body = StatsQuery::default()
        .metrics(&[metric::VISITORS, metric::BOUNCE_RATE])
        .between("2026-01-01", "2026-01-31")
        .dimensions(&[&dimension::property("plan")])
        .filter("is", dimension::COUNTRY, &["BR"])
        .order_by(metric::VISITORS, "desc")
        .limit(5)
        .with_imports(true)
        .to_value("example.com")
        .unwrap();
    assert_eq!(
        body,
        json!({
            "site_id": "example.com",
            "metrics": ["visitors", "bounce_rate"],
            "date_range": ["2026-01-01", "2026-01-31"],
            "dimensions": ["event:props:plan"],
            "filters": [["is", "visit:country", ["BR"]]],
            "order_by": [["visitors", "desc"]],
            "pagination": {"limit": 5},
            "include": {"imports": true},
        })
    );
    let minimal = StatsQuery::default().to_value("a.com").unwrap();
    assert_eq!(minimal["metrics"], json!(["visitors"]));
    assert_eq!(minimal["date_range"], "30d");
    assert!(matches!(
        StatsQuery::default().to_value(""),
        Err(PlausibleError::MissingSiteId)
    ));
}

#[tokio::test]
async fn aggregate_and_breakdown_parse_the_v2_response() {
    app()
        .scope(async || {
            let http = client::fake().with(
                "*",
                json!({
                    "results": [
                        {"dimensions": ["/"], "metrics": [10, "2.5"]},
                        {"dimensions": ["/blog"], "metrics": [3, null]}
                    ],
                    "query": {"metrics": ["visitors", "bounce_rate"], "dimensions": ["event:page"]}
                }),
            );
            let p = plausible();
            let stats = p
                .aggregate(
                    &[metric::VISITORS, metric::BOUNCE_RATE],
                    date_range::MONTH,
                    None,
                )
                .await
                .unwrap();
            assert_eq!(stats.visitors(), 10);
            assert!((stats.bounce_rate() - 2.5).abs() < f64::EPSILON);

            let rows = p.pages(date_range::LAST_7_DAYS, 10).await.unwrap();
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1].label, "/blog");
            assert_eq!(rows[1].dimensions["event:page"], "/blog");
            assert_eq!(rows[1].metrics["bounce_rate"], Value::Null);

            let sent = http.sent();
            assert!(sent[0].url().ends_with("/api/v2/query"));
            assert_eq!(sent[0].header("authorization"), Some("Bearer key"));
            let body = sent[1].json::<Value>().unwrap();
            assert_eq!(body["dimensions"], json!(["event:page"]));
            assert_eq!(body["pagination"], json!({"limit": 10}));
            assert_eq!(body["site_id"], "example.com");
        })
        .await;
}

#[tokio::test]
async fn realtime_sites_and_errors() {
    app()
        .scope(async || {
            let _http = client::fake().with("*", json!(7));
            assert_eq!(plausible().realtime_visitors(None).await.unwrap(), 7);

            let _http = client::fake().with("*", client::response().status(401).json(json!({})));
            assert!(matches!(
                plausible().sites(10, None, None).await,
                Err(PlausibleError::InvalidApiKey)
            ));

            let _http = client::fake().with(
                "*",
                client::response()
                    .status(400)
                    .json(json!({"error": "bad metric"})),
            );
            let error = plausible().run(&StatsQuery::default()).await.unwrap_err();
            assert_eq!(error.to_string(), "Plausible API error (400): bad metric");

            assert!(matches!(
                Plausible::default().sites(1, None, None).await,
                Err(PlausibleError::MissingApiKey)
            ));
        })
        .await;
}
