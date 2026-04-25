use axum::{
    body::Bytes,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    Json,
};
use serde_json::{json, Value};
use crate::core::*;
use crate::utils::*;
use crate::middleware::auth::session_user;

pub async fn list_resources(
    State(state): State<AppState>, 
    _headers: HeaderMap, 
    Query(q): Query<std::collections::HashMap<String, String>>
) -> impl IntoResponse {
    let field = q.get("field").cloned().unwrap_or_default();
    let semester = q.get("semester").cloned().unwrap_or_default();
    let section = q.get("section").cloned().unwrap_or_default();

    let Some((f, sem, sec)) = normalize_class_triplet(&field, &semester, &section) else {
        return err(StatusCode::BAD_REQUEST, "Invalid class parameters");
    };

    let res = match state.db.execute_unpaged(&state.list_resources_stmt, (f, sem, sec)).await {
        Ok(r) => r,
        Err(e) => return internal_err(e),
    };

    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok(resource) = row.into_typed::<Resource>() {
                data.push(resource);
            }
        }
    }
    ok(json!({"data": data}))
}

pub async fn upload_resource_pdf(
    State(_state): State<AppState>,
    _headers: HeaderMap,
    _body: Bytes,
) -> impl IntoResponse {
    // S3 upload logic would go here
    ok(json!({"file_url": "https://s3.aws.com/temp-resource.pdf"}))
}

pub async fn create_resource(
    State(state): State<AppState>, 
    headers: HeaderMap, 
    Json(body): Json<Value>
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    
    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let field = body.get("field_of_study").and_then(|v| v.as_str()).unwrap_or("");
    let semester = body.get("semester").and_then(|v| v.as_str()).unwrap_or("");
    let section = body.get("section").and_then(|v| v.as_str()).unwrap_or("");
    
    let Some((f, sem, sec)) = normalize_class_triplet(field, semester, section) else {
        return err(StatusCode::BAD_REQUEST, "Invalid class parameters");
    };

    let id = new_id();
    let created_at = now_iso();
    let file_url = body.get("file_url").and_then(|v| v.as_str()).unwrap_or("").to_string();
    let res_type = body.get("type").and_then(|v| v.as_str()).unwrap_or("note").to_string();
    let subject = body.get("subject").and_then(|v| v.as_str()).unwrap_or("").to_string();

    if let Err(e) = state.db.execute_unpaged(&state.insert_resource_stmt, (
        f, sem, sec, &created_at, &id, &title, &file_url, &res_type, &u.id, "", &subject
    )).await {
        return internal_err(e);
    }

    ok(json!({"ok": true, "id": id}))
}
