use crate::core::*;
use crate::middleware::auth::session_user;
use crate::utils::*;
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use chrono::{Duration, Utc};
use serde_json::{json, Value};
use std::collections::HashSet;

fn sanitize_signup_role(raw_role: &str) -> &'static str {
    match raw_role.trim().to_lowercase().as_str() {
        "teacher" => "teacher",
        _ => "student",
    }
}

fn extract_client_ip(headers: &HeaderMap) -> String {
    headers
        .get("x-forwarded-for")
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(',').next())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())
        .or_else(|| {
            headers
                .get("x-real-ip")
                .and_then(|v| v.to_str().ok())
                .map(|v| v.trim().to_string())
        })
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "unknown".to_string())
}

fn audit_event(event: &str, details: Value) {
    eprintln!(
        "{}",
        json!({
            "category": "security_audit",
            "event": event,
            "timestamp": Utc::now().to_rfc3339(),
            "details": details
        })
    );
}

pub async fn auth_signup(
    State(state): State<AppState>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let email = body
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let username = body
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let password = body
        .get("password")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string();
    let role = sanitize_signup_role(
        body.get("role")
            .and_then(|v| v.as_str())
            .unwrap_or("student"),
    );

    if email.is_empty() || username.is_empty() || password.len() < 6 {
        return err(StatusCode::BAD_REQUEST, "Invalid input data");
    }

    let hashed = hash_password(&password);
    let id = new_id();
    let created_at = now_iso();

    if let Err(e) = sqlx::query(
        "INSERT INTO users (id, email, username, password, created_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&id)
    .bind(&email)
    .bind(&username)
    .bind(&hashed)
    .bind(&created_at)
    .execute(&state.pg_pool)
    .await
    {
        return internal_err(e);
    }

    let _ = sqlx::query("INSERT INTO profiles (id, email, username, role, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $5)")
        .bind(&id)
        .bind(&email)
        .bind(&username)
        .bind(role)
        .bind(&created_at)
        .execute(&state.pg_pool)
        .await;

    ok(json!({"success": true, "user_id": id}))
}

pub async fn auth_signin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let identifier = body
        .get("identifier")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    let client_ip = extract_client_ip(&headers);
    let user_agent = headers
        .get(axum::http::header::USER_AGENT)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("unknown");
    let now_ts = Utc::now().timestamp();
    let rate_key = format!("{}|{}", client_ip, identifier);
    {
        let mut attempts = match state.auth_attempts.lock() {
            Ok(v) => v,
            Err(_) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "Failed to process request",
                )
            }
        };

        let expiry_threshold = now_ts - state.auth_window_secs;
        let stale_keys: HashSet<String> = attempts
            .iter()
            .filter(|(_, entry)| entry.first_ts < expiry_threshold)
            .map(|(k, _)| k.clone())
            .collect();
        for key in stale_keys {
            attempts.remove(&key);
        }

        if let Some(entry) = attempts.get(&rate_key) {
            if entry.count >= state.max_auth_attempts {
                audit_event(
                    "auth_rate_limited",
                    json!({
                        "identifier": identifier,
                        "client_ip": client_ip,
                        "user_agent": user_agent,
                        "attempt_count": entry.count
                    }),
                );
                return err(
                    StatusCode::TOO_MANY_REQUESTS,
                    "Too many login attempts. Please retry later.",
                );
            }
        }
    }

    let user = match sqlx::query_as::<_, User>(
        "SELECT * FROM users WHERE email=$1 OR username=$1 LIMIT 1",
    )
    .bind(&identifier)
    .fetch_optional(&state.pg_pool)
    .await
    {
        Ok(Some(u)) => u,
        Ok(None) => {
            if let Ok(mut attempts) = state.auth_attempts.lock() {
                let entry = attempts.entry(rate_key.clone()).or_insert(AttemptState {
                    count: 0,
                    first_ts: now_ts,
                });
                if now_ts - entry.first_ts > state.auth_window_secs {
                    entry.count = 0;
                    entry.first_ts = now_ts;
                }
                entry.count += 1;
            }
            audit_event(
                "auth_invalid_identifier",
                json!({
                    "identifier": identifier,
                    "client_ip": client_ip,
                    "user_agent": user_agent
                }),
            );
            return err(StatusCode::UNAUTHORIZED, "Invalid credentials");
        }
        Err(e) => return internal_err(e),
    };

    if !verify_password(password, &user.password) {
        if let Ok(mut attempts) = state.auth_attempts.lock() {
            let entry = attempts.entry(rate_key.clone()).or_insert(AttemptState {
                count: 0,
                first_ts: now_ts,
            });
            if now_ts - entry.first_ts > state.auth_window_secs {
                entry.count = 0;
                entry.first_ts = now_ts;
            }
            entry.count += 1;
        }
        audit_event(
            "auth_invalid_password",
            json!({
                "user_id": user.id,
                "identifier": identifier,
                "client_ip": client_ip,
                "user_agent": user_agent
            }),
        );
        return err(StatusCode::UNAUTHORIZED, "Invalid credentials");
    }
    if let Ok(mut attempts) = state.auth_attempts.lock() {
        attempts.remove(&rate_key);
    }

    let token = new_id();
    let hash = token_hash(&token);
    let expires = (Utc::now() + Duration::hours(state.session_ttl_hours)).to_rfc3339();

    let _ = state
        .db
        .query_unpaged(
            "INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)",
            (hash, &user.id, expires),
        )
        .await;

    ok(json!({
        "success": true,
        "session": { "token": token, "user_id": user.id },
        "user": { "id": user.id, "email": user.email, "username": user.username }
    }))
}

pub async fn auth_session(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    match session_user(&state, &headers).await {
        Some(u) => ok(json!({"success": true, "user": u})),
        None => err(StatusCode::UNAUTHORIZED, "Not signed in"),
    }
}

pub async fn auth_signout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let token = get_token(&headers);
    if !token.is_empty() {
        let hash = token_hash(&token);
        let _ = state
            .db
            .query_unpaged("DELETE FROM sessions WHERE token_hash=?", (hash,))
            .await;
    }
    ok(json!({"success": true}))
}
