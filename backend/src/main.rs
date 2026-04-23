use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use chrono::{Duration, Utc};
use scylla::{Session, SessionBuilder};
use rand::RngCore;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, HashMap, HashSet},
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::fs;
use tower_http::services::ServeDir;

const SESSION_TTL_HOURS: i64 = 24 * 14;
const MAX_AUTH_ATTEMPTS: u32 = 25;
const AUTH_WINDOW_SECS: i64 = 60 * 15;
#[allow(dead_code)]
const MAX_FILE_DATA_URL_LEN: usize = 12 * 1024 * 1024;
#[allow(dead_code)]
const MAX_RESOURCE_DATA_URL_LEN: usize = 16 * 1024 * 1024;
const MAX_API_BODY_BYTES: usize = 20 * 1024 * 1024;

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
async fn main() {
    let port = std::env::var("PORT")
        .ok()
        .and_then(|v| v.parse::<u16>().ok())
        .unwrap_or(3001);
    let root = std::env::current_dir().expect("cwd");
    let data_dir = root.join("data");
    let uploads_dir = data_dir.join("uploads");
    let resource_uploads_dir = uploads_dir.join("resources");
    std::fs::create_dir_all(&resource_uploads_dir).expect("create dirs");

    let uri = std::env::var("SCYLLA_URI").unwrap_or_else(|_| "127.0.0.1:9042".to_string());
    let mut builder = SessionBuilder::new();
    for node in uri.split(',') {
        builder = builder.known_node(node.trim());
    }
    let session = builder
        .build()
        .await
        .expect("scylla build");
    
    let db = Arc::new(session);
    migrate(&db).await;

    let get_profile_stmt = db.prepare("SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles WHERE id=?").await.expect("prepare profile query");
    let session_user_stmt = db.prepare("SELECT user_id, expires_at FROM sessions WHERE token_hash=?").await.expect("prepare session query");
    let user_by_id_stmt = db.prepare("SELECT id, email, username, password, created_at FROM users WHERE id=?").await.expect("prepare user query");
    let list_resources_stmt = db.prepare("SELECT field_of_study, semester, section, created_at, id, title, file_url, type AS resource_type, teacher_id, deadline, subject FROM resources WHERE field_of_study=? AND semester=? AND section=?").await.expect("prepare resources query");
    let insert_resource_stmt = db.prepare("INSERT INTO resources (field_of_study, semester, section, created_at, id, title, file_url, type, teacher_id, deadline, subject) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)").await.expect("prepare insert resource");
    let list_notifications_stmt = db.prepare("SELECT id, title, body, file_url, author_id, author_name, created_at FROM notifications WHERE partition='global'").await.expect("prepare list notifications");
    let insert_notification_stmt = db.prepare("INSERT INTO notifications (partition, created_at, id, title, body, file_url, author_id, author_name) VALUES ('global', ?, ?, ?, ?, ?, ?, ?)").await.expect("prepare insert notification");
    let list_students_stmt = db.prepare("SELECT id, email, username, role, field_of_study, semester, section, created_at, updated_at FROM profiles_by_role WHERE role='student'").await.expect("prepare list students");
    let attendance_by_student_stmt = db.prepare("SELECT student_id, subject, date, id, status, marked_by, created_at, updated_at FROM attendance WHERE student_id=?").await.expect("prepare attendance query");

    let state = AppState {
        db,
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
    };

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
        .route("/matrix/register", post(matrix_register))
        .layer(DefaultBodyLimit::max(MAX_API_BODY_BYTES));

    let app = Router::new()
        .nest("/api", api)
        .nest_service("/uploads", ServeDir::new("data/uploads"))
        .fallback_service(ServeDir::new("dist").append_index_html_on_directories(true))
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Nexu Rust server running on http://{}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await.expect("bind");
    axum::serve(listener, app).await.expect("serve");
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
        "CREATE TABLE IF NOT EXISTS notifications (partition text, created_at text, id text, title text, body text, file_url text, author_id text, author_name text, PRIMARY KEY (partition, created_at)) WITH CLUSTERING ORDER BY (created_at DESC)"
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

fn err(code: StatusCode, message: &str) -> (StatusCode, Json<Value>) {
    (code, Json(json!({"error": message})))
}
fn ok(data: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(data))
}

#[allow(dead_code)]
fn is_iso_date_only(v: &str) -> bool {
    Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(v)
}

fn valid_branches() -> HashSet<&'static str> { HashSet::from(["AIML", "IIOT", "CSE"]) }
fn valid_semesters() -> HashSet<&'static str> { HashSet::from(["1", "2", "3", "4", "5", "6", "7", "8"]) }
fn valid_sections() -> HashSet<&'static str> { HashSet::from(["A", "B", "C"]) }
fn valid_subjects() -> HashSet<&'static str> { HashSet::from(["Physics", "Chemistry", "Maths"]) }

fn normalize_branch(value: &str) -> String {
    value.trim().to_uppercase()
}

fn normalize_semester(value: &str) -> String {
    value.trim().to_string()
}

fn normalize_section(value: &str) -> String {
    value.trim().to_uppercase()
}

fn canonical_subject(value: &str) -> Option<String> {
    match value.trim().to_lowercase().as_str() {
        "physics" => Some("Physics".to_string()),
        "chemistry" => Some("Chemistry".to_string()),
        "maths" => Some("Maths".to_string()),
        _ => None,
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
    map.retain(|_, v| v.first_ts > now - AUTH_WINDOW_SECS);
    let entry = map.entry(key).or_insert(AttemptState { count: 0, first_ts: now });
    if now - entry.first_ts > AUTH_WINDOW_SECS {
        *entry = AttemptState { count: 1, first_ts: now };
        return true;
    }
    if entry.count >= MAX_AUTH_ATTEMPTS { return false; }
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
        let ures = state.db.execute_unpaged(&state.user_by_id_stmt, (user_id,)).await.ok()?;
        let urows = ures.rows.unwrap_or_default();
        if let Some(urow) = urows.into_iter().next() {
            return urow.into_typed::<User>().ok();
        }
    }
    None
}

async fn get_profile(state: &AppState, user_id: &str) -> Option<Profile> {
    let res = state.db.execute_unpaged(&state.get_profile_stmt, (user_id,)).await.ok()?;
    let rows = res.rows.unwrap_or_default();
    let row = rows.into_iter().next()?;
    row.into_typed::<Profile>().ok()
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
    let res = state
        .db
        .query_unpaged(
            "SELECT role, field_of_study, semester, section FROM profiles WHERE id=?",
            (student_id,),
        )
        .await
        .ok()?;
    let rows = res.rows.unwrap_or_default();
    let row = rows.into_iter().next()?;
    let (role, field_of_study, semester, section) =
        row.into_typed::<(String, Option<String>, Option<String>, Option<String>)>()
            .ok()?;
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
    let res = state
        .db
        .query_unpaged(
            "SELECT field_of_study, semester, section, subject FROM teacher_subject_access WHERE teacher_id=?",
            (teacher_id,),
        )
        .await
        .map_err(|e| format!("{}", e))?;

    let mut rows_data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok((field_of_study, semester, section, subject)) =
                row.into_typed::<(String, String, String, String)>()
            {
                if let Some((fos, sem, sec)) =
                    normalize_class_triplet(&field_of_study, &semester, &section)
                {
                    let canonical = canonical_subject(&subject).unwrap_or(subject);
                    rows_data.push((fos, sem, sec, canonical));
                }
            }
        }
    }
    Ok(rows_data)
}

async fn fetch_teacher_home_classes(
    state: &AppState,
    teacher_id: &str,
) -> Result<Vec<(String, String, String)>, String> {
    let res = state
        .db
        .query_unpaged(
            "SELECT field_of_study, semester, section FROM home_classes_by_teacher WHERE teacher_id=?",
            (teacher_id,),
        )
        .await
        .map_err(|e| format!("{}", e))?;

    let mut rows_data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok((field_of_study, semester, section)) =
                row.into_typed::<(String, String, String)>()
            {
                if let Some((fos, sem, sec)) =
                    normalize_class_triplet(&field_of_study, &semester, &section)
                {
                    rows_data.push((fos, sem, sec));
                }
            }
        }
    }
    Ok(rows_data)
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
    if let Ok(res) = state.db.query_unpaged("SELECT id FROM users_by_email WHERE email=?", (email,)).await {
        if let Some(rows) = res.rows { if !rows.is_empty() { return Ok(true); } }
    }
    if let Ok(res) = state.db.query_unpaged("SELECT id FROM users_by_username WHERE username=?", (username,)).await {
        if let Some(rows) = res.rows { if !rows.is_empty() { return Ok(true); } }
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
    let field = body.get("fieldOfStudy").and_then(|v| v.as_str()).unwrap_or("AIML");
    let semester = body.get("semester").and_then(|v| v.as_str()).unwrap_or("").trim();
    let section = body.get("section").and_then(|v| v.as_str()).unwrap_or("").trim().to_uppercase();
    if username.is_empty() || email.is_empty() || password.is_empty() { return err(StatusCode::BAD_REQUEST, "Required fields missing"); }
    if password.len() < 8 { return err(StatusCode::BAD_REQUEST, "Password must be at least 8 characters"); }
    
    if check_user_exists(&state, &email, &username).await.unwrap_or(false) {
        return err(StatusCode::CONFLICT, "User already registered");
    }
    
    let user_id = new_id();
    let created = now_iso();
    let role_norm = if role == "admin" { "admin" } else if role == "teacher" { "teacher" } else { "student" };
    if role_norm == "student" && (!valid_branches().contains(field) || !valid_semesters().contains(semester) || !valid_sections().contains(section.as_str())) {
        return err(StatusCode::BAD_REQUEST, "Invalid enrollment data");
    }

    let field_opt = if role_norm == "student" { Some(field) } else { None };
    let sem_opt = if role_norm == "student" { Some(semester) } else { None };
    let sec_opt = if role_norm == "student" { Some(section.as_str()) } else { None };

    // Perform inserts. Scylla allows batching but discrete queries for multiple tables are okay.
    let pwd_hash = hash_password(password);
    let _ = state.db.query_unpaged("INSERT INTO users (id, email, username, password, created_at) VALUES (?, ?, ?, ?, ?)", (&user_id, &email, &username, &pwd_hash, &created)).await;
    let _ = state.db.query_unpaged("INSERT INTO users_by_email (email, id) VALUES (?, ?)", (&email, &user_id)).await;
    let _ = state.db.query_unpaged("INSERT INTO users_by_username (username, id) VALUES (?, ?)", (&username, &user_id)).await;
    let _ = state.db.query_unpaged("INSERT INTO profiles (id, email, username, role, field_of_study, semester, section, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", (&user_id, &email, &username, &role_norm, &field_opt, &sem_opt, &sec_opt, &created, &created)).await;
    let _ = state.db.query_unpaged("INSERT INTO profiles_by_role (role, email, id, username, field_of_study, semester, section, created_at, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)", (&role_norm, &email, &user_id, &username, &field_opt, &sem_opt, &sec_opt, &created, &created)).await;

    let mut token_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);
    let expires = (Utc::now() + Duration::hours(SESSION_TTL_HOURS)).to_rfc3339();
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
    
    // Find user by email or username
    let mut db_id = None;
    if let Ok(res) = state.db.query_unpaged("SELECT id FROM users_by_email WHERE email=?", (&ident.to_string(),)).await {
        if let Some(mut rows) = res.rows { if let Some(row) = rows.pop() { db_id = row.into_typed::<(String,)>().ok().map(|t| t.0); } }
    }
    if db_id.is_none() {
        if let Ok(res) = state.db.query_unpaged("SELECT id FROM users_by_username WHERE username=?", (&ident.to_string(),)).await {
            if let Some(mut rows) = res.rows { if let Some(row) = rows.pop() { db_id = row.into_typed::<(String,)>().ok().map(|t| t.0); } }
        }
    }
    
    let Some(uid) = db_id else { return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"); };
    
    let mut u_data = None;
    if let Ok(res) = state.db.query_unpaged("SELECT id, email, username, password, created_at FROM users WHERE id=?", (&uid.to_string(),)).await {
        if let Some(mut rows) = res.rows {
            if let Some(row) = rows.pop() {
                u_data = row.into_typed::<(String, String, String, String, String)>().ok();
            }
        }
    }
    let Some((id, email, username, u_pwd, created_at)) = u_data else { return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"); };
    
    if !verify_password(password, &u_pwd) { return err(StatusCode::UNAUTHORIZED, "Invalid login credentials"); }
    
    let mut token_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);
    let expires = (Utc::now() + Duration::hours(SESSION_TTL_HOURS)).to_rfc3339();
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

    let subject_access = match fetch_teacher_subject_access(&state, &u.id).await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let home_classes = match fetch_teacher_home_classes(&state, &u.id).await {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
    };
    let (allowed_class_keys, _allowed_class_subject_keys, _home_class_keys, _allowed_classes) =
        build_teacher_access_summary(&subject_access, &home_classes);

    if allowed_class_keys.is_empty() {
        return ok(json!({"data": []}));
    }
    
    let res = match state.db.execute_unpaged(&state.list_students_stmt, ()).await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e))
    };
    
    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok(p) = row.into_typed::<Profile>() {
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

                data.push(p);
            }
        }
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
    let rfid = body.get("rfid_uid").and_then(|v| v.as_str()).unwrap_or("").trim().to_string();
    if rfid.is_empty() { return err(StatusCode::BAD_REQUEST, "RFID UID is required"); }
    
    // First clear old one if it existed for this user (denormalization cleanup)
    if let Some(old_rfid) = reqp.rfid_uid {
        let _ = state.db.query_unpaged("DELETE FROM profiles_by_rfid WHERE rfid_uid=?", (&old_rfid.to_string(),)).await;
    }
    
    let _ = state.db.query_unpaged("UPDATE profiles SET rfid_uid=? WHERE id=?", (&rfid, &id)).await;
    let _ = state.db.query_unpaged("INSERT INTO profiles_by_rfid (rfid_uid, id, role) VALUES (?, ?, ?)", (&rfid, &id, &reqp.role)).await;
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

    if let Some(am) = about_me { let _ = state.db.query_unpaged("UPDATE profiles SET about_me=? WHERE id=?", (&am.to_string(), &id)).await; }
    if let Some(deg) = degrees { let _ = state.db.query_unpaged("UPDATE profiles SET degrees=? WHERE id=?", (&deg.to_string(), &id)).await; }
    if let Some(ru) = resume_url { let _ = state.db.query_unpaged("UPDATE profiles SET resume_url=? WHERE id=?", (&ru.to_string(), &id)).await; }
    if let Some(pd) = payout_details { let _ = state.db.query_unpaged("UPDATE profiles SET payout_details=? WHERE id=?", (&pd.to_string(), &id)).await; }
    
    ok(json!({"ok": true}))
}

async fn list_all_profiles(
    State(state): State<AppState>,
    headers: HeaderMap,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    let Some(reqp) = get_profile(&state, &u.id).await else { return err(StatusCode::UNAUTHORIZED, "Unauthorized"); };
    if reqp.role != "admin" { return err(StatusCode::FORBIDDEN, "Only admins can view all profiles"); }

    let res = match state.db.query_unpaged("SELECT id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details FROM profiles", ()).await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e))
    };
    
    let mut data = Vec::new();
    if let Some(rows) = res.rows {
        for row in rows {
            if let Ok((id, email, username, role, field_of_study, semester, section, rfid_uid, about_me, degrees, resume_url, payout_details)) = row.into_typed::<(String, String, Option<String>, String, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>, Option<String>)>() {
                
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
        }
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
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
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
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, &e),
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
    if let Err(e) = state
        .db
        .query_unpaged(
            "INSERT INTO teacher_subject_access (teacher_id, field_of_study, semester, section, subject, updated_by, updated_at) VALUES (?, ?, ?, ?, ?, ?, ?)",
            (
                &teacher_id,
                &field_of_study,
                &semester,
                &section,
                &subject,
                &u.id,
                &updated_at,
            ),
        )
        .await
    {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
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

    if let Err(e) = state
        .db
        .query_unpaged(
            "DELETE FROM teacher_subject_access WHERE teacher_id=? AND field_of_study=? AND semester=? AND section=? AND subject=?",
            (&teacher_id, &field_of_study, &semester, &section, &subject),
        )
        .await
    {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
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

    let existing = match state
        .db
        .query_unpaged(
            "SELECT teacher_id FROM class_home_teacher WHERE field_of_study=? AND semester=? AND section=?",
            (&field_of_study, &semester, &section),
        )
        .await
    {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };

    let mut previous_teacher_id: Option<String> = None;
    if let Some(rows) = existing.rows {
        if let Some(row) = rows.into_iter().next() {
            if let Ok((tid,)) = row.into_typed::<(String,)>() {
                previous_teacher_id = Some(tid);
            }
        }
    }

    let updated_at = now_iso();
    if let Err(e) = state
        .db
        .query_unpaged(
            "INSERT INTO class_home_teacher (field_of_study, semester, section, teacher_id, updated_by, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
            (
                &field_of_study,
                &semester,
                &section,
                &teacher_id,
                &u.id,
                &updated_at,
            ),
        )
        .await
    {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }

    if let Err(e) = state
        .db
        .query_unpaged(
            "INSERT INTO home_classes_by_teacher (teacher_id, field_of_study, semester, section, updated_by, updated_at) VALUES (?, ?, ?, ?, ?, ?)",
            (
                &teacher_id,
                &field_of_study,
                &semester,
                &section,
                &u.id,
                &updated_at,
            ),
        )
        .await
    {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }

    if let Some(previous) = previous_teacher_id {
        if previous != teacher_id {
            let _ = state
                .db
                .query_unpaged(
                    "DELETE FROM home_classes_by_teacher WHERE teacher_id=? AND field_of_study=? AND semester=? AND section=?",
                    (&previous, &field_of_study, &semester, &section),
                )
                .await;
        }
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

    let existing = match state
        .db
        .query_unpaged(
            "SELECT teacher_id FROM class_home_teacher WHERE field_of_study=? AND semester=? AND section=?",
            (&field_of_study, &semester, &section),
        )
        .await
    {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };

    let mut assigned_teacher_id: Option<String> = None;
    if let Some(rows) = existing.rows {
        if let Some(row) = rows.into_iter().next() {
            if let Ok((tid,)) = row.into_typed::<(String,)>() {
                assigned_teacher_id = Some(tid);
            }
        }
    }

    if assigned_teacher_id.as_deref().is_none() {
        return ok(json!({"ok": true}));
    }
    if assigned_teacher_id.as_deref() != Some(teacher_id.as_str()) {
        return err(
            StatusCode::CONFLICT,
            "Class is assigned to a different home teacher",
        );
    }

    if let Err(e) = state
        .db
        .query_unpaged(
            "DELETE FROM class_home_teacher WHERE field_of_study=? AND semester=? AND section=?",
            (&field_of_study, &semester, &section),
        )
        .await
    {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    if let Err(e) = state
        .db
        .query_unpaged(
            "DELETE FROM home_classes_by_teacher WHERE teacher_id=? AND field_of_study=? AND semester=? AND section=?",
            (&teacher_id, &field_of_study, &semester, &section),
        )
        .await
    {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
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
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e))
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
            Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
        };
        let home_classes = match fetch_teacher_home_classes(&state, &u.id).await {
            Ok(v) => v,
            Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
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
            Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
        }
    } else {
        match state.db.query_unpaged(
            "SELECT student_id, subject, date, id, status, marked_by, created_at, updated_at FROM attendance WHERE student_id=? AND subject=?",
            (&student_id, &subject),
        ).await {
            Ok(r) => r,
            Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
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
            Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
        };
        let home_classes = match fetch_teacher_home_classes(&state, &u.id).await {
            Ok(v) => v,
            Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &e),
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
            return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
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
    
    // Reverse auth using RFID tag
    let mut tid = None;
    if let Ok(res) = state.db.query_unpaged("SELECT id FROM profiles_by_rfid WHERE rfid_uid=?", (&uid.to_string(),)).await {
        if let Some(mut rows) = res.rows { if let Some(row) = rows.pop() { tid = row.into_typed::<(String,)>().ok().map(|t| t.0); } }
    }
    let Some(teacher_id) = tid else { return err(StatusCode::NOT_FOUND, "Unregistered Tag"); };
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
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e))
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

async fn list_resources(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    let _ = match require_auth(&state, &headers).await {
        Ok(v) => v,
        Err(e) => return e,
    };
    let field = q.get("field").cloned().unwrap_or_default();
    let semester = q.get("semester").cloned().unwrap_or_default();
    let section = q.get("section").cloned().unwrap_or_default();

    if field.is_empty() || semester.is_empty() || section.is_empty() {
        return ok(json!({"data": []}));
    }

    let res = match state.db.execute_unpaged(
        &state.list_resources_stmt,
        (&field, &semester, &section),
    ).await {
        Ok(r) => r,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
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
    if body.rtype != "note" && body.rtype != "assignment" {
        return err(StatusCode::BAD_REQUEST, "Invalid resource type");
    }
    if body.rtype == "assignment" && body.deadline.as_ref().map(|d| !is_iso_date_only(d)).unwrap_or(true) {
        return err(StatusCode::BAD_REQUEST, "Deadline is required for assignments");
    }

    if p.role == "teacher" {
        let subject_access = fetch_teacher_subject_access(&state, &u.id).await.unwrap_or_default();
        let home_classes = fetch_teacher_home_classes(&state, &u.id).await.unwrap_or_default();
        let (_class_keys, class_subject_keys, home_class_keys, _) = build_teacher_access_summary(&subject_access, &home_classes);

        let is_home = home_class_keys.contains(&class_key(&body.field_of_study, &body.semester, &body.section));
        let teaches_subj = class_subject_keys.contains(&class_subject_key(&body.field_of_study, &body.semester, &body.section, &body.subject));
        
        if !is_home && !teaches_subj {
            return err(StatusCode::FORBIDDEN, "You do not have access to upload for this subject/class");
        }
    }

    // Persist only served file paths, never inline base64 payloads.
    if !body.file_url.starts_with("/uploads/resources/") || body.file_url.contains("..") {
        return err(StatusCode::BAD_REQUEST, "Invalid uploaded file path");
    }
    let relative = body.file_url.trim_start_matches("/uploads/");
    let stored = state.uploads_dir.join(relative);
    if !stored.starts_with(&state.resource_uploads_dir) || !stored.exists() {
        return err(StatusCode::BAD_REQUEST, "Uploaded file not found");
    }

    let id = new_id();
    let created_at = now_iso();
    let deadline_val = body.deadline.unwrap_or_default();

    if let Err(e) = state.db.execute_unpaged(
        &state.insert_resource_stmt,
        (&body.field_of_study, &body.semester, &body.section, &created_at, &id, &body.title, &body.file_url, &body.rtype, &u.id, &deadline_val, &body.subject),
    ).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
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
    if let Err(e) = fs::create_dir_all(&state.resource_uploads_dir).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }

    let path = state.resource_uploads_dir.join(&stored_name);
    if let Err(e) = fs::write(&path, body).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }

    ok(json!({"file_url": format!("/uploads/resources/{}", stored_name)}))
}
async fn create_submission(State(_state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn list_assignments(State(_state): State<AppState>, _headers: HeaderMap) -> impl IntoResponse { ok(json!({"data": []})) }
async fn create_assignment(State(_state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn update_assignment(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn list_schedule(State(_state): State<AppState>, _headers: HeaderMap) -> impl IntoResponse { ok(json!({"data": []})) }
async fn create_schedule(State(_state): State<AppState>, _headers: HeaderMap, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn delete_schedule(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>) -> impl IntoResponse { ok(json!({"ok": true})) }
async fn list_channels(State(_state): State<AppState>, _headers: HeaderMap) -> impl IntoResponse { ok(json!({"data": []})) }
async fn list_messages(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>) -> impl IntoResponse { ok(json!({"data": []})) }
async fn post_message(State(_state): State<AppState>, _headers: HeaderMap, Path(_id): Path<String>, Json(_body): Json<Value>) -> impl IntoResponse { ok(json!({"ok": true})) }
