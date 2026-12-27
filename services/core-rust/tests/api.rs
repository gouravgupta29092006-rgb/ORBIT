use axum::{
    body::{to_bytes, Body},
    http::{header, HeaderValue, Request, StatusCode},
};
use orbit_core::{migrate, router, AppState};
use sqlx::sqlite::SqlitePoolOptions;
use tower::ServiceExt;

async fn test_state() -> AppState {
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect("sqlite::memory:")
        .await
        .unwrap();
    migrate(&pool).await.unwrap();
    AppState {
        pool,
        bind: "127.0.0.1:8080".parse().unwrap(),
        origin: HeaderValue::from_static("http://127.0.0.1:5173"),
        api_token: Some("test-token-with-at-least-32-bytes".into()),
    }
}

#[tokio::test]
async fn health_and_status_are_available() {
    let app = router(test_state().await);
    for path in [
        "/api/v1/health",
        "/api/v1/system/status",
        "/api/v1/agents/status",
    ] {
        let response = app
            .clone()
            .oneshot(Request::get(path).body(Body::empty()).unwrap())
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
    }
}

#[tokio::test]
async fn config_requires_token() {
    let app = router(test_state().await);
    let request = || Request::get("/api/v1/system/config");
    let response = app
        .clone()
        .oneshot(request().body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    let response = app
        .oneshot(
            request()
                .header(
                    header::AUTHORIZATION,
                    "Bearer test-token-with-at-least-32-bytes",
                )
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let bytes = to_bytes(response.into_body(), 4096).await.unwrap();
    let config: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(config["mode"], "paper");
}

#[tokio::test]
async fn migration_is_idempotent_and_cors_is_restricted() {
    let state = test_state().await;
    migrate(&state.pool).await.unwrap();
    let response = router(state)
        .oneshot(
            Request::get("/api/v1/health")
                .header(header::ORIGIN, "https://example.com")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_ne!(
        response.headers().get(header::ACCESS_CONTROL_ALLOW_ORIGIN),
        Some(&HeaderValue::from_static("https://example.com"))
    );
}

#[tokio::test]
async fn health_reports_closed_database() {
    let state = test_state().await;
    state.pool.close().await;
    let response = router(state)
        .oneshot(Request::get("/api/v1/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::SERVICE_UNAVAILABLE);
}
