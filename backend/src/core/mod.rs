use std::sync::{Arc, Mutex};
use std::collections::HashMap;
use std::path::PathBuf;
use scylla::Session;
use sqlx::PgPool;
use aws_sdk_s3::Client as S3Client;
use serde::{Deserialize, Serialize};
use scylla::macros::FromRow;
use axum::{http::StatusCode, Json};
use serde_json::{json, Value};

#[derive(Clone)]
pub struct AppState {
    pub db: Arc<Session>,
    pub auth_attempts: Arc<Mutex<HashMap<String, AttemptState>>>,
    pub uploads_dir: PathBuf,
    pub resource_uploads_dir: PathBuf,
    pub http_client: reqwest::Client,
    pub get_profile_stmt: scylla::prepared_statement::PreparedStatement,
    pub session_user_stmt: scylla::prepared_statement::PreparedStatement,
    pub user_by_id_stmt: scylla::prepared_statement::PreparedStatement,
    pub list_resources_stmt: scylla::prepared_statement::PreparedStatement,
    pub insert_resource_stmt: scylla::prepared_statement::PreparedStatement,
    pub list_notifications_stmt: scylla::prepared_statement::PreparedStatement,
    pub insert_notification_stmt: scylla::prepared_statement::PreparedStatement,
    pub list_students_stmt: scylla::prepared_statement::PreparedStatement,
    pub attendance_by_student_stmt: scylla::prepared_statement::PreparedStatement,
    pub s3_client: S3Client,
    pub bucket_name: String,
    pub pg_pool: PgPool,
    pub meili_url: Option<String>,
    pub meili_api_key: Option<String>,
    pub meili_resources_index: String,
    pub meili_students_index: String,
    pub session_ttl_hours: i64,
    pub max_auth_attempts: u32,
    pub auth_window_secs: i64,
}

#[derive(Clone)]
pub struct AttemptState {
    pub count: u32,
    pub first_ts: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow, sqlx::FromRow)]
#[sqlx(rename_all = "lowercase")]
pub struct User {
    pub id: String,
    pub email: String,
    pub username: String,
    pub password: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow, sqlx::FromRow)]
#[sqlx(rename_all = "lowercase")]
pub struct Profile {
    pub id: String,
    pub email: String,
    pub username: Option<String>,
    pub role: String,
    pub field_of_study: Option<String>,
    pub semester: Option<String>,
    pub section: Option<String>,
    pub rfid_uid: Option<String>,
    pub about_me: Option<String>,
    pub degrees: Option<String>,
    pub resume_url: Option<String>,
    pub payout_details: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct Notification {
    pub id: String,
    pub title: String,
    pub body: String,
    pub file_url: Option<String>,
    pub author_id: String,
    pub author_name: String,
    pub created_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
pub struct Resource {
    pub field_of_study: String,
    pub semester: String,
    pub section: String,
    pub created_at: String,
    pub id: String,
    pub title: String,
    pub file_url: Option<String>,
    #[serde(rename = "type")]
    pub resource_type: Option<String>,
    pub teacher_id: Option<String>,
    pub deadline: Option<String>,
    pub subject: Option<String>,
}

// Standard API Responses
pub fn err(code: StatusCode, message: &str) -> (StatusCode, Json<Value>) {
    (code, Json(json!({
        "success": false,
        "data": null,
        "error": message
    })))
}

pub fn internal_err<E: std::fmt::Display>(error: E) -> (StatusCode, Json<Value>) {
    eprintln!("Internal Error: {}", error);
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({
        "success": false,
        "data": null,
        "error": "Internal server error occurred"
    })))
}

pub fn ok(data: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(data))
}
