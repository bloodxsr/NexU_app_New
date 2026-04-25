mod core;
mod db;
mod middleware;
mod services;
mod utils;

use crate::core::AppState;
use crate::services::*;
use axum::{
    extract::DefaultBodyLimit,
    http::{HeaderName, HeaderValue, Method, StatusCode},
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use serde_json::json;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use tower_http::cors::{AllowOrigin, CorsLayer};
use tower_http::services::ServeDir;
use tower_http::set_header::SetResponseHeaderLayer;

fn build_cors_layer() -> CorsLayer {
    let configured = std::env::var("CORS_ALLOWED_ORIGINS").unwrap_or_default();
    let parsed: Vec<HeaderValue> = configured
        .split(',')
        .map(str::trim)
        .filter(|origin| !origin.is_empty())
        .filter_map(|origin| HeaderValue::from_str(origin).ok())
        .collect();

    let allow_origin = if parsed.iter().any(|origin| origin.as_bytes() == b"*") {
        AllowOrigin::any()
    } else if parsed.is_empty() {
        let localhost = HeaderValue::from_static("http://localhost:5173");
        let loopback = HeaderValue::from_static("http://127.0.0.1:5173");
        AllowOrigin::list(vec![localhost, loopback])
    } else {
        AllowOrigin::list(parsed)
    };

    CorsLayer::new()
        .allow_origin(allow_origin)
        .allow_methods([
            Method::GET,
            Method::POST,
            Method::PUT,
            Method::PATCH,
            Method::DELETE,
            Method::OPTIONS,
        ])
        .allow_headers([
            axum::http::header::CONTENT_TYPE,
            axum::http::header::AUTHORIZATION,
            axum::http::header::ACCEPT,
            HeaderName::from_static("x-session-token"),
            HeaderName::from_static("x-rfid-token"),
        ])
}

fn max_body_bytes() -> usize {
    std::env::var("MAX_API_BODY_BYTES")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .filter(|v| *v > 0)
        .unwrap_or(20 * 1024 * 1024)
}

async fn healthz() -> (StatusCode, Json<serde_json::Value>) {
    (
        StatusCode::OK,
        Json(json!({
            "success": true,
            "status": "ok"
        })),
    )
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Init Infrastructure
    let (uploads_dir, resource_uploads_dir) = db::init_directories().await?;
    let (s3_client, bucket_name) = db::init_s3(&resource_uploads_dir).await?;
    let (meili_url, meili_api_key, res_idx, stud_idx) = db::init_meilisearch().await?;
    let pg_pool = db::init_postgres().await?;
    let db_session = db::init_scylla(&pg_pool).await?;

    // 2. Prepare Statements (Optimization)
    let get_profile_stmt = db_session
        .prepare("SELECT * FROM profiles WHERE id=?")
        .await?;
    let session_user_stmt = db_session
        .prepare("SELECT user_id, expires_at FROM sessions WHERE token_hash=?")
        .await?;
    let user_by_id_stmt = db_session.prepare("SELECT * FROM users WHERE id=?").await?;
    let list_resources_stmt = db_session
        .prepare("SELECT * FROM resources WHERE field_of_study=? AND semester=? AND section=?")
        .await?;
    let insert_resource_stmt = db_session.prepare("INSERT INTO resources (field_of_study, semester, section, created_at, id, title, file_url, type, teacher_id, deadline, subject) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)").await?;
    let list_notifications_stmt = db_session
        .prepare("SELECT * FROM notifications WHERE partition='global'")
        .await?;
    let insert_notification_stmt = db_session.prepare("INSERT INTO notifications (partition, created_at, id, title, body, file_url, author_id, author_name) VALUES ('global', ?, ?, ?, ?, ?, ?, ?)").await?;
    let list_students_stmt = db_session
        .prepare("SELECT * FROM profiles_by_role WHERE role='student'")
        .await?;
    let attendance_by_student_stmt = db_session
        .prepare("SELECT * FROM attendance WHERE student_id=?")
        .await?;

    let state = AppState {
        db: db_session,
        auth_attempts: Arc::new(Mutex::new(HashMap::new())),
        uploads_dir,
        resource_uploads_dir,
        http_client: reqwest::Client::new(),
        get_profile_stmt,
        session_user_stmt,
        user_by_id_stmt,
        list_resources_stmt,
        insert_resource_stmt,
        list_notifications_stmt,
        insert_notification_stmt,
        list_students_stmt,
        attendance_by_student_stmt,
        s3_client,
        bucket_name,
        pg_pool,
        meili_url,
        meili_api_key,
        meili_resources_index: res_idx,
        meili_students_index: stud_idx,
        session_ttl_hours: 336,
        max_auth_attempts: 25,
        auth_window_secs: 900,
    };

    // 3. Routing Table
    let api = Router::new()
        .route("/healthz", get(healthz))
        .route("/auth/signup", post(auth::auth_signup))
        .route("/auth/signin", post(auth::auth_signin))
        .route("/auth/session", get(auth::auth_session))
        .route("/auth/signout", post(auth::auth_signout))
        .route("/profiles/:id", get(profiles::profile_by_id))
        .route("/profiles/:id/rfid", post(profiles::profile_link_rfid))
        .route("/profiles/:id/meta", post(profiles::profile_update_meta))
        .route("/profiles", get(profiles::list_all_profiles))
        .route(
            "/profiles/students",
            get(unimplemented::profiles_students_list),
        )
        .route(
            "/profiles/teacher/access",
            get(unimplemented::profiles_teacher_access),
        )
        .route(
            "/admin/teacher-access/:teacher_id",
            get(unimplemented::admin_teacher_access_get),
        )
        .route(
            "/admin/teacher-access/:teacher_id/subject",
            post(unimplemented::admin_teacher_access_subject_add),
        )
        .route(
            "/admin/teacher-access/:teacher_id/subject/remove",
            post(unimplemented::admin_teacher_access_subject_remove),
        )
        .route(
            "/admin/teacher-access/:teacher_id/home",
            post(unimplemented::admin_teacher_access_home_add),
        )
        .route(
            "/admin/teacher-access/:teacher_id/home/remove",
            post(unimplemented::admin_teacher_access_home_remove),
        )
        .route(
            "/admin/whitelist/students",
            post(unimplemented::admin_whitelist_students_upload),
        )
        .route(
            "/admin/whitelist/teachers",
            post(unimplemented::admin_whitelist_teachers_upload),
        )
        .route(
            "/teacher_attendance/rfid_log",
            post(attendance::teacher_attendance_rfid_log),
        )
        .route(
            "/teacher_attendance/update",
            post(attendance::teacher_attendance_update),
        )
        .route(
            "/teacher_attendance/:teacher_id",
            get(attendance::teacher_attendance_get),
        )
        .route(
            "/attendance/student/:student_id",
            get(unimplemented::attendance_student_list),
        )
        .route("/attendance/upsert", post(unimplemented::attendance_upsert))
        .route(
            "/resources",
            get(resources::list_resources).post(resources::create_resource),
        )
        .route("/submissions", post(unimplemented::submissions_create))
        .route(
            "/assignments",
            get(unimplemented::assignments_list).post(unimplemented::assignments_create),
        )
        .route("/assignments/:id", patch(unimplemented::assignments_update))
        .route(
            "/schedule",
            get(unimplemented::schedule_list).post(unimplemented::schedule_create),
        )
        .route("/schedule/:id", delete(unimplemented::schedule_delete))
        .route("/uploads/resources", put(resources::upload_resource_pdf))
        .route(
            "/notifications",
            get(notifications::list_notifications).post(notifications::create_notification),
        )
        .route("/channels", get(channels::list_channels))
        .route(
            "/channels/:id/messages",
            get(channels::list_messages).post(channels::post_message),
        )
        .route("/matrix/register", post(matrix::matrix_register));

    let app = Router::new()
        .route("/healthz", get(healthz))
        .nest("/api", api)
        .nest_service("/uploads", ServeDir::new("data/uploads"))
        .fallback_service(ServeDir::new("dist"))
        .layer(DefaultBodyLimit::max(max_body_bytes()))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-content-type-options"),
            HeaderValue::from_static("nosniff"),
        ))
        .layer(SetResponseHeaderLayer::if_not_present(
            HeaderName::from_static("x-frame-options"),
            HeaderValue::from_static("DENY"),
        ))
        .layer(build_cors_layer())
        .with_state(state);

    // 4. Start Server
    let port = std::env::var("PORT").unwrap_or_else(|_| "3001".to_string());
    let addr: SocketAddr = format!("0.0.0.0:{}", port).parse()?;
    println!("🚀 NexU Professional Backend running on http://{}", addr);

    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;

    Ok(())
}
