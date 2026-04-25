use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use crate::core::*;

pub async fn matrix_register(
    State(_state): State<AppState>, Json(_body): Json<Value>
) -> impl IntoResponse {
    ok(json!({"ok": true, "user_id": "@user:matrix.org"}))
}
