use crate::core::*;
use crate::utils::*;
use axum::{
    http::{HeaderMap, StatusCode},
    Json,
};
use chrono::{DateTime, Utc};
use serde_json::Value;

pub async fn session_user(state: &AppState, headers: &HeaderMap) -> Option<User> {
    let token = get_token(headers);
    if token.is_empty() {
        return None;
    }
    let hash = token_hash(&token);

    let res = state
        .db
        .execute_unpaged(&state.session_user_stmt, (hash.clone(),))
        .await
        .ok()?;
    let row = res.rows?.into_iter().next()?;
    let (user_id, expires_at) = row.into_typed::<(String, String)>().ok()?;
    let expiry = DateTime::parse_from_rfc3339(&expires_at)
        .ok()?
        .with_timezone(&Utc);
    if expiry <= Utc::now() {
        let _ = state
            .db
            .query_unpaged("DELETE FROM sessions WHERE token_hash=?", (hash,))
            .await;
        return None;
    }

    let user_res = state
        .db
        .execute_unpaged(&state.user_by_id_stmt, (user_id,))
        .await
        .ok()?;
    let user_row = user_res.rows?.into_iter().next()?;
    user_row.into_typed::<User>().ok()
}

pub async fn get_profile(state: &AppState, user_id: &str) -> Option<Profile> {
    let res = state
        .db
        .execute_unpaged(&state.get_profile_stmt, (user_id.to_string(),))
        .await
        .ok()?;
    let row = res.rows?.into_iter().next()?;
    row.into_typed::<Profile>().ok()
}

pub async fn require_auth(
    state: &AppState,
    headers: &HeaderMap,
) -> Result<(User, Profile), (StatusCode, Json<Value>)> {
    let Some(u) = session_user(state, headers).await else {
        return Err(err(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };
    let Some(p) = get_profile(state, &u.id).await else {
        return Err(err(StatusCode::UNAUTHORIZED, "Profile not found"));
    };
    Ok((u, p))
}
