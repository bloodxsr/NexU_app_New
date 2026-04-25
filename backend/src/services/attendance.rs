use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use sqlx::Row;
use crate::core::*;
use crate::utils::*;
use crate::middleware::auth::session_user;

pub async fn teacher_attendance_rfid_log(
    State(state): State<AppState>, Json(body): Json<Value>
) -> impl IntoResponse {
    let uid = body.get("uid").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let date = body.get("date").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if uid.is_empty() || date.is_empty() { return err(StatusCode::BAD_REQUEST, "uid and date required"); }
    
    let teacher_id = match sqlx::query(
        "SELECT id FROM profiles WHERE rfid_uid=$1 AND role='teacher' LIMIT 1",
    )
    .bind(&uid)
    .fetch_optional(&state.pg_pool)
    .await
    {
        Ok(Some(row)) => match row.try_get::<String, _>("id") {
            Ok(v) => v,
            Err(_) => return err(StatusCode::NOT_FOUND, "Unregistered Tag"),
        },
        Ok(None) => return err(StatusCode::NOT_FOUND, "Unregistered Tag"),
        Err(e) => return internal_err(e),
    };
    let created_at = now_iso();
    let _ = state.db.query_unpaged("INSERT INTO teacher_attendance (teacher_id, date, status, updated_by, created_at, updated_at) VALUES (?, ?, 'present', 'hardware', ?, ?)", (&teacher_id, &date, &created_at, &created_at)).await;
    ok(json!({"ok": true}))
}

pub async fn teacher_attendance_update(
    State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let date = body.get("date").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let status = body.get("status").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if date.is_empty() || status.is_empty() { return err(StatusCode::BAD_REQUEST, "Required fields missing"); }
    
    let updated = now_iso();
    let _ = state.db.query_unpaged("INSERT INTO teacher_attendance (teacher_id, date, status, updated_by, created_at, updated_at) VALUES (?, ?, ?, 'manual', ?, ?)", (&u.id, &date, &status, &updated, &updated)).await;
    ok(json!({"ok": true}))
}

pub async fn teacher_attendance_get(
    State(state): State<AppState>, headers: HeaderMap, Path(tid): Path<String>
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if u.id != tid { return err(StatusCode::FORBIDDEN, "Access Denied"); }

    let res = match state.db.query_unpaged("SELECT teacher_id, date, status, updated_by, created_at, updated_at FROM teacher_attendance WHERE teacher_id=?", (tid.to_string(),)).await {
        Ok(r) => r,
        Err(e) => return internal_err(e)
    };
    
    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok((_tid, date, status, updated_by, created, updated)) = row.into_typed::<(String, String, String, Option<String>, String, String)>() {
                data.push(json!({"id": format!("{}-{}", tid, &date), "teacher_id": tid, "date": date, "status": status, "updated_by": updated_by, "created_at": created, "updated_at": updated}));
            }
        }
    }
    ok(json!({"data": data}))
}
