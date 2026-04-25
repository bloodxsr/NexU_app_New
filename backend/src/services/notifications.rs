use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use crate::core::*;

pub async fn list_notifications(
    State(state): State<AppState>, _headers: HeaderMap
) -> impl IntoResponse {
    ok(json!({"data": []}))
}

pub async fn create_notification(
    State(state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>
) -> impl IntoResponse {
    ok(json!({"ok": true}))
}
