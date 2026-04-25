use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use sqlx::Row as SqlxRow;
use crate::core::*;
use crate::utils::*;
use crate::middleware::auth::{session_user, get_profile as fetch_profile};

pub async fn profile_by_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = fetch_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    
    if reqp.role != "teacher" && reqp.role != "admin" && reqp.id != id { 
        return err(StatusCode::FORBIDDEN, "Access denied"); 
    }
    
    let Some(p) = fetch_profile(&state, &id).await else { return ok(json!({"data": Value::Null})); };
    ok(json!({"data": p}))
}

pub async fn profile_link_rfid(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = fetch_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    
    if reqp.role != "admin" && u.id != id { return err(StatusCode::FORBIDDEN, "Access denied"); }
    
    let Some(target_profile) = fetch_profile(&state, &id).await else { return err(StatusCode::NOT_FOUND, "Profile not found"); };
    let rfid = body.get("rfid_uid").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    
    if rfid.is_empty() { return err(StatusCode::BAD_REQUEST, "RFID UID is required"); }
    
    if let Some(old_rfid) = target_profile.rfid_uid {
        let _ = state.db.query_unpaged("DELETE FROM profiles_by_rfid WHERE rfid_uid=?", (old_rfid,)).await;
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

    let _ = state.db.query_unpaged("INSERT INTO profiles_by_rfid (rfid_uid, id, role) VALUES (?, ?, ?)", (rfid, &id, &target_profile.role)).await;
    ok(json!({"ok": true}))
}

pub async fn profile_update_meta(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = fetch_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "admin" && u.id != id { return err(StatusCode::FORBIDDEN, "Access denied"); }

    let about_me = body.get("about_me").and_then(|v| v.as_str());
    let degrees = body.get("degrees").and_then(|v| v.as_str());
    let resume_url = body.get("resume_url").and_then(|v| v.as_str());
    let payout_details = body.get("payout_details").and_then(|v| v.as_str());

    let updated_at = now_iso();
    if let Some(am) = about_me {
        let _ = sqlx::query("UPDATE profiles SET about_me=$1, updated_at=$2 WHERE id=$3").bind(am).bind(&updated_at).bind(&id).execute(&state.pg_pool).await;
    }
    if let Some(deg) = degrees {
        let _ = sqlx::query("UPDATE profiles SET degrees=$1, updated_at=$2 WHERE id=$3").bind(deg).bind(&updated_at).bind(&id).execute(&state.pg_pool).await;
    }
    if let Some(res) = resume_url {
        let _ = sqlx::query("UPDATE profiles SET resume_url=$1, updated_at=$2 WHERE id=$3").bind(res).bind(&updated_at).bind(&id).execute(&state.pg_pool).await;
    }
    if let Some(pay) = payout_details {
        let _ = sqlx::query("UPDATE profiles SET payout_details=$1, updated_at=$2 WHERE id=$3").bind(pay).bind(&updated_at).bind(&id).execute(&state.pg_pool).await;
    }
    
    ok(json!({"ok": true}))
}

pub async fn list_all_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = fetch_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "admin" { return err(StatusCode::FORBIDDEN, "Only admins can view all profiles"); }

    let rows = match sqlx::query("SELECT * FROM profiles").fetch_all(&state.pg_pool).await {
        Ok(v) => v,
        Err(e) => return internal_err(e),
    };

    let mut data = Vec::new();
    for row in rows {
        let id: String = row.get("id");
        let role: String = row.get("role");
        
        let mut attendance_percentage: Option<f64> = None;
        let query = if role == "student" { "SELECT status FROM attendance WHERE student_id=?" } else { "SELECT status FROM teacher_attendance WHERE teacher_id=?" };
        
        if let Ok(att_res) = state.db.query_unpaged(query, (&id,)).await {
            if let Some(att_rows) = att_res.rows {
                let total = att_rows.len() as f64;
                if total > 0.0 {
                    let mut present = 0.0;
                    for r in att_rows {
                        if let Ok((status,)) = r.into_typed::<(String,)>() {
                            if status == "present" { present += 1.0; }
                        }
                    }
                    attendance_percentage = Some((present / total) * 100.0);
                }
            }
        }

        data.push(json!({
            "id": id,
            "email": row.get::<String, _>("email"),
            "username": row.get::<Option<String>, _>("username"),
            "role": role,
            "attendance_percentage": attendance_percentage
        }));
    }
    ok(json!({"data": data}))
}
