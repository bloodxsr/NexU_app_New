use anyhow::Context;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{delete, get, patch, post, put},
    Json, Router,
};

use aws_config::BehaviorVersion;
use aws_credential_types::Credentials;
use aws_sdk_s3::{config::Region, primitives::ByteStream, Client as S3Client};
use chrono::{Duration, Utc};
use rand::RngCore;
use regex::Regex;
use scylla::{Session, SessionBuilder};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{postgres::PgPoolOptions, PgPool, Row};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Duration as StdDuration,
};
use chrono::Datelike;
use tokio::fs;
use tower_http::services::ServeDir;

#[allow(dead_code)]
const MAX_FILE_DATA_URL_LEN: usize = 12 * 1024 * 1024;
#[allow(dead_code)]
const MAX_RESOURCE_DATA_URL_LEN: usize = 16 * 1024 * 1024;
const RESOURCE_UPLOADS_PREFIX: &str = "/uploads/resources/";

#[derive(Clone)]
#[allow(dead_code)]
struct AppState {
    db: Arc<Session>,
    auth_attempts: Arc<Mutex<HashMap<String, AttemptState>>>,
    uploads_dir: PathBuf,
    resource_uploads_dir: PathBuf,
    http_client: reqwest::Client,
    get_profile_stmt: scylla::prepared_statement::PreparedStatement,
    session_user_stmt: scylla::prepared_statement::PreparedStatement,
    user_by_id_stmt: scylla::prepared_statement::PreparedStatement,
    list_resources_stmt: scylla::prepared_statement::PreparedStatement,
    insert_resource_stmt: scylla::prepared_statement::PreparedStatement,
    list_notifications_stmt: scylla::prepared_statement::PreparedStatement,
    insert_notification_stmt: scylla::prepared_statement::PreparedStatement,
    list_students_stmt: scylla::prepared_statement::PreparedStatement,
    attendance_by_student_stmt: scylla::prepared_statement::PreparedStatement,
    s3_client: S3Client,
    bucket_name: String,
    pg_pool: PgPool,
    meili_url: Option<String>,
    meili_api_key: Option<String>,
    meili_resources_index: String,
    meili_students_index: String,
    session_ttl_hours: i64,
    max_auth_attempts: u32,
    auth_window_secs: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
struct Notification {
    id: String,
    title: String,
    body: String,
    file_url: Option<String>,
    author_id: String,
    author_name: String,
    created_at: String,
}

#[derive(Deserialize)]
struct CreateResourceReq {
    title: String,
    file_url: String,
    #[serde(rename = "type")]
    rtype: String,
    deadline: Option<String>,
    field_of_study: String,
    semester: String,
    section: String,
    subject: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
struct Resource {
    field_of_study: String,
    semester: String,
    section: String,
    created_at: String,
    id: String,
    title: String,
    file_url: Option<String>,
    #[serde(rename = "type")]
    resource_type: Option<String>,
    teacher_id: Option<String>,
    deadline: Option<String>,
    subject: Option<String>,
}

#[derive(Clone)]
struct AttemptState {
    count: u32,
    first_ts: i64,
}

use scylla::macros::FromRow;

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
struct User {
    id: String,
    email: String,
    username: String,
    password: String,
    created_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone, FromRow)]
struct Profile {
    id: String,
    email: String,
    username: Option<String>,
    role: String,
    field_of_study: Option<String>,
    semester: Option<String>,
    section: Option<String>,
    rfid_uid: Option<String>,
    about_me: Option<String>,
    degrees: Option<String>,
    resume_url: Option<String>,
    payout_details: Option<String>,
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(3001);
    let (uploads_dir, resource_uploads_dir) = init_directories().await?;

    let (s3_client, bucket_name) = init_s3(&resource_uploads_dir).await?;

    let (meili_url, meili_api_key, meili_resources_index, meili_students_index) = init_meilisearch().await?;
    let pg_pool = init_postgres().await?;

    let db = init_scylla(&pg_pool).await?;

    let get_profile_stmt = db.prepare("SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles WHERE id=?").await.expect("prepare profile query");
    let session_user_stmt = db.prepare("SELECT user_id, expires_at FROM sessions WHERE token_hash=?").await.expect("prepare session query");
    let user_by_id_stmt = db.prepare("SELECT id, email, username, password, created_at FROM users WHERE id=?").await.expect("prepare user query");
    let list_resources_stmt = db.prepare("SELECT field_of_study, semester, section, created_at, id, title, file_url, type AS resource_type, teacher_id, deadline, subject FROM resources WHERE field_of_study=? AND semester=? AND section=?").await.expect("prepare resources query");
    let insert_resource_stmt = db.prepare("INSERT INTO resources (field_of_study, semester, section, created_at, id, title, file_url, type, teacher_id, deadline, subject) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)").await.expect("prepare insert resource");
    let list_notifications_stmt = db.prepare("SELECT id, title, body, file_url, author_id, author_name, created_at FROM notifications WHERE partition='global'").await.expect("prepare list notifications");
    let insert_notification_stmt = db.prepare("INSERT INTO notifications (partition, created_at, id, title, body, file_url, author_id, author_name) VALUES ('global', ?, ?, ?, ?, ?, ?, ?)").await.expect("prepare insert notification");
    let list_students_stmt = db.prepare("SELECT id, email, username, role, field_of_study, semester, section, created_at, updated_at FROM profiles_by_role WHERE role='student'").await.expect("prepare list students");
    let attendance_by_student_stmt = db.prepare("SELECT student_id, subject, date, id, status, marked_by, created_at, updated_at FROM attendance WHERE student_id=?").await.expect("prepare attendance query");
    let http_client = reqwest::Client::new();

    if let Some(url) = &meili_url {
        if let Err(err_msg) = ensure_meili_resources_index(
            &http_client,
            url,
            meili_api_key.as_deref(),
            &meili_resources_index,
        )
        .await
        {
            eprintln!("warning: failed to prepare meilisearch resources index: {}", err_msg);
        }
        if let Err(err_msg) = ensure_meili_students_index(
            &http_client,
            url,
            meili_api_key.as_deref(),
            &meili_students_index,
        )
        .await
        {
            eprintln!("warning: failed to prepare meilisearch students index: {}", err_msg);
        }
    }

    let state = AppState {
        db,
        auth_attempts: Arc::new(Mutex::new(HashMap::new())),
        uploads_dir,
        resource_uploads_dir,
        http_client,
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
        meili_resources_index,
        meili_students_index,
        session_ttl_hours: std::env::var("SESSION_TTL_HOURS").ok().and_then(|v| v.parse().ok()).unwrap_or(336), // 24 * 14
        max_auth_attempts: std::env::var("MAX_AUTH_ATTEMPTS").ok().and_then(|v| v.parse().ok()).unwrap_or(25),
        auth_window_secs: std::env::var("AUTH_WINDOW_SECS").ok().and_then(|v| v.parse().ok()).unwrap_or(900), // 60 * 15
    };
    if let Err(err_msg) = sync_students_index_from_postgres(&state).await {
        eprintln!("warning: failed to bootstrap student search index: {}", err_msg);
    }

    // Spawn maintenance loop
    let maintenance_state = state.clone();
    tokio::spawn(async move {
        let mut interval = tokio::time::interval(StdDuration::from_secs(86400)); // 24 hours
        loop {
            interval.tick().await;
            if let Err(e) = perform_student_maintenance(&maintenance_state).await {
                eprintln!("Maintenance error: {}", e);
            }
        }
    });

    let api = Router::new()
        .route("/auth/signup", post(auth_signup))
        .route("/auth/signin", post(auth_signin))
        .route("/auth/session", get(auth_session))
        .route("/auth/signout", post(auth_signout))
        .route("/profiles/students", get(list_students))
        .route("/profiles", get(list_all_profiles))
        .route("/profiles/:id", get(profile_by_id))
        .route("/profiles/teacher/access", get(teacher_my_access))
        .route(
            "/attendance/student/:student_id",
            get(attendance_for_student),
        )
        .route("/attendance/upsert", post(attendance_upsert))
        .route("/admin/teacher-access/:teacher_id", get(admin_get_teacher_access))
        .route(
            "/admin/teacher-access/:teacher_id/subject",
            post(admin_add_teacher_subject_access),
        )
        .route(
            "/admin/teacher-access/:teacher_id/subject/remove",
            post(admin_remove_teacher_subject_access),
        )
        .route(
            "/admin/teacher-access/:teacher_id/home",
            post(admin_assign_home_teacher_class),
        )
        .route(
            "/admin/teacher-access/:teacher_id/home/remove",
            post(admin_remove_home_teacher_class),
        )
        .route("/resources", get(list_resources).post(create_resource))
        .route("/uploads/resources", put(upload_resource_pdf))
        .route("/admin/whitelist/students", post(admin_upload_student_whitelist))
        .route("/admin/whitelist/teachers", post(admin_upload_teacher_whitelist))
        .route("/submissions", post(create_submission))
        .route(
            "/assignments",
            get(list_assignments).post(create_assignment),
        )
        .route("/assignments/:id", patch(update_assignment))
        .route("/schedule", get(list_schedule).post(create_schedule))
        .route("/schedule/:id", delete(delete_schedule))
        .route("/teacher_attendance/rfid_log", post(teacher_attendance_rfid_log))
        .route("/teacher_attendance/update", post(teacher_attendance_update))
        .route("/teacher_attendance/:teacher_id", get(teacher_attendance_get))
        .route("/profiles/:id/rfid", post(profile_link_rfid))
        .route("/profiles/:id/meta", post(profile_update_meta))
        .route("/notifications", get(list_notifications).post(create_notification))
        .route("/channels", get(list_channels))
        .route(
            "/channels/:id/messages",
            get(list_messages).post(post_message),
        )
        .route("/matrix/register", post(matrix_register));
    let max_api_body_bytes: usize = std::env::var("MAX_API_BODY_BYTES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(20 * 1024 * 1024);

    let api = api
        .layer(DefaultBodyLimit::max(max_api_body_bytes));

    let app = Router::new()
        .nest("/api", api)
        .route("/uploads/resources/:object_key", get(get_resource_file))
        .nest_service("/uploads", ServeDir::new("data/uploads"))
        .fallback_service(ServeDir::new("dist").append_index_html_on_directories(true))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Nexu Rust server running on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    axum::serve(listener, app).await.expect("serve");
    Ok(())
}

fn now_iso() -> String {
    Utc::now().to_rfc3339()
}
fn new_id() -> String {
    uuid::Uuid::new_v4().to_string()
}

async fn migrate(session: &Arc<Session>) {
    let rf = std::env::var("SCYLLA_RF").unwrap_or_else(|_| "3".to_string());
    session
        .query_unpaged(format!("CREATE KEYSPACE IF NOT EXISTS nexu WITH REPLICATION = {{ 'class' : 'SimpleStrategy', 'replication_factor' : {} }}", rf), ())
        .await
        .expect("create keyspace");
    // Ensure replication factor is up to date for existing keyspaces
    let _ = session.query_unpaged(format!("ALTER KEYSPACE nexu WITH REPLICATION = {{ 'class' : 'SimpleStrategy', 'replication_factor' : {} }}", rf), ()).await;
    session.use_keyspace("nexu", false).await.expect("use keyspace");

    let tables = vec![
        "CREATE TABLE IF NOT EXISTS users (id text PRIMARY KEY, email text, username text, password text, created_at text)",
        "CREATE TABLE IF NOT EXISTS users_by_email (email text PRIMARY KEY, id text)",
        "CREATE TABLE IF NOT EXISTS users_by_username (username text PRIMARY KEY, id text)",
        "CREATE TABLE IF NOT EXISTS profiles (id text PRIMARY KEY, email text, username text, role text, field_of_study text, semester text, section text, rfid_uid text, created_at text, updated_at text, about_me text, degrees text, resume_url text, payout_details text)",
        "CREATE TABLE IF NOT EXISTS teacher_attendance (teacher_id text, date text, status text, updated_by text, created_at text, updated_at text, PRIMARY KEY (teacher_id, date))",
        "CREATE TABLE IF NOT EXISTS resources (field_of_study text, semester text, section text, created_at text, id text, title text, file_url text, type text, teacher_id text, deadline text, subject text, PRIMARY KEY ((field_of_study, semester, section), created_at)) WITH CLUSTERING ORDER BY (created_at DESC)",
        "CREATE TABLE IF NOT EXISTS submissions (resource_id text, student_id text, id text, file_name text, file_data_url text, created_at text, PRIMARY KEY (resource_id, student_id))",
        "CREATE TABLE IF NOT EXISTS assignments (user_id text, due_date text, id text, title text, description text, status text, created_at text, updated_at text, PRIMARY KEY (user_id, due_date)) WITH CLUSTERING ORDER BY (due_date ASC)",
        "CREATE TABLE IF NOT EXISTS schedules (user_id text, day text, slot text, id text, title text, location text, created_at text, PRIMARY KEY (user_id, day, slot)) WITH CLUSTERING ORDER BY (day ASC, slot ASC)",
        "CREATE TABLE IF NOT EXISTS channels (id text PRIMARY KEY, name text)",
        "CREATE TABLE IF NOT EXISTS channel_messages (channel_id text, created_at text, id text, sender_id text, sender_email text, body text, PRIMARY KEY (channel_id, created_at)) WITH CLUSTERING ORDER BY (created_at ASC)",
        "CREATE TABLE IF NOT EXISTS sessions (token_hash text PRIMARY KEY, id text, user_id text, created_at text, expires_at text, last_seen_at text, user_agent text, ip text)",
        "CREATE TABLE IF NOT EXISTS sessions_by_user (user_id text, expires_at text, token_hash text, PRIMARY KEY (user_id, expires_at))",
        "CREATE TABLE IF NOT EXISTS attendance (student_id text, subject text, date text, id text, status text, marked_by text, created_at text, updated_at text, PRIMARY KEY (student_id, subject, date)) WITH CLUSTERING ORDER BY (subject ASC, date DESC)",
        "CREATE TABLE IF NOT EXISTS profiles_by_role (role text, email text, id text, field_of_study text, semester text, section text, username text, created_at text, updated_at text, PRIMARY KEY (role, email)) WITH CLUSTERING ORDER BY (email ASC)",
        "CREATE TABLE IF NOT EXISTS profiles_by_rfid (rfid_uid text PRIMARY KEY, id text, role text)",
        "CREATE TABLE IF NOT EXISTS teacher_subject_access (teacher_id text, field_of_study text, semester text, section text, subject text, updated_by text, updated_at text, PRIMARY KEY (teacher_id, field_of_study, semester, section, subject))",
        "CREATE TABLE IF NOT EXISTS class_home_teacher (field_of_study text, semester text, section text, teacher_id text, updated_by text, updated_at text, PRIMARY KEY ((field_of_study, semester, section)))",
        "CREATE TABLE IF NOT EXISTS home_classes_by_teacher (teacher_id text, field_of_study text, semester text, section text, updated_by text, updated_at text, PRIMARY KEY (teacher_id, field_of_study, semester, section))",
        "CREATE TABLE IF NOT EXISTS notifications (partition text, created_at text, id text, title text, body text, file_url text, author_id text, author_name text, PRIMARY KEY (partition, created_at)) WITH CLUSTERING ORDER BY (created_at DESC)",
        "CREATE TABLE IF NOT EXISTS authorized_students (email text PRIMARY KEY, field_of_study text, semester text, section text)",
        "CREATE TABLE IF NOT EXISTS authorized_teachers (email text PRIMARY KEY)"
    ];

    for t in tables {
        session.query_unpaged(t, ()).await.expect("create table");
    }
    
    let _ = session.query_unpaged("ALTER TABLE notifications ADD file_url text", ()).await;
    let _ = session.query_unpaged("ALTER TABLE resources ADD subject text", ()).await;
    let _ = session.query_unpaged("ALTER TABLE profiles ADD about_me text", ()).await;
    let _ = session.query_unpaged("ALTER TABLE profiles ADD degrees text", ()).await;
    let _ = session.query_unpaged("ALTER TABLE profiles ADD resume_url text", ()).await;
    let _ = session.query_unpaged("ALTER TABLE profiles ADD payout_details text", ()).await;

    // Seed default channels
    for (id, name) in [("announcements", "Announcements"), ("faculty-desk", "Faculty Desk"), ("project-groups", "Project Groups")] {
        let _ = session.query_unpaged("INSERT INTO channels (id, name) VALUES (?, ?) IF NOT EXISTS", (id, name)).await;
    }
}

async fn migrate_postgres(pg_pool: &PgPool) {
    let ddl = [
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            email TEXT UNIQUE NOT NULL,
            username TEXT UNIQUE NOT NULL,
            password TEXT NOT NULL,
            created_at TEXT NOT NULL
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS profiles (
            id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,
            email TEXT NOT NULL,
            username TEXT,
            role TEXT NOT NULL,
            field_of_study TEXT,
            semester TEXT,
            section TEXT,
            rfid_uid TEXT UNIQUE,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            about_me TEXT,
            degrees TEXT,
            resume_url TEXT,
            payout_details TEXT
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS teacher_subject_access (
            teacher_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            field_of_study TEXT NOT NULL,
            semester TEXT NOT NULL,
            section TEXT NOT NULL,
            subject TEXT NOT NULL,
            updated_by TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (teacher_id, field_of_study, semester, section, subject)
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS class_home_teacher (
            field_of_study TEXT NOT NULL,
            semester TEXT NOT NULL,
            section TEXT NOT NULL,
            teacher_id TEXT NOT NULL REFERENCES users(id) ON DELETE CASCADE,
            updated_by TEXT,
            updated_at TEXT NOT NULL,
            PRIMARY KEY (field_of_study, semester, section)
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS authorized_students (
            email TEXT PRIMARY KEY,
            field_of_study TEXT NOT NULL,
            semester TEXT NOT NULL,
            section TEXT NOT NULL
        )
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS authorized_teachers (
            email TEXT PRIMARY KEY
        )
        "#,
    ];
    for stmt in ddl {
        if let Err(err_msg) = sqlx::query(stmt).execute(pg_pool).await {
            panic!("postgres migration failed: {}", err_msg);
        }
    }
}

async fn sync_relational_data_from_scylla_to_postgres(
    session: &Arc<Session>,
    pg_pool: &PgPool,
) -> Result<(), String> {
    let users_res = session
        .query_unpaged(
            "SELECT id, email, username, password, created_at FROM users",
            (),
        )
        .await
        .map_err(|err| err.to_string())?;
    if let Some(rows) = users_res.rows {
        for row in rows {
            if let Ok((id, email, username, password, created_at)) =
                row.into_typed::<(String, String, String, String, String)>()
            {
                sqlx::query(
                    r#"
                    INSERT INTO users (id, email, username, password, created_at)
                    VALUES ($1, $2, $3, $4, $5)
                    ON CONFLICT (id) DO UPDATE SET
                      email = EXCLUDED.email,
                      username = EXCLUDED.username,
                      password = EXCLUDED.password,
                      created_at = EXCLUDED.created_at
                    "#,
                )
                .bind(id)
                .bind(email)
                .bind(username)
                .bind(password)
                .bind(created_at)
                .execute(pg_pool)
                .await
                .map_err(|err| err.to_string())?;
            }
        }
    }

    let profiles_res = session
        .query_unpaged(
            "SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, created_at, updated_at, about_me, degrees, resume_url, payout_details FROM profiles",
            (),
        )
        .await
        .map_err(|err| err.to_string())?;
    if let Some(rows) = profiles_res.rows {
        for row in rows {
            if let Ok((
                id,
                email,
                username,
                role,
                field_of_study,
                semester,
                section,
                rfid_uid,
                created_at,
                updated_at,
                about_me,
                degrees,
                resume_url,
                payout_details,
            )) = row.into_typed::<(
                String,
                String,
                Option<String>,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
                String,
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
            )>()
            {
                sqlx::query(
                    r#"
                    INSERT INTO profiles (
                      id, email, username, role, field_of_study, semester, section, rfid_uid,
                      created_at, updated_at, about_me, degrees, resume_url, payout_details
                    )
                    VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14)
                    ON CONFLICT (id) DO UPDATE SET
                      email = EXCLUDED.email,
                      username = EXCLUDED.username,
                      role = EXCLUDED.role,
                      field_of_study = EXCLUDED.field_of_study,
                      semester = EXCLUDED.semester,
                      section = EXCLUDED.section,
                      rfid_uid = EXCLUDED.rfid_uid,
                      created_at = EXCLUDED.created_at,
                      updated_at = EXCLUDED.updated_at,
                      about_me = EXCLUDED.about_me,
                      degrees = EXCLUDED.degrees,
                      resume_url = EXCLUDED.resume_url,
                      payout_details = EXCLUDED.payout_details
                    "#,
                )
                .bind(id)
                .bind(email)
                .bind(username)
                .bind(role)
                .bind(field_of_study)
                .bind(semester)
                .bind(section)
                .bind(rfid_uid)
                .bind(created_at)
                .bind(updated_at)
                .bind(about_me)
                .bind(degrees)
                .bind(resume_url)
                .bind(payout_details)
                .execute(pg_pool)
                .await
                .map_err(|err| err.to_string())?;
            }
        }
    }

    let subject_res = session
        .query_unpaged(
            "SELECT teacher_id, field_of_study, semester, section, subject, updated_by, updated_at FROM teacher_subject_access",
            (),
        )
        .await
        .map_err(|err| err.to_string())?;
    if let Some(rows) = subject_res.rows {
        for row in rows {
            if let Ok((teacher_id, field_of_study, semester, section, subject, updated_by, updated_at)) =
                row.into_typed::<(String, String, String, String, String, String, String)>()
            {
                sqlx::query(
                    r#"
                    INSERT INTO teacher_subject_access
                      (teacher_id, field_of_study, semester, section, subject, updated_by, updated_at)
                    VALUES ($1, $2, $3, $4, $5, $6, $7)
                    ON CONFLICT (teacher_id, field_of_study, semester, section, subject) DO UPDATE SET
                      updated_by = EXCLUDED.updated_by,
                      updated_at = EXCLUDED.updated_at
                    "#,
                )
                .bind(teacher_id)
                .bind(field_of_study)
                .bind(semester)
                .bind(section)
                .bind(subject)
                .bind(updated_by)
                .bind(updated_at)
                .execute(pg_pool)
                .await
                .map_err(|err| err.to_string())?;
            }
        }
    }

    let home_res = session
        .query_unpaged(
            "SELECT field_of_study, semester, section, teacher_id, updated_by, updated_at FROM class_home_teacher",
            (),
        )
        .await
        .map_err(|err| err.to_string())?;
    if let Some(rows) = home_res.rows {
        for row in rows {
            if let Ok((field_of_study, semester, section, teacher_id, updated_by, updated_at)) =
                row.into_typed::<(String, String, String, String, String, String)>()
            {
                sqlx::query(
                    r#"
                    INSERT INTO class_home_teacher
                      (field_of_study, semester, section, teacher_id, updated_by, updated_at)
                    VALUES ($1, $2, $3, $4, $5, $6)
                    ON CONFLICT (field_of_study, semester, section) DO UPDATE SET
                      teacher_id = EXCLUDED.teacher_id,
                      updated_by = EXCLUDED.updated_by,
                      updated_at = EXCLUDED.updated_at
                    "#,
                )
                .bind(field_of_study)
                .bind(semester)
                .bind(section)
                .bind(teacher_id)
                .bind(updated_by)
                .bind(updated_at)
                .execute(pg_pool)
                .await
                .map_err(|err| err.to_string())?;
            }
        }
    }

    Ok(())
}

fn err(code: StatusCode, message: &str) -> (StatusCode, Json<Value>) {
    (code, Json(json!({
        "success": false,
        "data": null,
        "error": message
    })))
}
fn internal_err<E: std::fmt::Display>(error: E) -> (StatusCode, Json<Value>) {
    eprintln!("Internal Error: {}", error);
    (StatusCode::INTERNAL_SERVER_ERROR, Json(json!({
        "success": false,
        "data": null,
        "error": "Internal server error occurred"
    })))
}
fn ok(data: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(data))
}

#[allow(dead_code)]
fn is_iso_date_only(v: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap())
        .is_match(v)
}

fn valid_branches() -> HashSet<&'static str> { HashSet::from(["AIML", "IIOT", "CSE", "CYBER", "AIDS", "CSAM"]) }
fn valid_semesters() -> HashSet<&'static str> { HashSet::from(["1", "2", "3", "4", "5", "6", "7", "8"]) }
fn valid_sections() -> HashSet<&'static str> { HashSet::from(["A", "B", "C"]) }
fn valid_subjects() -> HashSet<&'static str> { 
    HashSet::from([
        "Electrical Science", "Applied Mathematics I", "Engineering Graphics", "Manufacturing Processes",
        "Communication Skills", "Applied Physics I", "Indian Constitution", "Engineering Mechanics",
        "Programming in C", "Workshop Practice", "Environmental Science", "Applied Chemistry",
        "Human Values and Professional Ethics", "Applied Physics II", "Applied Mathematics II",
        "Probability, Statistics and Linear Algebra", "Data Structures", "Critical Reasoning and System Thinking",
        "Digital Logic Design", "Universal Human Values", "Principles of Artificial Intelligence"
    ]) 
}

fn normalize_branch(value: &str) -> String {
    let v = value.trim().to_uppercase();
    if v == "CYBERSECURITY" || v == "CYBER SECURITY" { return "CYBER".to_string(); }
    if v == "CS-AM" || v == "CS AM" { return "CSAM".to_string(); }
    if v == "AI & DS" || v == "AI AND DS" { return "AIDS".to_string(); }
    v
}

fn normalize_semester(value: &str) -> String {
    value.trim().to_string()
}

fn normalize_section(value: &str) -> String {
    value.trim().to_uppercase()
}

fn canonical_subject(value: &str) -> Option<String> {
    let v = value.trim().to_lowercase();
    match v.as_str() {
        "electrical science" => Some("Electrical Science".to_string()),
        "applied mathematics i" => Some("Applied Mathematics I".to_string()),
        "engineering graphics" => Some("Engineering Graphics".to_string()),
        "manufacturing processes" => Some("Manufacturing Processes".to_string()),
        "communication skills" => Some("Communication Skills".to_string()),
        "applied physics i" => Some("Applied Physics I".to_string()),
        "indian constitution" => Some("Indian Constitution".to_string()),
        "engineering mechanics" => Some("Engineering Mechanics".to_string()),
        "programming in c" => Some("Programming in C".to_string()),
        "workshop practice" => Some("Workshop Practice".to_string()),
        "environmental science" => Some("Environmental Science".to_string()),
        "applied chemistry" => Some("Applied Chemistry".to_string()),
        "human values and professional ethics" => Some("Human Values and Professional Ethics".to_string()),
        "applied physics ii" => Some("Applied Physics II".to_string()),
        "applied mathematics ii" => Some("Applied Mathematics II".to_string()),
        "probability, statistics and linear algebra" => Some("Probability, Statistics and Linear Algebra".to_string()),
        "data structures" => Some("Data Structures".to_string()),
        "critical reasoning and system thinking" => Some("Critical Reasoning and System Thinking".to_string()),
        "digital logic design" => Some("Digital Logic Design".to_string()),
        "universal human values" => Some("Universal Human Values".to_string()),
        "principles of artificial intelligence" => Some("Principles of Artificial Intelligence".to_string()),
        _ => {
            // Fallback for any subject already in our valid list if it's not in the match but in the set
            for s in valid_subjects() {
                if s.to_lowercase() == v {
                    return Some(s.to_string());
                }
            }
            None
        },
    }
}

fn normalize_class_triplet(field: &str, semester: &str, section: &str) -> Option<(String, String, String)> {
    let field_of_study = normalize_branch(field);
    let semester_val = normalize_semester(semester);
    let section_val = normalize_section(section);
    if !valid_branches().contains(field_of_study.as_str())
        || !valid_semesters().contains(semester_val.as_str())
        || !valid_sections().contains(section_val.as_str())
    {
        return None;
    }
    Some((field_of_study, semester_val, section_val))
}

fn class_key(field_of_study: &str, semester: &str, section: &str) -> String {
    format!(
        "{}|{}|{}",
        normalize_branch(field_of_study),
        normalize_semester(semester),
        normalize_section(section)
    )
}

fn class_subject_key(field_of_study: &str, semester: &str, section: &str, subject: &str) -> String {
    format!(
        "{}|{}|{}|{}",
        normalize_branch(field_of_study),
        normalize_semester(semester),
        normalize_section(section),
        subject.trim()
    )
}

fn token_hash(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}
fn hash_password(password: &str) -> String {
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(password.as_bytes());
    format!("{}${}", hex::encode(salt), hex::encode(hasher.finalize()))
}
fn verify_password(password: &str, stored: &str) -> bool {
    if let Some((salt, hash)) = stored.split_once('$') {
        if let Ok(salt_bytes) = hex::decode(salt) {
            let mut hasher = Sha256::new();
            hasher.update(salt_bytes);
            hasher.update(password.as_bytes());
            return hex::encode(hasher.finalize()) == hash;
        }
    }
    password == stored
}
fn get_token(headers: &HeaderMap) -> String {
    headers.get("x-session-token").and_then(|v| v.to_str().ok()).unwrap_or("").trim().to_string()
}

fn auth_rate_limit(state: &AppState, key: String) -> bool {
    let now = Utc::now().timestamp();
    let mut map = match state.auth_attempts.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    map.retain(|_, v| v.first_ts > now - state.auth_window_secs);
    let entry = map.entry(key).or_insert(AttemptState { count: 0, first_ts: now });
    if now - entry.first_ts > state.auth_window_secs {
        *entry = AttemptState { count: 1, first_ts: now };
        return true;
    }
    if entry.count >= state.max_auth_attempts { return false; }
    entry.count += 1;
    true
}

async fn session_user(state: &AppState, headers: &HeaderMap) -> Option<User> {
    let token = get_token(headers);
    if token.is_empty() { return None; }
    
    // In Scylla 0.14, use execute_unpaged for prepared statements without paging
    let res = state.db.execute_unpaged(&state.session_user_stmt, (token_hash(&token),)).await.ok()?;
    let rows = res.rows.unwrap_or_default();
    let row = rows.into_iter().next()?;
    let (user_id, expires_at) = row.into_typed::<(String, String)>().ok()?;
    if expires_at > now_iso() {
        return get_user_by_id(state, &user_id).await;
    }
    None
}

async fn get_user_by_id(state: &AppState, user_id: &str) -> Option<User> {
    let row = sqlx::query(
        "SELECT id, email, username, password, created_at FROM users WHERE id=$1",
    )
    .bind(user_id)
    .fetch_optional(&state.pg_pool)
    .await
    .ok()??;
    Some(User {
        id: row.try_get("id").ok()?,
        email: row.try_get("email").ok()?,
        username: row.try_get("username").ok()?,
        password: row.try_get("password").ok()?,
        created_at: row.try_get("created_at").ok()?,
    })
}

async fn get_profile(state: &AppState, user_id: &str) -> Option<Profile> {
    let row = sqlx::query(
        "SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles WHERE id=$1",
    )
    .bind(user_id)
    .fetch_optional(&state.pg_pool)
    .await
    .ok()??;
    Some(Profile {
        id: row.try_get("id").ok()?,
        email: row.try_get("email").ok()?,
        username: row.try_get("username").ok()?,
        role: row.try_get("role").ok()?,
        field_of_study: row.try_get("field_of_study").ok()?,
        semester: row.try_get("semester").ok()?,
        section: row.try_get("section").ok()?,
        rfid_uid: row.try_get("rfid_uid").ok()?,
        about_me: row.try_get("about_me").ok()?,
        degrees: row.try_get("degrees").ok()?,
        resume_url: row.try_get("resume_url").ok()?,
        payout_details: row.try_get("payout_details").ok()?,
    })
}

/// Helper to consolidate auth checks across routes.
async fn require_auth(state: &AppState, headers: &HeaderMap) -> Result<(User, Profile), (StatusCode, Json<Value>)> {
    let Some(u) = session_user(state, headers).await else {
        return Err(err(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };
    let Some(p) = get_profile(state, &u.id).await else {
        return Err(err(StatusCode::UNAUTHORIZED, "Unauthorized"));
    };
    Ok((u, p))
}

/// Helper to consolidate teacher access checks across routes.
async fn require_teacher(state: &AppState, headers: &HeaderMap) -> Result<(User, Profile), (StatusCode, Json<Value>)> {
    let (u, p) = require_auth(state, headers).await?;
    if p.role != "teacher" && p.role != "admin" {
        return Err(err(StatusCode::FORBIDDEN, "Access denied: Teachers/Admins only"));
    }
    Ok((u, p))
}

async fn get_student_class_context(
    state: &AppState,
    student_id: &str,
) -> Option<(String, String, String)> {
    let profile = get_profile(state, student_id).await?;
    let role = profile.role;
    let field_of_study = profile.field_of_study;
    let semester = profile.semester;
    let section = profile.section;
    if role != "student" {
        return None;
    }
    let field = field_of_study?;
    let sem = semester?;
    let sec = section?;
    normalize_class_triplet(&field, &sem, &sec)
}

async fn fetch_teacher_subject_access(
    state: &AppState,
    teacher_id: &str,
) -> Result<Vec<(String, String, String, String)>, String> {
    let rows = sqlx::query(
        "SELECT field_of_study, semester, section, subject FROM teacher_subject_access WHERE teacher_id=$1",
    )
    .bind(teacher_id)
    .fetch_all(&state.pg_pool)
    .await
    .map_err(|e| e.to_string())?;
    let mut rows_data = Vec::new();
    for row in rows {
        let field_of_study: String = match row.try_get("field_of_study") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let semester: String = match row.try_get("semester") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let section: String = match row.try_get("section") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let subject: String = match row.try_get("subject") {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some((fos, sem, sec)) = normalize_class_triplet(&field_of_study, &semester, &section) {
            let canonical = canonical_subject(&subject).unwrap_or(subject);
            rows_data.push((fos, sem, sec, canonical));
        }
    }
    Ok(rows_data)
}

async fn fetch_teacher_home_classes(
    state: &AppState,
    teacher_id: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let rows = sqlx::query(
        "SELECT field_of_study, semester, section FROM class_home_teacher WHERE teacher_id=$1",
    )
    .bind(teacher_id)
    .fetch_all(&state.pg_pool)
    .await
    .map_err(|e| e.to_string())?;

    let mut rows_data = Vec::new();
    for row in rows {
        let field_of_study: String = match row.try_get("field_of_study") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let semester: String = match row.try_get("semester") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let section: String = match row.try_get("section") {
            Ok(v) => v,
            Err(_) => continue,
        };
        if let Some((fos, sem, sec)) = normalize_class_triplet(&field_of_study, &semester, &section) {
            rows_data.push((fos, sem, sec));
        }
    }
    Ok(rows_data)
}

async fn search_students_in_meili(
    state: &AppState,
    search_term: &str,
    field_filter: Option<&str>,
) -> Result<Vec<Profile>, String> {
    let Some(meili_url) = state.meili_url.as_deref() else {
        return Err("meilisearch not configured".to_string());
    };
    let endpoint = format!(
        "{}/indexes/{}/search",
        meili_url.trim_end_matches('/'),
        state.meili_students_index
    );
    let filter = field_filter.map(|field| {
        format!("field_of_study = \"{}\"", meili_filter_escape(field))
    });
    let request = state.http_client.post(endpoint).json(&json!({
        "q": search_term,
        "limit": 300,
        "filter": filter,
    }));
    let response = meili_request_with_auth(request, state.meili_api_key.as_deref())
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("meili student search failed {} {}", status, body));
    }

    let payload: Value = response.json().await.map_err(|err| err.to_string())?;
    let mut data = Vec::new();
    if let Some(hits) = payload.get("hits").and_then(|value| value.as_array()) {
        for hit in hits {
            if let Ok(item) = serde_json::from_value::<Profile>(hit.clone()) {
                if item.role == "student" {
                    data.push(item);
                }
            }
        }
    }
    Ok(data)
}

fn build_teacher_access_summary(
    subject_access: &[(String, String, String, String)],
    home_classes: &[(String, String, String)],
) -> (HashSet<String>, HashSet<String>, HashSet<String>, Vec<Value>) {
    let mut class_keys = HashSet::new();
    let mut class_subject_keys = HashSet::new();
    let mut home_class_keys = HashSet::new();
    let mut class_map: BTreeMap<String, (String, String, String, HashSet<String>, bool)> = BTreeMap::new();

    for (field_of_study, semester, section, subject) in subject_access {
        let key = class_key(field_of_study, semester, section);
        class_keys.insert(key.clone());
        class_subject_keys.insert(class_subject_key(field_of_study, semester, section, subject));

        let entry = class_map.entry(key).or_insert_with(|| {
            (
                field_of_study.clone(),
                semester.clone(),
                section.clone(),
                HashSet::new(),
                false,
            )
        });
        entry.3.insert(subject.clone());
    }

    for (field_of_study, semester, section) in home_classes {
        let key = class_key(field_of_study, semester, section);
        class_keys.insert(key.clone());
        home_class_keys.insert(key.clone());

        let entry = class_map.entry(key).or_insert_with(|| {
            (
                field_of_study.clone(),
                semester.clone(),
                section.clone(),
                HashSet::new(),
                true,
            )
        });
        entry.4 = true;
    }

    let mut allowed_classes = Vec::new();
    for (_k, (field_of_study, semester, section, subjects, is_home_teacher)) in class_map {
        let mut sorted_subjects: Vec<String> = subjects.into_iter().collect();
        sorted_subjects.sort();
        allowed_classes.push(json!({
            "field_of_study": field_of_study,
            "semester": semester,
            "section": section,
            "subjects": sorted_subjects,
            "is_home_teacher": is_home_teacher,
        }));
    }

    (class_keys, class_subject_keys, home_class_keys, allowed_classes)
}

async fn build_teacher_access_payload(state: &AppState, teacher_id: &str) -> Result<Value, String> {
    let mut subject_access = fetch_teacher_subject_access(state, teacher_id).await?;
    let mut home_classes = fetch_teacher_home_classes(state, teacher_id).await?;
    subject_access.sort();
    home_classes.sort();

    let (_class_keys, _class_subject_keys, _home_class_keys, allowed_classes) =
        build_teacher_access_summary(&subject_access, &home_classes);

    let subject_access_json: Vec<Value> = subject_access
        .into_iter()
        .map(|(field_of_study, semester, section, subject)| {
            json!({
                "field_of_study": field_of_study,
                "semester": semester,
                "section": section,
                "subject": subject,
            })
        })
        .collect();

    let home_classes_json: Vec<Value> = home_classes
        .into_iter()
        .map(|(field_of_study, semester, section)| {
            json!({
                "field_of_study": field_of_study,
                "semester": semester,
                "section": section,
            })
        })
        .collect();

    Ok(json!({
        "teacher_id": teacher_id,
        "subject_access": subject_access_json,
        "home_classes": home_classes_json,
        "allowed_classes": allowed_classes,
    }))
}

async fn check_user_exists(state: &AppState, email: &str, username: &str) -> Result<bool, ()> {
    if let Ok(row) = sqlx::query("SELECT id FROM users WHERE email=$1 LIMIT 1")
        .bind(email)
        .fetch_optional(&state.pg_pool)
        .await
    {
        if row.is_some() {
            return Ok(true);
        }
    }
    if let Ok(row) = sqlx::query("SELECT id FROM users WHERE username=$1 LIMIT 1")
        .bind(username)
        .fetch_optional(&state.pg_pool)
        .await
    {
        if row.is_some() {
            return Ok(true);
        }
    }
    Ok(false)
}

async fn auth_signup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !auth_rate_limit(&state, format!("signup:{}", get_token(&headers))) { return err(StatusCode::TOO_MANY_REQUESTS, "Too many auth attempts"); }
    let email = body.get("email").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let username = body.get("username").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    let role = body.get("role").and_then(|v| v.as_str()).unwrap_or("student");
    
    if username.is_empty() || email.is_empty() || password.is_empty() { return err(StatusCode::BAD_REQUEST, "Required fields missing"); }
    if password.len() < 8 { return err(StatusCode::BAD_REQUEST, "Password must be at least 8 characters"); }
    
    if check_user_exists(&state, &email, &username).await.unwrap_or(false) {
        return err(StatusCode::CONFLICT, "User already registered");
    }
    
    let user_id = new_id();
    let created = now_iso();
    let role_norm = if role == "admin" { "admin" } else if role == "teacher" { "teacher" } else { "student" };
    
    let mut field_opt: Option<String> = None;
    let mut sem_opt: Option<String> = None;
    let mut sec_opt: Option<String> = None;

    // Whitelist check
    if role_norm != "admin" {
        if role_norm == "student" {
            let auth_res = match sqlx::query("SELECT field_of_study, semester, section FROM authorized_students WHERE email = $1")
                .bind(&email)
                .fetch_optional(&state.pg_pool)
                .await {
                    Ok(v) => v,
                    Err(e) => return internal_err(e),
                };
            
            if let Some(row) = auth_res {
                let f: String = row.try_get("field_of_study").unwrap_or_else(|_| "".to_string());
                let s: String = row.try_get("semester").unwrap_or_else(|_| "".to_string());
                let sec: String = row.try_get("section").unwrap_or_else(|_| "".to_string());
                
                if !valid_branches().contains(f.as_str()) || !valid_semesters().contains(s.as_str()) || !valid_sections().contains(sec.as_str()) {
                    return err(StatusCode::BAD_REQUEST, "Whitelist data for this student is invalid. Contact Admin.");
                }
                
                field_opt = Some(f);
                sem_opt = Some(s);
                sec_opt = Some(sec);
            } else {
                return err(StatusCode::FORBIDDEN, "Your email is not in the authorized student list. Please contact administration.");
            }
        } else if role_norm == "teacher" {
            let auth_res = match sqlx::query("SELECT email FROM authorized_teachers WHERE email = $1")
                .bind(&email)
                .fetch_optional(&state.pg_pool)
                .await {
                    Ok(v) => v,
                    Err(e) => return internal_err(e),
                };
            if auth_res.is_none() {
                return err(StatusCode::FORBIDDEN, "Your email is not in the authorized teacher list. Please contact administration.");
            }
        }
    }

    let pwd_hash = hash_password(password);
    if let Err(e) = sqlx::query(
        "INSERT INTO users (id, email, username, password, created_at) VALUES ($1, $2, $3, $4, $5)",
    )
    .bind(&user_id)
    .bind(&email)
    .bind(&username)
    .bind(&pwd_hash)
    .bind(&created)
    .execute(&state.pg_pool)
    .await
    {
        let msg = e.to_string();
        if msg.to_lowercase().contains("unique") {
            return err(StatusCode::CONFLICT, "User already registered");
        }
        return internal_err(e);
    }
    if let Err(e) = sqlx::query(
        "INSERT INTO profiles (id, email, username, role, field_of_study, semester, section, created_at, updated_at) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9)",
    )
    .bind(&user_id)
    .bind(&email)
    .bind(&username)
    .bind(role_norm)
    .bind(&field_opt)
    .bind(&sem_opt)
    .bind(&sec_opt)
    .bind(&created)
    .bind(&created)
    .execute(&state.pg_pool)
    .await
    {
        return internal_err(e);
    }

    // Keep Scylla writes for compatibility while PostgreSQL is source-of-truth for relational reads.
    let _ = state.db.query_unpaged("INSERT INTO users (id, email, username, password, created_at) VALUES (?, ?, ?, ?, ?)", (&user_id, &email, &username, &pwd_hash, &created)).await;
    let _ = state.db.query_unpaged("INSERT INTO users_by_email (email, id) VALUES (?, ?)", (&email, &user_id)).await;
    let _ = state.db.query_unpaged("INSERT INTO users_by_username (username, id) VALUES (?, ?)", (&username, &user_id)).await;
    let _ = state.db.query_unpaged("INSERT INTO profiles (id, email, username, role, field_of_study, semester, section, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", (&user_id, &email, &username, &role_norm, &field_opt, &sem_opt, &sec_opt, &created, &created)).await;
    let _ = state.db.query_unpaged("INSERT INTO profiles_by_role (role, email, id, username, field_of_study, semester, section, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", (&role_norm, &email, &user_id, &username, &field_opt, &sem_opt, &sec_opt, &created, &created)).await;

    let created_profile = Profile {
        id: user_id.clone(),
        email: email.clone(),
        username: Some(username.clone()),
        role: role_norm.to_string(),
        field_of_study: field_opt.clone(),
        semester: sem_opt.clone(),
        section: sec_opt.clone(),
        rfid_uid: None,
        about_me: None,
        degrees: None,
        resume_url: None,
        payout_details: None,
    };
    if let Err(err_msg) = index_student_document(&state, &created_profile).await {
        eprintln!("warning: failed to index signup profile {}: {}", user_id, err_msg);
    }

    let mut token_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);
    let expires = (Utc::now() + Duration::hours(state.session_ttl_hours)).to_rfc3339();
    let thash = token_hash(&token);
    let session_id = new_id();
    
    let _ = state.db.query_unpaged("INSERT INTO sessions (token_hash, id, user_id, created_at, expires_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?)", (&thash, &session_id, &user_id, &created, &expires, &created)).await;
    let _ = state.db.query_unpaged("INSERT INTO sessions_by_user (user_id, expires_at, token_hash) VALUES (?, ?, ?)", (&user_id, &expires, &thash)).await;

    ok(json!({"user": {"id": user_id, "email": email, "username": username, "created_at": created}, "session": {"token": token, "expires_at": expires}}))
}

async fn matrix_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let _session = match session_user(&state, &headers).await {
        Some(s) => s,
        None => return err(StatusCode::UNAUTHORIZED, "Must be logged into NexU"),
    };
    let base_url = body.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("");
    let username = body.get("username").and_then(|v| v.as_str()).unwrap_or("");
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    let admin_token = std::env::var("MATRIX_ADMIN_TOKEN").unwrap_or_else(|_| "admin".to_string());
    if base_url.is_empty() || username.is_empty() || password.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Homeserver, username, and password required");
    }
    let url = format!("{}/_matrix/client/v3/register", base_url);
    let req_body = json!({ "username": username, "password": password, "auth": { "type": "m.login.dummy" } });
    let res = match state.http_client.post(&url).header("Authorization", format!("Bearer {}", admin_token)).json(&req_body).send().await {
        Ok(res) => res,
        Err(e) => return err(StatusCode::BAD_GATEWAY, &format!("Failed to connect to Matrix node: {}", e))
    };
    let status = res.status();
    let res_body: Value = match res.json().await {
        Ok(b) => b,
        Err(_) => return err(StatusCode::BAD_GATEWAY, "Invalid JSON from Matrix node")
    };
    if !status.is_success() {
        return (status, Json(res_body));
    }
    ok(res_body)
}

async fn auth_signin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !auth_rate_limit(&state, format!("signin:{}", get_token(&headers))) { return err(StatusCode::TOO_MANY_REQUESTS, "Too many auth attempts."); }
    let ident = body.get("identifier").and_then(|v| v.as_str()).unwrap_or("").trim().to_lowercase();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    if ident.is_empty() || password.is_empty() { return err(StatusCode::BAD_REQUEST, "Required fields missing"); }
    
    let user_row = match sqlx::query(
        "SELECT id, email, username, password, created_at FROM users WHERE email=$1 OR username=$1 LIMIT 1",
    )
    .bind(&ident)
    .fetch_optional(&state.pg_pool)
    .await
    {
        Ok(v) => v,
        Err(e) => return internal_err(e),
    };
    let Some(row) = user_row else { return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"); };
    let id: String = match row.try_get("id") {
        Ok(v) => v,
        Err(_) => return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"),
    };
    let email: String = match row.try_get("email") {
        Ok(v) => v,
        Err(_) => return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"),
    };
    let username: String = match row.try_get("username") {
        Ok(v) => v,
        Err(_) => return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"),
    };
    let u_pwd: String = match row.try_get("password") {
        Ok(v) => v,
        Err(_) => return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"),
    };
    let created_at: String = match row.try_get("created_at") {
        Ok(v) => v,
        Err(_) => return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"),
    };
    
    if !verify_password(password, &u_pwd) { return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"); }
    
    let mut token_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);
    let expires = (Utc::now() + Duration::hours(state.session_ttl_hours)).to_rfc3339();
    let thash = token_hash(&token);
    let session_id = new_id();
    let created = now_iso();
    
    let _ = state.db.query_unpaged("INSERT INTO sessions (token_hash, id, user_id, created_at, expires_at, last_seen_at) VALUES (?, ?, ?, ?, ?, ?)", (&thash, &session_id, &id, &created, &expires, &created)).await;
    let _ = state.db.query_unpaged("INSERT INTO sessions_by_user (user_id, expires_at, token_hash) VALUES (?, ?, ?)", (&id, &expires, &thash)).await;

    ok(json!({"user": {"id": id, "email": email, "username": username, "created_at": created_at}, "session": {"token": token, "expires_at": expires}}))
}

async fn auth_session(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(u) = session_user(&state, &headers).await {
        ok(json!({"session": {"user": {"id":u.id,"email":u.email,"username":u.username,"created_at":u.created_at}}}))
    } else {
        ok(json!({"session": Value::Null}))
    }
}

async fn auth_signout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let token = get_token(&headers);
    if !token.is_empty() {
        let _ = state.db.query_unpaged("DELETE FROM sessions WHERE token_hash=?", (token_hash(&token),)).await;
    }
    ok(json!({"ok": true}))
}

async fn list_students(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let (u, _) = match require_teacher(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };

    let requested_field = q.get("field").cloned().unwrap_or_else(|| "ALL".to_string());
    let field_filter = normalize_branch(&requested_field);
    let should_filter_by_field = !requested_field.trim().eq_ignore_ascii_case("ALL") && !field_filter.is_empty();
    let search_query = q
        .get("q")
        .map(|value| value.trim().to_lowercase())
        .unwrap_or_default();
    let page: i64 = q.get("page").and_then(|v| v.parse().ok()).unwrap_or(1);
    let page_size: i64 = q.get("page_size").and_then(|v| v.parse().ok()).unwrap_or(20);
    let offset = (page - 1) * page_size;

    let subject_access = match fetch_teacher_subject_access(&state, &u.id).await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let home_classes = match fetch_teacher_home_classes(&state, &u.id).await {
        Ok(v) => v,
        Err(e) => return internal_err(e),
    };
    let (allowed_class_keys, _allowed_class_subject_keys, _home_class_keys, _allowed_classes) =
        build_teacher_access_summary(&subject_access, &home_classes);

    if allowed_class_keys.is_empty() {
        return ok(json!({"data": []}));
    }

    let mut candidates: Vec<Profile> = if !search_query.is_empty() && state.meili_url.is_some() {
        match search_students_in_meili(
            &state,
            &search_query,
            if should_filter_by_field {
                Some(field_filter.as_str())
            } else {
                None
            },
        )
        .await
        {
            Ok(items) if !items.is_empty() => items,
            Ok(_) | Err(_) => Vec::new(),
        }
    } else {
        Vec::new()
    };

    if candidates.is_empty() {
        let rows = match sqlx::query(
            "SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles WHERE role='student' LIMIT $1 OFFSET $2",
        )
        .bind(page_size)
        .bind(offset)
        .fetch_all(&state.pg_pool)
        .await
        {
            Ok(v) => v,
            Err(e) => return internal_err(e),
        };
        for row in rows {
            let profile = Profile {
                id: match row.try_get("id") {
                    Ok(v) => v,
                    Err(_) => continue,
                },
                email: match row.try_get("email") {
                    Ok(v) => v,
                    Err(_) => continue,
                },
                username: row.try_get("username").ok().flatten(),
                role: "student".to_string(),
                field_of_study: row.try_get("field_of_study").ok().flatten(),
                semester: row.try_get("semester").ok().flatten(),
                section: row.try_get("section").ok().flatten(),
                rfid_uid: row.try_get("rfid_uid").ok().flatten(),
                about_me: row.try_get("about_me").ok().flatten(),
                degrees: row.try_get("degrees").ok().flatten(),
                resume_url: row.try_get("resume_url").ok().flatten(),
                payout_details: row.try_get("payout_details").ok().flatten(),
            };
            candidates.push(profile);
        }
    }

    let mut data = Vec::new();
    for p in candidates {
        let Some(field_of_study_val) = p.field_of_study.clone() else { continue; };
        let Some(semester_val) = p.semester.clone() else { continue; };
        let Some(section_val) = p.section.clone() else { continue; };

        let Some((norm_field, norm_sem, norm_sec)) =
            normalize_class_triplet(&field_of_study_val, &semester_val, &section_val)
        else {
            continue;
        };

        if should_filter_by_field && norm_field != field_filter {
            continue;
        }

        let student_class_key = class_key(&norm_field, &norm_sem, &norm_sec);
        if !allowed_class_keys.contains(&student_class_key) {
            continue;
        }

        if !search_query.is_empty() {
            let hay = format!(
                "{} {} {} {} {} {}",
                p.email.to_lowercase(),
                p.id.to_lowercase(),
                p.username.clone().unwrap_or_default().to_lowercase(),
                norm_field.to_lowercase(),
                norm_sem.to_lowercase(),
                norm_sec.to_lowercase()
            );
            if !hay.contains(&search_query) {
                continue;
            }
        }

        data.push(p);
    }
    ok(json!({"data": data}))
}

async fn profile_by_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "teacher" && reqp.id != id { return err(StatusCode::FORBIDDEN, "Access denied"); }
    
    let Some(p) = get_profile(&state, &id).await else { return ok(json!({"data": Value::Null})); };
    ok(json!({"data": json!({
        "id": p.id, "email": p.email, "username": p.username, "role": p.role, "field_of_study": p.field_of_study, 
        "semester": p.semester, "section": p.section, "about_me": p.about_me, "degrees": p.degrees, 
        "resume_url": p.resume_url, "payout_details": p.payout_details
    }) }))
}

async fn profile_link_rfid(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "admin" && u.id != id { return err(StatusCode::FORBIDDEN, "Access denied"); }
    let Some(target_profile) = get_profile(&state, &id).await else { return err(StatusCode::NOT_FOUND, "Profile not found"); };
    let rfid = body.get("rfid_uid").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if rfid.is_empty() { return err(StatusCode::BAD_REQUEST, "RFID UID is required"); }
    
    // First clear old one if it existed for this user (denormalization cleanup)
    if let Some(old_rfid) = target_profile.rfid_uid.clone() {
        let _ = state.db.query_unpaged("DELETE FROM profiles_by_rfid WHERE rfid_uid=?", (&old_rfid.to_string(),)).await;
    }

    let updated_at = now_iso();
    if let Err(e) = sqlx::query("UPDATE profiles SET rfid_uid=$1, updated_at=$2 WHERE id=$3")
        .bind(&rfid)
        .bind(&updated_at)
        .bind(&id)
        .execute(&state.pg_pool)
        .await
    {
        let msg = e.to_string();
        if msg.to_lowercase().contains("unique") {
            return err(StatusCode::CONFLICT, "RFID UID is already linked to another user");
        }
        return internal_err(e);
    }

    let _ = state.db.query_unpaged("INSERT INTO profiles_by_rfid (rfid_uid, id, role) VALUES (?, ?, ?)", (&rfid, &id, &target_profile.role)).await;
    ok(json!({"ok": true}))
}

async fn profile_update_meta(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "admin" && u.id != id { return err(StatusCode::FORBIDDEN, "Access denied"); }

    if reqp.role != "admin" {
        let admin_only_keys = [
            "role",
            "field_of_study",
            "semester",
            "section",
            "rfid_uid",
            "teacher_subject_access",
            "home_classes",
            "class_permissions",
            "attendance_permissions",
        ];
        if admin_only_keys.iter().any(|key| body.get(*key).is_some()) {
            return err(
                StatusCode::FORBIDDEN,
                "Only admins can update access-control fields",
            );
        }
    }
    
    let about_me = body.get("about_me").and_then(|v| v.as_str());
    let degrees = body.get("degrees").and_then(|v| v.as_str());
    let resume_url = body.get("resume_url").and_then(|v| v.as_str());
    let payout_details = body.get("payout_details").and_then(|v| v.as_str());

    if reqp.role == "teacher" && (about_me.is_some() || degrees.is_some() || resume_url.is_some() || payout_details.is_some()) {
        return err(
            StatusCode::FORBIDDEN,
            "Teachers cannot edit credential or profile metadata fields",
        );
    }

    let updated_at = now_iso();
    if let Some(am) = about_me {
        let _ = sqlx::query("UPDATE profiles SET about_me=$1, updated_at=$2 WHERE id=$3")
            .bind(am.to_string())
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }
    if let Some(deg) = degrees {
        let _ = sqlx::query("UPDATE profiles SET degrees=$1, updated_at=$2 WHERE id=$3")
            .bind(deg.to_string())
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }
    if let Some(ru) = resume_url {
        let _ = sqlx::query("UPDATE profiles SET resume_url=$1, updated_at=$2 WHERE id=$3")
            .bind(ru.to_string())
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }
    if let Some(pd) = payout_details {
        let _ = sqlx::query("UPDATE profiles SET payout_details=$1, updated_at=$2 WHERE id=$3")
            .bind(pd.to_string())
            .bind(&updated_at)
            .bind(&id)
            .execute(&state.pg_pool)
            .await;
    }

    if let Some(updated_profile) = get_profile(&state, &id).await {
        let _ = index_student_document(&state, &updated_profile).await;
    }
    
    ok(json!({"ok": true}))
}

async fn list_all_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "admin" { return err(StatusCode::FORBIDDEN, "Only admins can view all profiles"); }

    let rows = match sqlx::query(
        "SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles",
    )
    .fetch_all(&state.pg_pool)
    .await
    {
        Ok(v) => v,
        Err(e) => return internal_err(e),
    };

    let mut data = Vec::new();
    for row in rows {
        let id: String = match row.try_get("id") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let email: String = match row.try_get("email") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let username: Option<String> = row.try_get("username").ok().flatten();
        let role: String = match row.try_get("role") {
            Ok(v) => v,
            Err(_) => continue,
        };
        let field_of_study: Option<String> = row.try_get("field_of_study").ok().flatten();
        let semester: Option<String> = row.try_get("semester").ok().flatten();
        let section: Option<String> = row.try_get("section").ok().flatten();
        let rfid_uid: Option<String> = row.try_get("rfid_uid").ok().flatten();
        let about_me: Option<String> = row.try_get("about_me").ok().flatten();
        let degrees: Option<String> = row.try_get("degrees").ok().flatten();
        let resume_url: Option<String> = row.try_get("resume_url").ok().flatten();
        let payout_details: Option<String> = row.try_get("payout_details").ok().flatten();

        let mut attendance_percentage: Option<f64> = None;

        if role == "student" {
            if let Ok(att_res) = state.db.query_unpaged("SELECT status FROM attendance WHERE student_id=?", (&id,)).await {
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
                    } else { attendance_percentage = Some(0.0); }
                }
            }
        } else if role == "teacher" {
            if let Ok(att_res) = state.db.query_unpaged("SELECT status FROM teacher_attendance WHERE teacher_id=?", (&id,)).await {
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
                    } else { attendance_percentage = Some(0.0); }
                }
            }
        }

        data.push(json!({
            "id": id, "email": email, "username": username, "role": role,
            "field_of_study": field_of_study, "semester": semester, "section": section,
            "rfid_uid": rfid_uid, "about_me": about_me, "degrees": degrees,
            "resume_url": resume_url, "payout_details": payout_details,
            "attendance_percentage": attendance_percentage
        }));
    }
    ok(json!({"data": data}))
}

async fn teacher_my_access(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(StatusCode::FORBIDDEN, "Only teachers can access this endpoint");
    }

    match build_teacher_access_payload(&state, &u.id).await {
        Ok(data) => ok(json!({"data": data})),
        Err(e) => internal_err(e),
    }
}

async fn admin_get_teacher_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(teacher_id): Path<String>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only admins can manage teacher access");
    }

    let Some(target_profile) = get_profile(&state, &teacher_id).await else {
        return err(StatusCode::NOT_FOUND, "Teacher profile not found");
    };
    if target_profile.role != "teacher" {
        return err(StatusCode::BAD_REQUEST, "Target user is not a teacher");
    }

    match build_teacher_access_payload(&state, &teacher_id).await {
        Ok(data) => ok(json!({"data": data})),
        Err(e) => internal_err(e),
    }
}

async fn admin_add_teacher_subject_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(teacher_id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only admins can manage teacher access");
    }

    let Some(target_profile) = get_profile(&state, &teacher_id).await else {
        return err(StatusCode::NOT_FOUND, "Teacher profile not found");
    };
    if target_profile.role != "teacher" {
        return err(StatusCode::BAD_REQUEST, "Target user is not a teacher");
    }

    let field_input = body
        .get("field_of_study")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let semester_input = body.get("semester").and_then(|v| v.as_str()).unwrap_or("");
    let section_input = body.get("section").and_then(|v| v.as_str()).unwrap_or("");
    let subject_input = body.get("subject").and_then(|v| v.as_str()).unwrap_or("");

    let Some((field_of_study, semester, section)) =
        normalize_class_triplet(field_input, semester_input, section_input)
    else {
        return err(StatusCode::BAD_REQUEST, "Invalid class selector");
    };
    let Some(subject) = canonical_subject(subject_input) else {
        return err(StatusCode::BAD_REQUEST, "Invalid subject");
    };

    let updated_at = now_iso();
    if let Err(e) = sqlx::query(
        r#"
        INSERT INTO teacher_subject_access
          (teacher_id, field_of_study, semester, section, subject, updated_by, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6, $7)
        ON CONFLICT (teacher_id, field_of_study, semester, section, subject)
        DO UPDATE SET updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(&teacher_id)
    .bind(&field_of_study)
    .bind(&semester)
    .bind(&section)
    .bind(&subject)
    .bind(&u.id)
    .bind(&updated_at)
    .execute(&state.pg_pool)
    .await
    {
        return internal_err(e);
    }

    ok(json!({"ok": true}))
}

async fn admin_remove_teacher_subject_access(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(teacher_id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only admins can manage teacher access");
    }

    let Some(target_profile) = get_profile(&state, &teacher_id).await else {
        return err(StatusCode::NOT_FOUND, "Teacher profile not found");
    };
    if target_profile.role != "teacher" {
        return err(StatusCode::BAD_REQUEST, "Target user is not a teacher");
    }

    let field_input = body
        .get("field_of_study")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let semester_input = body.get("semester").and_then(|v| v.as_str()).unwrap_or("");
    let section_input = body.get("section").and_then(|v| v.as_str()).unwrap_or("");
    let subject_input = body.get("subject").and_then(|v| v.as_str()).unwrap_or("");

    let Some((field_of_study, semester, section)) =
        normalize_class_triplet(field_input, semester_input, section_input)
    else {
        return err(StatusCode::BAD_REQUEST, "Invalid class selector");
    };
    let Some(subject) = canonical_subject(subject_input) else {
        return err(StatusCode::BAD_REQUEST, "Invalid subject");
    };

    if let Err(e) = sqlx::query(
        "DELETE FROM teacher_subject_access WHERE teacher_id=$1 AND field_of_study=$2 AND semester=$3 AND section=$4 AND subject=$5",
    )
    .bind(&teacher_id)
    .bind(&field_of_study)
    .bind(&semester)
    .bind(&section)
    .bind(&subject)
    .execute(&state.pg_pool)
    .await
    {
        return internal_err(e);
    }

    ok(json!({"ok": true}))
}

async fn admin_assign_home_teacher_class(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(teacher_id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only admins can manage teacher access");
    }

    let Some(target_profile) = get_profile(&state, &teacher_id).await else {
        return err(StatusCode::NOT_FOUND, "Teacher profile not found");
    };
    if target_profile.role != "teacher" {
        return err(StatusCode::BAD_REQUEST, "Target user is not a teacher");
    }

    let field_input = body
        .get("field_of_study")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let semester_input = body.get("semester").and_then(|v| v.as_str()).unwrap_or("");
    let section_input = body.get("section").and_then(|v| v.as_str()).unwrap_or("");

    let Some((field_of_study, semester, section)) =
        normalize_class_triplet(field_input, semester_input, section_input)
    else {
        return err(StatusCode::BAD_REQUEST, "Invalid class selector");
    };

    let _previous_teacher_id: Option<String> = match sqlx::query(
        "SELECT teacher_id FROM class_home_teacher WHERE field_of_study=$1 AND semester=$2 AND section=$3 LIMIT 1",
    )
    .bind(&field_of_study)
    .bind(&semester)
    .bind(&section)
    .fetch_optional(&state.pg_pool)
    .await
    {
        Ok(Some(row)) => row.try_get("teacher_id").ok(),
        Ok(None) => None,
        Err(e) => return internal_err(e),
    };

    let updated_at = now_iso();
    if let Err(e) = sqlx::query(
        r#"
        INSERT INTO class_home_teacher (field_of_study, semester, section, teacher_id, updated_by, updated_at)
        VALUES ($1, $2, $3, $4, $5, $6)
        ON CONFLICT (field_of_study, semester, section)
        DO UPDATE SET teacher_id = EXCLUDED.teacher_id, updated_by = EXCLUDED.updated_by, updated_at = EXCLUDED.updated_at
        "#,
    )
    .bind(&field_of_study)
    .bind(&semester)
    .bind(&section)
    .bind(&teacher_id)
    .bind(&u.id)
    .bind(&updated_at)
    .execute(&state.pg_pool)
    .await
    {
        return internal_err(e);
    }

    ok(json!({"ok": true}))
}

async fn admin_remove_home_teacher_class(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(teacher_id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id).await else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only admins can manage teacher access");
    }

    let Some(target_profile) = get_profile(&state, &teacher_id).await else {
        return err(StatusCode::NOT_FOUND, "Teacher profile not found");
    };
    if target_profile.role != "teacher" {
        return err(StatusCode::BAD_REQUEST, "Target user is not a teacher");
    }

    let field_input = body
        .get("field_of_study")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    let semester_input = body.get("semester").and_then(|v| v.as_str()).unwrap_or("");
    let section_input = body.get("section").and_then(|v| v.as_str()).unwrap_or("");

    let Some((field_of_study, semester, section)) =
        normalize_class_triplet(field_input, semester_input, section_input)
    else {
        return err(StatusCode::BAD_REQUEST, "Invalid class selector");
    };

    let assigned_teacher_id: Option<String> = match sqlx::query(
        "SELECT teacher_id FROM class_home_teacher WHERE field_of_study=$1 AND semester=$2 AND section=$3 LIMIT 1",
    )
    .bind(&field_of_study)
    .bind(&semester)
    .bind(&section)
    .fetch_optional(&state.pg_pool)
    .await
    {
        Ok(Some(row)) => row.try_get("teacher_id").ok(),
        Ok(None) => None,
        Err(e) => return internal_err(e),
    };

    if assigned_teacher_id.as_deref().is_none() {
        return ok(json!({"ok": true}));
    }
    if assigned_teacher_id.as_deref() != Some(teacher_id.as_str()) {
        return err(
            StatusCode::CONFLICT,
            "Class is assigned to a different home teacher",
        );
    }

    if let Err(e) = sqlx::query(
        "DELETE FROM class_home_teacher WHERE field_of_study=$1 AND semester=$2 AND section=$3",
    )
    .bind(&field_of_study)
    .bind(&semester)
    .bind(&section)
    .execute(&state.pg_pool)
    .await
    {
        return internal_err(e);
    }

    ok(json!({"ok": true}))
}

async fn list_notifications(
    State(state): State<AppState>, headers: HeaderMap
) -> impl IntoResponse {
    let _ = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let res = match state.db.execute_unpaged(&state.list_notifications_stmt, ()).await {
        Ok(r) => r,
        Err(e) => return internal_err(e)
    };
    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok(notif) = row.into_typed::<Notification>() {
                data.push(notif);
            }
        }
    }
    ok(json!({"data": data}))
}

async fn create_notification(
    State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>
) -> impl IntoResponse {
    let (u, reqp) = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if reqp.role != "admin" { return err(StatusCode::FORBIDDEN, "Only admins can post notifications"); }

    let title = body.get("title").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let text = "".to_string(); // body removed per spec
    let file_url = body.get("file_url").and_then(|v| v.as_str()).map(|s| s.to_string());
    if title.is_empty() { return err(StatusCode::BAD_REQUEST, "Title required"); }

    let id = new_id();
    let created_at = now_iso();
    let author_name = reqp.username.unwrap_or(u.username);
    
    let _ = state.db.execute_unpaged(&state.insert_notification_stmt, (&created_at, &id, &title, &text, &file_url, &u.id, &author_name)).await;
    ok(json!({"ok": true}))
}

async fn attendance_for_student(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(student_id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let (u, reqp) = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };

    if reqp.role == "student" && reqp.id != student_id {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }
    if reqp.role != "student" && reqp.role != "teacher" && reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }

    let subject = q.get("subject").cloned().unwrap_or_else(|| "ALL".to_string());
    if subject != "ALL" && !valid_subjects().contains(subject.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid subject filter");
    }

    if reqp.role == "teacher" {
        let Some((student_field, student_semester, student_section)) =
            get_student_class_context(&state, &student_id).await
        else {
            return err(StatusCode::NOT_FOUND, "Student not found");
        };

        let subject_access = match fetch_teacher_subject_access(&state, &u.id).await {
            Ok(v) => v,
            Err(e) => return internal_err(e),
        };
        let home_classes = match fetch_teacher_home_classes(&state, &u.id).await {
            Ok(v) => v,
            Err(e) => return internal_err(e),
        };
        let (_class_keys, class_subject_keys, home_class_keys, _allowed_classes) =
            build_teacher_access_summary(&subject_access, &home_classes);

        let student_class_key = class_key(&student_field, &student_semester, &student_section);
        let can_view = if subject == "ALL" {
            home_class_keys.contains(&student_class_key)
        } else {
            home_class_keys.contains(&student_class_key)
                || class_subject_keys.contains(&class_subject_key(
                    &student_field,
                    &student_semester,
                    &student_section,
                    &subject,
                ))
        };

        if !can_view {
            return err(
                StatusCode::FORBIDDEN,
                "Not allowed to view attendance for this student/class",
            );
        }
    }

    let res = if subject == "ALL" {
        match state.db.execute_unpaged(&state.attendance_by_student_stmt, (&student_id,)).await {
            Ok(r) => r,
            Err(e) => return internal_err(e),
        }
    } else {
        match state.db.query_unpaged(
            "SELECT student_id, subject, date, id, status, marked_by, created_at, updated_at FROM attendance WHERE student_id=? AND subject=?",
            (&student_id, &subject),
        ).await {
            Ok(r) => r,
            Err(e) => return internal_err(e),
        }
    };

    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok((sid, subj, date, id, status, marked_by, created_at, updated_at)) = row.into_typed::<(String, String, String, String, String, String, String, String)>() {
                data.push(json!({
                    "id": id,
                    "student_id": sid,
                    "date": date,
                    "subject": subj,
                    "status": status,
                    "marked_by": marked_by,
                    "created_at": created_at,
                    "updated_at": updated_at
                }));
            }
        }
    }

    data.sort_by(|a, b| {
        let ad = a.get("date").and_then(Value::as_str).unwrap_or("");
        let bd = b.get("date").and_then(Value::as_str).unwrap_or("");
        bd.cmp(ad)
    });

    ok(json!({"data": data}))
}

async fn attendance_upsert(
    State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "teacher" && reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only teachers can save attendance");
    }

    let records = body
        .get("records")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if records.is_empty() {
        return err(StatusCode::BAD_REQUEST, "records must be a non-empty array");
    }

    let teacher_subject_keys = if reqp.role == "teacher" {
        let subject_access = match fetch_teacher_subject_access(&state, &u.id).await {
            Ok(v) => v,
            Err(e) => return internal_err(e),
        };
        let home_classes = match fetch_teacher_home_classes(&state, &u.id).await {
            Ok(v) => v,
            Err(e) => return internal_err(e),
        };
        let (_class_keys, class_subject_keys, _home_class_keys, _allowed_classes) =
            build_teacher_access_summary(&subject_access, &home_classes);
        class_subject_keys
    } else {
        HashSet::new()
    };

    let mut student_class_cache: HashMap<String, (String, String, String)> = HashMap::new();

    for record in records {
        let student_id = record
            .get("student_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let date = record
            .get("date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let subject = record
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let status = record
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_lowercase();
        let marked_by = if reqp.role == "admin" {
            record
                .get("marked_by")
                .and_then(|v| v.as_str())
                .unwrap_or(u.id.as_str())
                .trim()
                .to_string()
        } else {
            u.id.clone()
        };

        if student_id.is_empty() || !is_iso_date_only(&date) || !valid_subjects().contains(subject.as_str()) {
            return err(StatusCode::BAD_REQUEST, "Invalid attendance record payload");
        }
        if status != "present" && status != "absent" {
            return err(StatusCode::BAD_REQUEST, "Invalid attendance status");
        }

        if reqp.role == "teacher" {
            let class_ctx = if let Some(existing) = student_class_cache.get(&student_id) {
                existing.clone()
            } else {
                let Some(found) = get_student_class_context(&state, &student_id).await else {
                    return err(StatusCode::BAD_REQUEST, "Invalid student_id in attendance payload");
                };
                student_class_cache.insert(student_id.clone(), found.clone());
                found
            };

            let subject_key = class_subject_key(&class_ctx.0, &class_ctx.1, &class_ctx.2, &subject);
            if !teacher_subject_keys.contains(&subject_key) {
                return err(
                    StatusCode::FORBIDDEN,
                    "Not allowed to mark attendance for this class/subject",
                );
            }
        }

        let row_id = record
            .get("id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim()
            .to_string();
        let id = if row_id.is_empty() { new_id() } else { row_id };

        let now = now_iso();
        if let Err(e) = state.db.query_unpaged(
            "INSERT INTO attendance (student_id, subject, date, id, status, marked_by, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
            (&student_id, &subject, &date, &id, &status, &marked_by, &now, &now),
        ).await {
            return internal_err(e);
        }
    }

    ok(json!({"ok": true}))
}

async fn teacher_attendance_rfid_log(
    State(state): State<AppState>, Json(body): Json<Value>
) -> impl IntoResponse {
    let uid = body.get("uid").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let date = body.get("date").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if uid.is_empty() || date.is_empty() { return err(StatusCode::BAD_REQUEST, "uid and date required"); }
    
    // Reverse auth using RFID tag from PostgreSQL profile records.
    let teacher_id = match sqlx::query(
        "SELECT id FROM profiles WHERE rfid_uid=$1 AND role='teacher' LIMIT 1",
    )
    .bind(&uid)
    .fetch_optional(&state.pg_pool)
    .await
    {
        Ok(Some(row)) => match row.try_get::<String, _>("id") {
            Ok(v) => v,
            Err(_) => return err(StatusCode::NOT_FOUND, "Unregistered Tag"),
        },
        Ok(None) => return err(StatusCode::NOT_FOUND, "Unregistered Tag"),
        Err(e) => return internal_err(e),
    };
    let created_at = now_iso();
    let _ = state.db.query_unpaged("INSERT INTO teacher_attendance (teacher_id, date, status, updated_by, created_at, updated_at) VALUES (?, ?, 'present', 'hardware', ?, ?)", (&teacher_id, &date, &created_at, &created_at)).await;
    ok(json!({"ok": true}))
}

async fn teacher_attendance_update(
    State(state): State<AppState>, headers: HeaderMap, Json(body): Json<Value>
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let date = body.get("date").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    let status = body.get("status").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if date.is_empty() || status.is_empty() { return err(StatusCode::BAD_REQUEST, "Required fields missing"); }
    let updated = now_iso();
    let _ = state.db.query_unpaged("INSERT INTO teacher_attendance (teacher_id, date, status, updated_by, created_at, updated_at) VALUES (?, ?, ?, 'manual', ?, ?)", (&u.id, &date, &status, &updated, &updated)).await;
    ok(json!({"ok": true}))
}

async fn teacher_attendance_get(
    State(state): State<AppState>, headers: HeaderMap, Path(tid): Path<String>
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if u.id != tid { return err(StatusCode::FORBIDDEN, "Access Denied"); }
    
    let res = match state.db.query_unpaged("SELECT teacher_id, date, status, updated_by, created_at, updated_at FROM teacher_attendance WHERE teacher_id=?", (&tid.to_string(),)).await {
        Ok(r) => r,
        Err(e) => return internal_err(e)
    };
    
    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok((_tid, date, status, updated_by, created, updated)) = row.into_typed::<(String, String, String, Option<String>, String, String)>() {
                data.push(json!({"id": format!("{}-{}", &tid, &date), "teacher_id": &tid, "date": date, "status": status, "updated_by": updated_by, "created_at": created, "updated_at": updated}));
            }
        }
    }
    ok(json!({"data": data}))
}

fn sanitize_resource_object_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 255
        || trimmed.contains('/')
        || trimmed.contains('\\')
        || trimmed.contains("..")
    {
        return None;
    }
    if trimmed
        .chars()
        .all(|ch| ch.is_ascii_alphanumeric() || "._-".contains(ch))
    {
        return Some(trimmed.to_string());
    }
    None
}

fn resource_object_key_from_url(file_url: &str) -> Option<String> {
    let cleaned = file_url.trim();
    let without_query = cleaned.split('?').next().unwrap_or(cleaned);
    let idx = without_query.find(RESOURCE_UPLOADS_PREFIX)?;
    let suffix = &without_query[idx + RESOURCE_UPLOADS_PREFIX.len()..];
    sanitize_resource_object_key(suffix)
}

fn infer_content_type(file_name: &str) -> &'static str {
    if file_name.ends_with(".pdf") {
        return "application/pdf";
    }
    if file_name.ends_with(".doc") {
        return "application/msword";
    }
    if file_name.ends_with(".docx") {
        return "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
    }
    if file_name.ends_with(".ppt") {
        return "application/vnd.ms-powerpoint";
    }
    if file_name.ends_with(".pptx") {
        return "application/vnd.openxmlformats-officedocument.presentationml.presentation";
    }
    "application/octet-stream"
}

fn meili_filter_escape(input: &str) -> String {
    input.replace('\\', "\\\\").replace('"', "\\\"")
}

fn meili_request_with_auth(
    request: reqwest::RequestBuilder,
    api_key: Option<&str>,
) -> reqwest::RequestBuilder {
    match api_key {
        Some(key) if !key.trim().is_empty() => request.bearer_auth(key.trim()),
        _ => request,
    }
}

async fn ensure_bucket_exists(s3_client: &S3Client, bucket_name: &str) -> Result<(), String> {
    if s3_client.head_bucket().bucket(bucket_name).send().await.is_ok() {
        return Ok(());
    }
    s3_client
        .create_bucket()
        .bucket(bucket_name)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    Ok(())
}

async fn upload_object_bytes(
    s3_client: &S3Client,
    bucket_name: &str,
    object_key: &str,
    bytes: Vec<u8>,
    content_type: Option<&str>,
) -> Result<(), String> {
    let mut request = s3_client
        .put_object()
        .bucket(bucket_name)
        .key(object_key)
        .body(ByteStream::from(bytes));
    if let Some(value) = content_type {
        request = request.content_type(value.to_string());
    }
    request.send().await.map_err(|err| err.to_string())?;
    Ok(())
}

async fn object_exists_in_bucket(
    s3_client: &S3Client,
    bucket_name: &str,
    object_key: &str,
) -> bool {
    s3_client
        .head_object()
        .bucket(bucket_name)
        .key(object_key)
        .send()
        .await
        .is_ok()
}

async fn migrate_local_resource_uploads(
    s3_client: &S3Client,
    bucket_name: &str,
    resource_uploads_dir: &PathBuf,
) -> Result<(), String> {
    if !resource_uploads_dir.exists() {
        return Ok(());
    }
    let entries = std::fs::read_dir(resource_uploads_dir).map_err(|err| err.to_string())?;
    let mut migrated_count: usize = 0;

    for entry in entries {
        let entry = entry.map_err(|err| err.to_string())?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
            continue;
        };
        let Some(object_key) = sanitize_resource_object_key(name) else {
            continue;
        };

        if object_exists_in_bucket(s3_client, bucket_name, &object_key).await {
            continue;
        }

        let bytes = std::fs::read(&path).map_err(|err| err.to_string())?;
        upload_object_bytes(
            s3_client,
            bucket_name,
            &object_key,
            bytes,
            Some(infer_content_type(&object_key)),
        )
        .await?;
        migrated_count += 1;
    }

    if migrated_count > 0 {
        println!(
            "migrated {} local resource file(s) to bucket {}",
            migrated_count, bucket_name
        );
    }
    Ok(())
}

async fn ensure_meili_resources_index(
    http_client: &reqwest::Client,
    meili_url: &str,
    meili_api_key: Option<&str>,
    meili_index: &str,
) -> Result<(), String> {
    let create_url = format!("{}/indexes", meili_url.trim_end_matches('/'));
    let create_req = http_client
        .post(create_url)
        .json(&json!({ "uid": meili_index, "primaryKey": "id" }));
    let create_res = meili_request_with_auth(create_req, meili_api_key)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !create_res.status().is_success() && create_res.status().as_u16() != 409 {
        let status = create_res.status();
        let body = create_res.text().await.unwrap_or_default();
        return Err(format!("meili create index failed {} {}", status, body));
    }

    let settings_url = format!("{}/indexes/{}/settings", meili_url.trim_end_matches('/'), meili_index);
    let settings_req = http_client.patch(settings_url).json(&json!({
        "searchableAttributes": ["title", "subject", "type", "created_at"],
        "filterableAttributes": ["field_of_study", "semester", "section", "type", "subject"],
        "sortableAttributes": ["created_at"]
    }));
    let settings_res = meili_request_with_auth(settings_req, meili_api_key)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !settings_res.status().is_success() {
        let status = settings_res.status();
        let body = settings_res.text().await.unwrap_or_default();
        return Err(format!("meili settings update failed {} {}", status, body));
    }
    Ok(())
}

async fn ensure_meili_students_index(
    http_client: &reqwest::Client,
    meili_url: &str,
    meili_api_key: Option<&str>,
    meili_index: &str,
) -> Result<(), String> {
    let create_url = format!("{}/indexes", meili_url.trim_end_matches('/'));
    let create_req = http_client
        .post(create_url)
        .json(&json!({ "uid": meili_index, "primaryKey": "id" }));
    let create_res = meili_request_with_auth(create_req, meili_api_key)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !create_res.status().is_success() && create_res.status().as_u16() != 409 {
        let status = create_res.status();
        let body = create_res.text().await.unwrap_or_default();
        return Err(format!("meili create index failed {} {}", status, body));
    }

    let settings_url = format!("{}/indexes/{}/settings", meili_url.trim_end_matches('/'), meili_index);
    let settings_req = http_client.patch(settings_url).json(&json!({
        "searchableAttributes": ["username", "email", "field_of_study", "semester", "section"],
        "filterableAttributes": ["role", "field_of_study", "semester", "section"],
        "sortableAttributes": ["username", "email"]
    }));
    let settings_res = meili_request_with_auth(settings_req, meili_api_key)
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !settings_res.status().is_success() {
        let status = settings_res.status();
        let body = settings_res.text().await.unwrap_or_default();
        return Err(format!("meili settings update failed {} {}", status, body));
    }
    Ok(())
}

async fn index_resource_document(state: &AppState, resource: &Resource) -> Result<(), String> {
    let Some(meili_url) = state.meili_url.as_deref() else {
        return Ok(());
    };
    let endpoint = format!(
        "{}/indexes/{}/documents",
        meili_url.trim_end_matches('/'),
        state.meili_resources_index
    );
    let payload = vec![resource];
    let request = state.http_client.post(endpoint).json(&payload);
    let response = meili_request_with_auth(request, state.meili_api_key.as_deref())
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("meili document index failed {} {}", status, body));
    }
    Ok(())
}

async fn index_student_document(state: &AppState, profile: &Profile) -> Result<(), String> {
    if profile.role != "student" {
        return Ok(());
    }
    let Some(meili_url) = state.meili_url.as_deref() else {
        return Ok(());
    };
    let endpoint = format!(
        "{}/indexes/{}/documents",
        meili_url.trim_end_matches('/'),
        state.meili_students_index
    );
    let payload = vec![profile];
    let request = state.http_client.post(endpoint).json(&payload);
    let response = meili_request_with_auth(request, state.meili_api_key.as_deref())
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("meili student index failed {} {}", status, body));
    }
    Ok(())
}

async fn sync_students_index_from_postgres(state: &AppState) -> Result<(), String> {
    let Some(meili_url) = state.meili_url.as_deref() else {
        return Ok(());
    };
    let rows = sqlx::query(
        "SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles WHERE role='student'",
    )
    .fetch_all(&state.pg_pool)
    .await
    .map_err(|err| err.to_string())?;

    let mut profiles: Vec<Profile> = Vec::new();
    for row in rows {
        let profile = Profile {
            id: match row.try_get("id") {
                Ok(v) => v,
                Err(_) => continue,
            },
            email: match row.try_get("email") {
                Ok(v) => v,
                Err(_) => continue,
            },
            username: row.try_get("username").ok().flatten(),
            role: "student".to_string(),
            field_of_study: row.try_get("field_of_study").ok().flatten(),
            semester: row.try_get("semester").ok().flatten(),
            section: row.try_get("section").ok().flatten(),
            rfid_uid: row.try_get("rfid_uid").ok().flatten(),
            about_me: row.try_get("about_me").ok().flatten(),
            degrees: row.try_get("degrees").ok().flatten(),
            resume_url: row.try_get("resume_url").ok().flatten(),
            payout_details: row.try_get("payout_details").ok().flatten(),
        };
        profiles.push(profile);
    }
    if profiles.is_empty() {
        return Ok(());
    }

    let endpoint = format!(
        "{}/indexes/{}/documents",
        meili_url.trim_end_matches('/'),
        state.meili_students_index
    );
    let request = state.http_client.post(endpoint).json(&profiles);
    let response = meili_request_with_auth(request, state.meili_api_key.as_deref())
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("meili bulk student index failed {} {}", status, body));
    }
    Ok(())
}

async fn search_resources_in_meili(
    state: &AppState,
    field: &str,
    semester: &str,
    section: &str,
    search_term: &str,
) -> Result<Vec<Resource>, String> {
    let Some(meili_url) = state.meili_url.as_deref() else {
        return Err("meilisearch not configured".to_string());
    };
    let endpoint = format!(
        "{}/indexes/{}/search",
        meili_url.trim_end_matches('/'),
        state.meili_resources_index
    );
    let filter = format!(
        "field_of_study = \"{}\" AND semester = \"{}\" AND section = \"{}\"",
        meili_filter_escape(field),
        meili_filter_escape(semester),
        meili_filter_escape(section)
    );
    let request = state.http_client.post(endpoint).json(&json!({
        "q": search_term,
        "filter": filter,
        "limit": 200
    }));
    let response = meili_request_with_auth(request, state.meili_api_key.as_deref())
        .send()
        .await
        .map_err(|err| err.to_string())?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        return Err(format!("meili search failed {} {}", status, body));
    }

    let payload: Value = response.json().await.map_err(|err| err.to_string())?;
    let mut items: Vec<Resource> = Vec::new();
    if let Some(hits) = payload.get("hits").and_then(|value| value.as_array()) {
        for hit in hits {
            if let Ok(item) = serde_json::from_value::<Resource>(hit.clone()) {
                items.push(item);
            }
        }
    }
    Ok(items)
}

async fn fetch_resources_for_class(
    state: &AppState,
    field: &str,
    semester: &str,
    section: &str,
) -> Result<Vec<Resource>, String> {
    let response = state
        .db
        .execute_unpaged(&state.list_resources_stmt, (field, semester, section))
        .await
        .map_err(|err| err.to_string())?;

    let mut data: Vec<Resource> = Vec::new();
    if let Some(rows) = response.rows {
        for row in rows {
            if let Ok(resource) = row.into_typed::<Resource>() {
                data.push(resource);
            }
        }
    }
    Ok(data)
}

fn resource_matches_search_query(resource: &Resource, search_term: &str) -> bool {
    let q = search_term.trim().to_lowercase();
    if q.is_empty() {
        return true;
    }
    let title = resource.title.to_lowercase();
    let rtype = resource
        .resource_type
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    let subject = resource.subject.as_deref().unwrap_or_default().to_lowercase();
    let teacher_id = resource
        .teacher_id
        .as_deref()
        .unwrap_or_default()
        .to_lowercase();
    title.contains(&q) || rtype.contains(&q) || subject.contains(&q) || teacher_id.contains(&q)
}

async fn list_resources(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    let (_u, p) = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let field = q.get("field").cloned().unwrap_or_default();
    let semester = q.get("semester").cloned().unwrap_or_default();
    let section = q.get("section").cloned().unwrap_or_default();
    let search_term = q
        .get("q")
        .map(|value| value.trim().to_string())
        .unwrap_or_default();

    // Student constraints: cannot view resources for future semesters
    if p.role == "student" {
        let current_sem: i32 = p.semester.as_deref().unwrap_or("1").parse().unwrap_or(1);
        let requested_sem: i32 = semester.parse().unwrap_or(1);
        if requested_sem > current_sem {
            return err(StatusCode::FORBIDDEN, "Access denied: You cannot view resources for future semesters.");
        }
    }

    if field.is_empty() || semester.is_empty() || section.is_empty() {
        return ok(json!({"data": []}));
    }

    let data = if search_term.is_empty() {
        match fetch_resources_for_class(&state, &field, &semester, &section).await {
            Ok(items) => items,
            Err(error_msg) => return internal_err(error_msg),
        }
    } else if state.meili_url.is_some() {
        match search_resources_in_meili(&state, &field, &semester, &section, &search_term).await {
            Ok(items) if !items.is_empty() => items,
            Ok(_) => match fetch_resources_for_class(&state, &field, &semester, &section).await {
                Ok(items) => items
                    .into_iter()
                    .filter(|item| resource_matches_search_query(item, &search_term))
                    .collect(),
                Err(db_error_msg) => return internal_err(db_error_msg),
            },
            Err(error_msg) => {
                eprintln!("warning: meilisearch unavailable, using db fallback: {}", error_msg);
                match fetch_resources_for_class(&state, &field, &semester, &section).await {
                    Ok(items) => items
                        .into_iter()
                        .filter(|item| resource_matches_search_query(item, &search_term))
                        .collect(),
                    Err(db_error_msg) => return internal_err(db_error_msg),
                }
            }
        }
    } else {
        match fetch_resources_for_class(&state, &field, &semester, &section).await {
            Ok(items) => items
                .into_iter()
                .filter(|item| resource_matches_search_query(item, &search_term))
                .collect(),
            Err(error_msg) => return internal_err(error_msg),
        }
    };

    ok(json!({"data": data}))
}

async fn create_resource(State(state): State<AppState>, headers: HeaderMap, Json(body): Json<CreateResourceReq>) -> impl IntoResponse {
    let (u, p) = match require_teacher(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };

    if body.title.is_empty() || body.file_url.trim().is_empty() || body.field_of_study.is_empty() || body.semester.is_empty() || body.section.is_empty() || body.subject.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Missing required fields");
    }
    if !valid_branches().contains(body.field_of_study.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid field of study");
    }
    if !valid_semesters().contains(body.semester.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid semester");
    }
    if !valid_sections().contains(body.section.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid section");
    }
    if !valid_subjects().contains(body.subject.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid subject");
    }
    if body.rtype != "note" && body.rtype != "assignment" {
        return err(StatusCode::BAD_REQUEST, "Invalid resource type");
    }
    if body.rtype == "assignment" && body.deadline.as_ref().map(|d| !is_iso_date_only(d)).unwrap_or(true) {
        return err(StatusCode::BAD_REQUEST, "Deadline is required for assignments");
    }

    if p.role == "teacher" {
        let subject_access = fetch_teacher_subject_access(&state, &u.id).await.unwrap_or_default();
        let home_classes = fetch_teacher_home_classes(&state, &u.id).await.unwrap_or_default();
        let (_class_keys, class_subject_keys, _home_class_keys, _) = build_teacher_access_summary(&subject_access, &home_classes);

        let teaches_subj = class_subject_keys.contains(&class_subject_key(&body.field_of_study, &body.semester, &body.section, &body.subject));
        
        if !teaches_subj {
            return err(StatusCode::FORBIDDEN, "You do not have access to upload resources for this subject");
        }
    }

    let Some(object_key) = resource_object_key_from_url(&body.file_url) else {
        return err(StatusCode::BAD_REQUEST, "Invalid uploaded file path");
    };

    if !object_exists_in_bucket(&state.s3_client, &state.bucket_name, &object_key).await {
        let fallback_path = state.resource_uploads_dir.join(&object_key);
        if fallback_path.exists() {
            let bytes = match fs::read(&fallback_path).await {
                Ok(payload) => payload,
                Err(read_err) => {
                    return err(
                        StatusCode::INTERNAL_SERVER_ERROR,
                        &format!("failed to read fallback file: {}", read_err),
                    );
                }
            };
            if let Err(upload_err) = upload_object_bytes(
                &state.s3_client,
                &state.bucket_name,
                &object_key,
                bytes,
                Some(infer_content_type(&object_key)),
            )
            .await
            {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("failed to upload fallback file: {}", upload_err),
                );
            }
        } else {
            return err(StatusCode::BAD_REQUEST, "Uploaded file not found");
        }
    }

    let id = new_id();
    let created_at = now_iso();
    let deadline_val = body.deadline.unwrap_or_default();

    if let Err(e) = state.db.execute_unpaged(
        &state.insert_resource_stmt,
        (&body.field_of_study, &body.semester, &body.section, &created_at, &id, &body.title, &body.file_url, &body.rtype, &u.id, &deadline_val, &body.subject),
    ).await {
        return internal_err(e);
    }

    let indexed = Resource {
        field_of_study: body.field_of_study.clone(),
        semester: body.semester.clone(),
        section: body.section.clone(),
        created_at: created_at.clone(),
        id: id.clone(),
        title: body.title.clone(),
        file_url: Some(body.file_url.clone()),
        resource_type: Some(body.rtype.clone()),
        teacher_id: Some(u.id.clone()),
        deadline: if deadline_val.is_empty() {
            None
        } else {
            Some(deadline_val.clone())
        },
        subject: Some(body.subject.clone()),
    };
    if let Err(err_msg) = index_resource_document(&state, &indexed).await {
        eprintln!("warning: failed to index resource {} in meilisearch: {}", id, err_msg);
    }

    ok(json!({"ok": true, "id": id}))
}

async fn upload_resource_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "teacher" && reqp.role != "admin" {
        return err(StatusCode::FORBIDDEN, "Only teachers can upload resources");
    }

    if body.is_empty() || body.len() > MAX_FILE_DATA_URL_LEN {
        return err(StatusCode::BAD_REQUEST, "File size must be under 12MB");
    }

    let requested_name = q.get("name").cloned().unwrap_or_else(|| "resource.bin".to_string());
    let file_name = std::path::Path::new(&requested_name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("resource.bin");

    let mut safe: String = file_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    if safe.is_empty() {
        safe = "resource.bin".to_string();
    }

    let stored_name = format!("{}-{}", new_id(), safe);
    let content_type = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(|value| value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| infer_content_type(&stored_name).to_string());
    if let Err(upload_err) = upload_object_bytes(
        &state.s3_client,
        &state.bucket_name,
        &stored_name,
        body.to_vec(),
        Some(&content_type),
    )
    .await
    {
        return internal_err(upload_err);
    }

    ok(json!({"file_url": format!("{}{}", RESOURCE_UPLOADS_PREFIX, stored_name)}))
}

async fn get_resource_file(
    State(state): State<AppState>,
    Path(object_key): Path<String>,
) -> axum::response::Response {
    let Some(safe_key) = sanitize_resource_object_key(&object_key) else {
        return err(StatusCode::BAD_REQUEST, "Invalid file key").into_response();
    };

    if let Ok(object) = state
        .s3_client
        .get_object()
        .bucket(&state.bucket_name)
        .key(&safe_key)
        .send()
        .await
    {
        let content_type = object
            .content_type()
            .map(|value| value.to_string())
            .unwrap_or_else(|| infer_content_type(&safe_key).to_string());
        let bytes = match object.body.collect().await {
            Ok(aggregated) => aggregated.into_bytes(),
            Err(read_err) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("Failed to read object body: {}", read_err),
                )
                .into_response();
            }
        };
        let mut headers = HeaderMap::new();
        if let Ok(value) = header::HeaderValue::from_str(&content_type) {
            headers.insert(header::CONTENT_TYPE, value);
        }
        return (StatusCode::OK, headers, bytes).into_response();
    }

    let local_path = state.resource_uploads_dir.join(&safe_key);
    if local_path.exists() {
        let payload = match fs::read(&local_path).await {
            Ok(bytes) => bytes,
            Err(read_err) => {
                return err(
                    StatusCode::INTERNAL_SERVER_ERROR,
                    &format!("Failed to read fallback file: {}", read_err),
                )
                .into_response();
            }
        };
        let mut headers = HeaderMap::new();
        if let Ok(value) = header::HeaderValue::from_str(infer_content_type(&safe_key)) {
            headers.insert(header::CONTENT_TYPE, value);
        }
        return (StatusCode::OK, headers, payload).into_response();
    }

    err(StatusCode::NOT_FOUND, "File not found").into_response()
}
async fn create_submission(State(_state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>) -> impl IntoResponse { err(StatusCode::NOT_IMPLEMENTED, "Submission system not yet implemented") }
async fn list_assignments(State(_state): State<AppState>, _headers: HeaderMap) -> impl IntoResponse { ok(json!({"data": []})) }
async fn create_assignment(State(_state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn update_assignment(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn list_schedule(State(_state): State<AppState>, _headers: HeaderMap) -> impl IntoResponse { ok(json!({"data": []})) }
async fn create_schedule(State(_state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn delete_schedule(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn list_channels(State(_state): State<AppState>, _headers: HeaderMap) -> impl IntoResponse { ok(json!({"data": []})) }
async fn list_messages(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>) -> impl IntoResponse { ok(json!({"data": []})) }
async fn post_message(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>, Json(_body): Json<Value>) -> impl IntoResponse { err(StatusCode::NOT_IMPLEMENTED, "Messaging system not yet implemented") }

async fn init_directories() -> anyhow::Result<(PathBuf, PathBuf)> {
    let root = std::env::current_dir().context("failed to get current directory")?;
    let data_dir = root.join("data");
    let uploads_dir = data_dir.join("uploads");
    let resource_uploads_dir = uploads_dir.join("resources");
    std::fs::create_dir_all(&resource_uploads_dir).context("failed to create resource uploads directory")?;
    Ok((uploads_dir, resource_uploads_dir))
}

async fn init_s3(resource_uploads_dir: &PathBuf) -> anyhow::Result<(S3Client, String)> {
    let minio_endpoint = std::env::var("MINIO_ENDPOINT").unwrap_or_else(|_| "http://127.0.0.1:9000".to_string());
    let minio_access_key = std::env::var("MINIO_ACCESS_KEY").unwrap_or_else(|_| "nexu_admin".to_string());
    let minio_secret_key = std::env::var("MINIO_SECRET_KEY").unwrap_or_else(|_| "nexu_secret_123".to_string());
    let bucket_name = std::env::var("MINIO_BUCKET").unwrap_or_else(|_| "nexu-resources".to_string());
    let region = Region::new(std::env::var("MINIO_REGION").unwrap_or_else(|_| "us-east-1".to_string()));
    
    let shared_config = aws_config::defaults(BehaviorVersion::latest())
        .region(region.clone())
        .credentials_provider(Credentials::new(minio_access_key, minio_secret_key, None, None, "nexu-minio"))
        .load()
        .await;
    let s3_config = aws_sdk_s3::config::Builder::from(&shared_config)
        .endpoint_url(minio_endpoint)
        .region(region)
        .force_path_style(true)
        .build();
    let s3_client = S3Client::from_conf(s3_config);
    
    ensure_bucket_exists(&s3_client, &bucket_name).await.map_err(|e| anyhow::anyhow!(e))?;
    migrate_local_resource_uploads(&s3_client, &bucket_name, resource_uploads_dir).await.map_err(|e| anyhow::anyhow!(e))?;
    
    Ok((s3_client, bucket_name))
}

async fn init_meilisearch() -> anyhow::Result<(Option<String>, Option<String>, String, String)> {
    let meili_url = std::env::var("MEILI_URL").ok().map(|v| v.trim().trim_end_matches('/').to_string()).filter(|v| !v.is_empty());
    let meili_api_key = std::env::var("MEILI_MASTER_KEY").ok().filter(|v| !v.trim().is_empty());
    let meili_resources_index = std::env::var("MEILI_INDEX_RESOURCES").unwrap_or_else(|_| "resources".to_string());
    let meili_students_index = std::env::var("MEILI_INDEX_STUDENTS").unwrap_or_else(|_| "students".to_string());
    
    if let Some(ref url) = meili_url {
        let http_client = reqwest::Client::new();
        ensure_meili_resources_index(&http_client, url, meili_api_key.as_deref(), &meili_resources_index).await.map_err(|e| anyhow::anyhow!(e))?;
        ensure_meili_students_index(&http_client, url, meili_api_key.as_deref(), &meili_students_index).await.map_err(|e| anyhow::anyhow!(e))?;
    }
    
    Ok((meili_url, meili_api_key, meili_resources_index, meili_students_index))
}

async fn init_postgres() -> anyhow::Result<PgPool> {
    let database_url = std::env::var("DATABASE_URL").unwrap_or_else(|_| "postgres://nexu_admin:nexu_secret_123@127.0.0.1:5432/nexu".to_string());
    let pg_pool = PgPoolOptions::new()
        .max_connections(8)
        .connect(&database_url)
        .await
        .context("failed to connect to postgres")?;
    migrate_postgres(&pg_pool).await;
    Ok(pg_pool)
}

async fn init_scylla(pg_pool: &PgPool) -> anyhow::Result<Arc<Session>> {
    let uri = std::env::var("SCYLLA_URI").unwrap_or_else(|_| "127.0.0.1:9042".to_string());
    let mut builder = SessionBuilder::new();
    for node in uri.split(',') {
        builder = builder.known_node(node.trim());
    }
    let session = builder.build().await.context("failed to build scylla session")?;
    let db = Arc::new(session);
    migrate(&db).await;
    let _ = sync_relational_data_from_scylla_to_postgres(&db, pg_pool).await;
    Ok(db)
}
async fn perform_student_maintenance(state: &AppState) -> anyhow::Result<()> {
    let now = Utc::now();
    let current_year = now.year();
    let current_month = now.month();

    // Fetch all students from Postgres (single source of truth for relational data)
    // Fetch all students from Postgres
    let rows = match sqlx::query("SELECT id, email, role, semester, created_at FROM profiles WHERE role = 'student'")
        .fetch_all(&state.pg_pool)
        .await {
            Ok(v) => v,
            Err(_) => return Ok(()), // Skip if table not ready yet
        };

    for row in rows {
        let s_id: String = row.try_get("id").unwrap_or_default();
        let s_email: String = row.try_get("email").unwrap_or_default();
        let s_role: String = row.try_get("role").unwrap_or_default();
        let s_semester: Option<String> = row.try_get("semester").ok();
        let s_created_at: String = row.try_get("created_at").unwrap_or_default();

        let enrollment_date = match chrono::DateTime::parse_from_rfc3339(&s_created_at) {
            Ok(dt) => dt.with_timezone(&Utc),
            Err(_) => continue,
        };

        let years_diff = current_year - enrollment_date.year();
        let target_semester_val = (years_diff * 2) + (if current_month >= 8 { 1 } else { 0 });

        let (new_semester, new_role) = if target_semester_val > 8 {
            (Some("8".to_string()), "graduated".to_string())
        } else if target_semester_val <= 0 {
            (Some("1".to_string()), s_role.clone())
        } else {
            (Some(target_semester_val.to_string()), s_role.clone())
        };

        // Update if changed
        if new_semester != s_semester || new_role != s_role {
            let updated_at = now_iso();
            
            // 1. Update Postgres
            let _ = sqlx::query(
                "UPDATE profiles SET semester = $1, role = $2, updated_at = $3 WHERE id = $4"
            )
            .bind(&new_semester)
            .bind(&new_role)
            .bind(&updated_at)
            .bind(&s_id)
            .execute(&state.pg_pool)
            .await;

            // 2. Update Scylla
            let _ = state.db.query_unpaged(
                "UPDATE profiles SET semester = ?, role = ?, updated_at = ? WHERE id = ?",
                (&new_semester, &new_role, &updated_at, &s_id)
            ).await;

            // 3. Update profiles_by_role
            if new_role != s_role {
                let _ = state.db.query_unpaged(
                    "DELETE FROM profiles_by_role WHERE role = ? AND email = ?",
                    (&s_role, &s_email)
                ).await;
            }
            
            // Scylla UPDATE on clustering key is not allowed, so we use DELETE/INSERT if needed, 
            // but semester is not a key in profiles_by_role primary key, so UPDATE works.
            // Wait, profiles_by_role PK is (role, email). So if role changed, we must DELETE/INSERT.
            let profile = get_profile(state, &s_id).await;
            if let Some(p) = profile {
                let _ = state.db.query_unpaged(
                    "INSERT INTO profiles_by_role (role, email, id, field_of_study, semester, section, username, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    (&new_role, &s_email, &s_id, p.field_of_study, &new_semester, p.section, p.username, s_created_at.clone(), updated_at)
                ).await;
            }
            
            println!("Maintenance: Updated student {} to semester {} (role: {})", s_email, new_semester.as_deref().unwrap_or("?"), new_role);
        }
    }

    Ok(())
}
async fn admin_upload_student_whitelist(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let (_, reqp) = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if reqp.role != "admin" { return err(StatusCode::FORBIDDEN, "Admin access required"); }

    let content = String::from_utf8_lossy(&body);
    let mut lines = content.lines();
    
    let header = match lines.next() {
        Some(h) => h,
        None => return err(StatusCode::BAD_REQUEST, "Empty CSV file"),
    };

    let cols: Vec<String> = header.split(',').map(|s| s.trim().to_lowercase()).collect();
    
    let email_idx = cols.iter().position(|c| c.contains("email"));
    let field_idx = cols.iter().position(|c| c.contains("field") || c.contains("branch") || c.contains("course"));
    let sem_idx = cols.iter().position(|c| c.contains("semester") || c.contains("sem"));
    let sec_idx = cols.iter().position(|c| c.contains("section") || c.contains("sec"));

    if email_idx.is_none() || field_idx.is_none() || sem_idx.is_none() || sec_idx.is_none() {
        return err(StatusCode::BAD_REQUEST, "CSV missing required headers (email, field, semester, section)");
    }

    let e_idx = email_idx.unwrap();
    let f_idx = field_idx.unwrap();
    let sm_idx = sem_idx.unwrap();
    let sc_idx = sec_idx.unwrap();

    let mut count = 0;
    for line in lines {
        let parts: Vec<&str> = line.split(',').map(|s| s.trim()).collect();
        if parts.len() > e_idx && parts.len() > f_idx && parts.len() > sm_idx && parts.len() > sc_idx {
            let email = parts[e_idx].to_lowercase();
            let raw_field = parts[f_idx];
            let semester = parts[sm_idx];
            let section = parts[sc_idx].to_uppercase();
            
            let field = normalize_branch(raw_field);
            if !valid_branches().contains(field.as_str()) {
                continue; // Skip invalid branches or handle as error
            }

            let _ = sqlx::query(
                "INSERT INTO authorized_students (email, field_of_study, semester, section) VALUES ($1, $2, $3, $4) ON CONFLICT (email) DO UPDATE SET field_of_study=$2, semester=$3, section=$4"
            )
            .bind(&email)
            .bind(&field)
            .bind(semester)
            .bind(&section)
            .execute(&state.pg_pool).await;
            
            let _ = state.db.query_unpaged(
                "INSERT INTO authorized_students (email, field_of_study, semester, section) VALUES (?, ?, ?, ?)",
                (email, field, semester, section)
            ).await;
            
            count += 1;
        }
    }
    
    ok(json!({"success": true, "message": format!("Auto-extracted and uploaded {} students to whitelist", count)}))
}

async fn admin_upload_teacher_whitelist(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> impl IntoResponse {
    let (_, reqp) = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    if reqp.role != "admin" { return err(StatusCode::FORBIDDEN, "Admin access required"); }

    let content = String::from_utf8_lossy(&body);
    let mut count = 0;
    
    // CSV format: email
    for line in content.lines().skip(1) { // Skip header
        let email = line.trim().to_lowercase();
        if !email.is_empty() {
            let _ = sqlx::query(
                "INSERT INTO authorized_teachers (email) VALUES ($1) ON CONFLICT (email) DO NOTHING"
            )
            .bind(&email)
            .execute(&state.pg_pool).await;
            
            let _ = state.db.query_unpaged(
                "INSERT INTO authorized_teachers (email) VALUES (?)",
                (email,)
            ).await;
            
            count += 1;
        }
    }
    
    ok(json!({"success": true, "message": format!("Uploaded {} teachers to whitelist", count)}))
}
