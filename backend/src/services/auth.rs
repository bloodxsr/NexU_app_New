use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use crate::core::*;
use crate::utils::*;
use crate::middleware::auth::session_user;

pub async fn auth_signup(
    State(state): State<AppState>, Json(body): Json<Value>
) -> impl IntoResponse {
    let email = body.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let username = body.get("username").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let role = body.get("role").and_then(|v| v.as_str()).unwrap_or("student").to_string();

    if email.is_empty() || username.is_empty() || password.len() < 6 {
        return err(StatusCode::BAD_REQUEST, "Invalid input data");
    }

    let hashed = hash_password(&password);
    let id = new_id();
    let created_at = now_iso();

    if let Err(e) = sqlx::query("INSERT INTO users (id, email, username, password, created_at) VALUES ($1, $2, $3, $4, $5)")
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
        .bind(&role)
        .bind(&created_at)
        .execute(&state.pg_pool)
        .await;

    ok(json!({"success": true, "user_id": id}))
}

pub async fn auth_signin(
    State(state): State<AppState>, Json(body): Json<Value>
) -> impl IntoResponse {
    let identifier = body.get("identifier").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");

    let user = match sqlx::query_as::<_, User>("SELECT * FROM users WHERE email=$1 OR username=$1 LIMIT 1")
        .bind(&identifier)
        .fetch_optional(&state.pg_pool)
        .await
    {
        Ok(Some(u)) => u,
        Ok(None) => return err(StatusCode::UNAUTHORIZED, "Invalid credentials"),
        Err(e) => return internal_err(e),
    };

    if !verify_password(password, &user.password) {
        return err(StatusCode::UNAUTHORIZED, "Invalid credentials");
    }

    let token = new_id();
    let hash = token_hash(&token);
    let expires = now_iso();

    let _ = state.db.query_unpaged("INSERT INTO sessions (token_hash, user_id, expires_at) VALUES (?, ?, ?)", (hash, &user.id, expires)).await;

    ok(json!({
        "success": true,
        "session": { "token": token, "user_id": user.id },
        "user": { "id": user.id, "email": user.email, "username": user.username }
    }))
}

pub async fn auth_session(
    State(state): State<AppState>, headers: HeaderMap
) -> impl IntoResponse {
    match session_user(&state, &headers).await {
        Some(u) => ok(json!({"success": true, "user": u})),
        None => err(StatusCode::UNAUTHORIZED, "Not signed in"),
    }
}

pub async fn auth_signout(
    State(state): State<AppState>, headers: HeaderMap
) -> impl IntoResponse {
    let token = get_token(&headers);
    if !token.is_empty() {
        let hash = token_hash(&token);
        let _ = state.db.query_unpaged("DELETE FROM sessions WHERE token_hash=?", (hash,)).await;
    }
    ok(json!({"success": true}))
}
