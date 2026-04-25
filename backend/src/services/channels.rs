use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use crate::core::*;

pub async fn list_channels(
    State(state): State<AppState>, _headers: HeaderMap
) -> impl IntoResponse {
    ok(json!({"data": []}))
}

pub async fn list_messages(
    State(state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>
) -> impl IntoResponse {
    ok(json!({"data": []}))
}

pub async fn post_message(
    State(state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>, Json(_body): Json<Value>
) -> impl IntoResponse {
    ok(json!({"ok": true}))
}
