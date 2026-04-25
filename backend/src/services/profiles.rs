use crate::core::*;
use crate::middleware::auth::{get_profile as fetch_profile, session_user};
use crate::utils::*;
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use futures::stream::{self, StreamExt};
use serde_json::{json, Value};
use sqlx::Row as SqlxRow;

#[derive(Clone)]
struct AttendanceSummary {
    present_count: i64,
    total_count: i64,
    attendance_percentage: Option<f64>,
}

async fn attendance_summary_for_profile(
    state: &AppState,
    id: &str,
    role: &str,
) -> AttendanceSummary {
    let query = if role == "student" {
        "SELECT status FROM attendance WHERE student_id=?"
    } else {
        "SELECT status FROM teacher_attendance WHERE teacher_id=?"
    };

    let att_res = match state.db.query_unpaged(query, (id,)).await {
        Ok(v) => v,
        Err(_) => {
            return AttendanceSummary {
                present_count: 0,
                total_count: 0,
                attendance_percentage: None,
            }
        }
    };
    let Some(att_rows) = att_res.rows else {
        return AttendanceSummary {
            present_count: 0,
            total_count: 0,
            attendance_percentage: None,
        };
    };
    let total_count = att_rows.len() as i64;
    if total_count == 0 {
        return AttendanceSummary {
            present_count: 0,
            total_count: 0,
            attendance_percentage: None,
        };
    }
    let present_count = att_rows
        .into_iter()
        .filter_map(|r| r.into_typed::<(String,)>().ok())
        .filter(|(status,)| status == "present")
        .count() as i64;
    let attendance_percentage = Some((present_count as f64 / total_count as f64) * 100.0);
    AttendanceSummary {
        present_count,
        total_count,
        attendance_percentage,
    }
}

pub async fn profile_by_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = fetch_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };

    if reqp.role != "teacher" && reqp.role != "admin" && reqp.id != id {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }

    let Some(p) = fetch_profile(&state, &id).await else {
        return ok(json!({"data": Value::Null}));
    };
    ok(json!({"data": p}))
}

pub async fn profile_link_rfid(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = fetch_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };

    if reqp.role != "admin" && u.id != id {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }

    let Some(target_profile) = fetch_profile(&state, &id).await else {
        return err(StatusCode::NOT_FOUND, "Profile not found");
    };
    let rfid = body
        .get("rfid_uid")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();

    if rfid.is_empty() {
        return err(StatusCode::BAD_REQUEST, "RFID UID is required");
    }

    if let Some(old_rfid) = target_profile.rfid_uid {
        let _ = state
            .db
            .query_unpaged("DELETE FROM profiles_by_rfid WHERE rfid_uid=?", (old_rfid,))
            .await;
    }

    let updated_at = now_iso();
    if let Err(e) = sqlx::query("UPDATE profiles SET rfid_uid=$1, updated_at=$2 WHERE id=$3")
        .bind(&rfid)
        .bind(&updated_at)
        .bind(&id)
        .execute(&state.pg_pool)
        .await
    {
        return internal_err(e);
    }

    let _ = state
        .db
        .query_unpaged(
            "INSERT INTO profiles_by_rfid (rfid_uid, id, role) VALUES (?, ?, ?)",
            (rfid, &id, &target_profile.role),
        )
        .await;
    ok(json!({"ok": true}))
}

pub async fn profile_update_meta(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = fetch_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" && u.id != id {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }

    let about_me = body.get("about_me").and_then(|v| v.as_str());
    let degrees = body.get("degrees").and_then(|v| v.as_str());
    let resume_url = body.get("resume_url").and_then(|v| v.as_str());
    let payout_details = body.get("payout_details").and_then(|v| v.as_str());

    let updated_at = now_iso();
    if let Some(am) = about_me {
        let _ = sqlx::query("UPDATE profiles SET about_me=$1, updated_at=$2 WHERE id=$3")
            .bind(am)
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }
    if let Some(deg) = degrees {
        let _ = sqlx::query("UPDATE profiles SET degrees=$1, updated_at=$2 WHERE id=$3")
            .bind(deg)
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }
    if let Some(res) = resume_url {
        let _ = sqlx::query("UPDATE profiles SET resume_url=$1, updated_at=$2 WHERE id=$3")
            .bind(res)
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }
    if let Some(pay) = payout_details {
        let _ = sqlx::query("UPDATE profiles SET payout_details=$1, updated_at=$2 WHERE id=$3")
            .bind(pay)
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }

    ok(json!({"ok": true}))
}

pub async fn list_all_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = fetch_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only admins can view all profiles");
    }
    {
        let now_ts = chrono::Utc::now().timestamp();
        let rate_key = format!("heavy_endpoint:profiles.list_all:{}", u.id);
        let mut attempts = match state.auth_attempts.lock() {
            Ok(v) => v,
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to process request",
                )
            }
        };
        let entry = attempts.entry(rate_key).or_insert(AttemptState {
            count: 0,
            first_ts: now_ts,
        });
        if now_ts - entry.first_ts > state.auth_window_secs {
            entry.count = 0;
            entry.first_ts = now_ts;
        }
        entry.count += 1;
        if entry.count > 60 {
            eprintln!(
                "{}",
                json!({
                    "category": "security_audit",
                    "event": "heavy_endpoint_rate_limited",
                    "timestamp": chrono::Utc::now().to_rfc3339(),
                    "details": {
                        "endpoint": "profiles.list_all",
                        "user_id": u.id,
                        "attempt_count": entry.count
                    }
                })
            );
            return err(
                StatusCode::TOO_MANY_REQUESTS,
                "Too many dashboard requests. Please retry shortly.",
            );
        }
    }

    let rows = match sqlx::query(
        "SELECT p.id, p.email, p.username, p.role, s.present_count, s.total_count, s.attendance_percentage \
         FROM profiles p \
         LEFT JOIN profile_attendance_summary s ON s.profile_id = p.id",
    )
        .fetch_all(&state.pg_pool)
        .await
    {
        Ok(v) => v,
        Err(e) => return internal_err(e),
    };

    let base_profiles: Vec<(String, String, Option<String>, String, Option<f64>)> = rows
        .into_iter()
        .map(|row| {
            (
                row.get::<String, _>("id"),
                row.get::<String, _>("email"),
                row.get::<Option<String>, _>("username"),
                row.get::<String, _>("role"),
                row.get::<Option<f64>, _>("attendance_percentage"),
            )
        })
        .collect();

    let data: Vec<Value> = stream::iter(base_profiles)
        .map(|(id, email, username, role, cached_attendance_percentage)| {
            let state = state.clone();
            async move {
                let attendance_percentage = if let Some(cached) = cached_attendance_percentage {
                    Some(cached)
                } else {
                    let summary = attendance_summary_for_profile(&state, &id, &role).await;
                    let updated_at = now_iso();
                    let _ = sqlx::query(
                        "INSERT INTO profile_attendance_summary (profile_id, role, present_count, total_count, attendance_percentage, updated_at) \
                         VALUES ($1, $2, $3, $4, $5, $6) \
                         ON CONFLICT (profile_id) DO UPDATE SET \
                            role = EXCLUDED.role, \
                            present_count = EXCLUDED.present_count, \
                            total_count = EXCLUDED.total_count, \
                            attendance_percentage = EXCLUDED.attendance_percentage, \
                            updated_at = EXCLUDED.updated_at",
                    )
                    .bind(&id)
                    .bind(&role)
                    .bind(summary.present_count)
                    .bind(summary.total_count)
                    .bind(summary.attendance_percentage)
                    .bind(&updated_at)
                    .execute(&state.pg_pool)
                    .await;
                    summary.attendance_percentage
                };
                json!({
                    "id": id,
                    "email": email,
                    "username": username,
                    "role": role,
                    "attendance_percentage": attendance_percentage
                })
            }
        })
        .buffer_unordered(16)
        .collect()
        .await;

    ok(json!({"data": data}))
}
