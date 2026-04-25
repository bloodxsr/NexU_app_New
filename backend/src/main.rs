mod core;
mod db;
mod services;
mod utils;
mod middleware;

use axum::{
    routing::{get, post, put},
    Router,
};
use std::net::SocketAddr;
use std::sync::{Arc, Mutex};
use std::collections::HashMap;
use tower_http::services::ServeDir;
use crate::core::AppState;
use crate::services::*;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    // 1. Init Infrastructure
    let (uploads_dir, resource_uploads_dir) = db::init_directories().await?;
    let (s3_client, bucket_name) = db::init_s3(&resource_uploads_dir).await?;
    let (meili_url, meili_api_key, res_idx, stud_idx) = db::init_meilisearch().await?;
    let pg_pool = db::init_postgres().await?;
    let db_session = db::init_scylla(&pg_pool).await?;

    // 2. Prepare Statements (Optimization)
    let get_profile_stmt = db_session.prepare("SELECT * FROM profiles WHERE id=?").await?;
    let session_user_stmt = db_session.prepare("SELECT user_id, expires_at FROM sessions WHERE token_hash=?").await?;
    let user_by_id_stmt = db_session.prepare("SELECT * FROM users WHERE id=?").await?;
    let list_resources_stmt = db_session.prepare("SELECT * FROM resources WHERE field_of_study=? AND semester=? AND section=?").await?;
    let insert_resource_stmt = db_session.prepare("INSERT INTO resources (field_of_study, semester, section, created_at, id, title, file_url, type, teacher_id, deadline, subject) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)").await?;
    let list_notifications_stmt = db_session.prepare("SELECT * FROM notifications WHERE partition='global'").await?;
    let insert_notification_stmt = db_session.prepare("INSERT INTO notifications (partition, created_at, id, title, body, file_url, author_id, author_name) VALUES ('global', ?, ?, ?, ?, ?, ?, ?)").await?;
    let list_students_stmt = db_session.prepare("SELECT * FROM profiles_by_role WHERE role='student'").await?;
    let attendance_by_student_stmt = db_session.prepare("SELECT * FROM attendance WHERE student_id=?").await?;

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
        .route("/auth/signup", post(auth::auth_signup))
        .route("/auth/signin", post(auth::auth_signin))
        .route("/auth/session", get(auth::auth_session))
        .route("/auth/signout", post(auth::auth_signout))
        .route("/profiles/:id", get(profiles::profile_by_id))
        .route("/profiles/:id/rfid", post(profiles::profile_link_rfid))
        .route("/profiles/:id/meta", post(profiles::profile_update_meta))
        .route("/profiles", get(profiles::list_all_profiles))
        .route("/teacher_attendance/rfid_log", post(attendance::teacher_attendance_rfid_log))
        .route("/teacher_attendance/update", post(attendance::teacher_attendance_update))
        .route("/teacher_attendance/:teacher_id", get(attendance::teacher_attendance_get))
        .route("/resources", get(resources::list_resources).post(resources::create_resource))
        .route("/uploads/resources", put(resources::upload_resource_pdf))
        .route("/notifications", get(notifications::list_notifications).post(notifications::create_notification))
        .route("/channels", get(channels::list_channels))
        .route("/channels/:id/messages", get(channels::list_messages).post(channels::post_message))
        .route("/matrix/register", post(matrix::matrix_register));

    let app = Router::new()
        .nest("/api", api)
        .nest_service("/uploads", ServeDir::new("data/uploads"))
        .fallback_service(ServeDir::new("dist"))
        .with_state(state);

    // 4. Start Server
    let port = std::env::var("PORT").unwrap_or_else(|_| "3001".to_string());
    let addr: SocketAddr = format!("0.0.0.0:{}", port).parse()?;
    println!("🚀 NexU Professional Backend running on http://{}", addr);
    
    let listener = tokio::net::TcpListener::bind(addr).await?;
    axum::serve(listener, app).await?;
    
    Ok(())
}
