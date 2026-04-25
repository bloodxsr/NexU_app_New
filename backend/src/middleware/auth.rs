use axum::{
    http::{HeaderMap, StatusCode},
    Json,
};
use serde_json::Value;
use crate::core::*;
use crate::utils::*;

pub async fn session_user(state: &AppState, headers: &HeaderMap) -> Option<User> {
    let token = get_token(headers);
    if token.is_empty() { return None; }
    let hash = token_hash(&token);
    
    let res = state.db.execute_unpaged(&state.session_user_stmt, (hash,)).await.ok()?;
    let row = res.rows?.into_iter().next()?;
    let (user_id, _expires_at) = row.into_typed::<(String, String)>().ok()?;
    
    let user_res = state.db.execute_unpaged(&state.user_by_id_stmt, (user_id,)).await.ok()?;
    let user_row = user_res.rows?.into_iter().next()?;
    user_row.into_typed::<User>().ok()
}

pub async fn get_profile(state: &AppState, user_id: &str) -> Option<Profile> {
    let res = state.db.execute_unpaged(&state.get_profile_stmt, (user_id.to_string(),)).await.ok()?;
    let row = res.rows?.into_iter().next()?;
    row.into_typed::<Profile>().ok()
}

pub async fn require_auth(state: &AppState, headers: &HeaderMap) -> Result<(User, Profile), (StatusCode, Json<Value>)> {
    let Some(u) = session_user(state, headers).await else {
        return Err(err(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };
    let Some(p) = get_profile(state, &u.id).await else {
        return Err(err(StatusCode::UNAUTHORIZED, "Profile not found"));
    };
    Ok((u, p))
}
