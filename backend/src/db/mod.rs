use crate::core::*;
use crate::utils::*;
use aws_config::BehaviorVersion;
use aws_credential_types::Credentials;
use aws_sdk_s3::{config::Region, Client as S3Client};
use scylla::{Session, SessionBuilder};
use sqlx::{postgres::PgPoolOptions, PgPool};
use std::path::PathBuf;
use std::sync::Arc;
use tokio::fs;

pub async fn init_directories() -> anyhow::Result<(PathBuf, PathBuf)> {
    let uploads_dir = PathBuf::from("data/uploads");
    let resource_uploads_dir = PathBuf::from("data/resources");
    fs::create_dir_all(&uploads_dir).await?;
    fs::create_dir_all(&resource_uploads_dir).await?;
    Ok((uploads_dir, resource_uploads_dir))
}

pub async fn init_s3(_resource_uploads_dir: &PathBuf) -> anyhow::Result<(S3Client, String)> {
    let bucket_name = std::env::var("S3_BUCKET").unwrap_or_else(|_| "nexu-resources".to_string());
    let region = std::env::var("S3_REGION").unwrap_or_else(|_| "ap-south-1".to_string());
    let endpoint = std::env::var("S3_ENDPOINT").ok();
    let access_key = std::env::var("S3_ACCESS_KEY").ok();
    let secret_key = std::env::var("S3_SECRET_KEY").ok();

    let mut config_loader =
        aws_config::defaults(BehaviorVersion::latest()).region(Region::new(region));

    if let (Some(ak), Some(sk)) = (access_key, secret_key) {
        config_loader =
            config_loader.credentials_provider(Credentials::new(ak, sk, None, None, "static"));
    }
    if let Some(ep) = endpoint {
        config_loader = config_loader.endpoint_url(ep);
    }

    let config = config_loader.load().await;
    let s3_client = S3Client::new(&config);
    Ok((s3_client, bucket_name))
}

pub async fn init_meilisearch() -> anyhow::Result<(Option<String>, Option<String>, String, String)>
{
    let url = std::env::var("MEILI_URL").ok();
    let api_key = std::env::var("MEILI_API_KEY").ok();
    let resources_index =
        std::env::var("MEILI_RESOURCES_INDEX").unwrap_or_else(|_| "resources".to_string());
    let students_index =
        std::env::var("MEILI_STUDENTS_INDEX").unwrap_or_else(|_| "students".to_string());
    Ok((url, api_key, resources_index, students_index))
}

pub async fn init_postgres() -> anyhow::Result<PgPool> {
    let pg_url = std::env::var("DATABASE_URL").expect("DATABASE_URL must be set");
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&pg_url)
        .await?;
    migrate_postgres(&pool).await;
    Ok(pool)
}

pub async fn init_scylla(pg_pool: &PgPool) -> anyhow::Result<Arc<Session>> {
    let scylla_uri = std::env::var("SCYLLA_URI").unwrap_or_else(|_| "127.0.0.1:9042".to_string());
    let session = SessionBuilder::new().known_node(scylla_uri).build().await?;
    let session = Arc::new(session);
    migrate(&session).await;

    // Attempt sync
    if let Err(e) = sync_relational_data_from_scylla_to_postgres(&session, pg_pool).await {
        eprintln!("Warning: Initial sync failed: {}", e);
    }

    Ok(session)
}

pub async fn migrate(session: &Arc<Session>) {
    let rf = std::env::var("SCYLLA_RF").unwrap_or_else(|_| "3".to_string());
    session
        .query_unpaged(format!("CREATE KEYSPACE IF NOT EXISTS nexu WITH REPLICATION = {{ 'class' : 'SimpleStrategy', 'replication_factor' : {} }}", rf), ())
        .await
        .expect("create keyspace");
    session
        .use_keyspace("nexu", false)
        .await
        .expect("use keyspace");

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
        let _ = session.query_unpaged(t, ()).await;
    }
}

pub async fn migrate_postgres(pg_pool: &PgPool) {
    // Basic DDL
    let ddl = [
        "CREATE TABLE IF NOT EXISTS users (id TEXT PRIMARY KEY, email TEXT UNIQUE NOT NULL, username TEXT UNIQUE NOT NULL, password TEXT NOT NULL, created_at TEXT NOT NULL)",
        "CREATE TABLE IF NOT EXISTS profiles (id TEXT PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE, email TEXT NOT NULL, username TEXT, role TEXT NOT NULL, field_of_study TEXT, semester TEXT, section TEXT, rfid_uid TEXT UNIQUE, created_at TEXT NOT NULL, updated_at TEXT NOT NULL, about_me TEXT, degrees TEXT, resume_url TEXT, payout_details TEXT)",
        "CREATE TABLE IF NOT EXISTS profile_attendance_summary (profile_id TEXT PRIMARY KEY REFERENCES profiles(id) ON DELETE CASCADE, role TEXT NOT NULL, present_count BIGINT NOT NULL DEFAULT 0, total_count BIGINT NOT NULL DEFAULT 0, attendance_percentage DOUBLE PRECISION, updated_at TEXT NOT NULL)"
    ];
    for stmt in ddl {
        let _ = sqlx::query(stmt).execute(pg_pool).await;
    }

    let indexes = [
        "CREATE INDEX IF NOT EXISTS idx_profiles_role ON profiles(role)",
        "CREATE INDEX IF NOT EXISTS idx_profiles_field_sem_section ON profiles(field_of_study, semester, section)",
        "CREATE INDEX IF NOT EXISTS idx_profiles_email ON profiles(email)",
        "CREATE INDEX IF NOT EXISTS idx_profiles_updated_at ON profiles(updated_at)",
        "CREATE INDEX IF NOT EXISTS idx_profile_attendance_summary_role ON profile_attendance_summary(role)",
        "CREATE INDEX IF NOT EXISTS idx_profile_attendance_summary_updated_at ON profile_attendance_summary(updated_at)",
    ];
    for stmt in indexes {
        let _ = sqlx::query(stmt).execute(pg_pool).await;
    }
}

pub async fn sync_relational_data_from_scylla_to_postgres(
    _session: &Arc<Session>,
    _pg_pool: &PgPool,
) -> Result<(), String> {
    // Logic for sync... (simplified for brevity in this initial pass)
    Ok(())
}
