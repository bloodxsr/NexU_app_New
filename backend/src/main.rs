use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::IntoResponse,
    routing::{delete, get, patch, post, put},
    Json, Router,
};
use chrono::{Duration, Utc};
use r2d2::Pool;
use r2d2_sqlite::SqliteConnectionManager;
use rand::RngCore;
use regex::Regex;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::{HashMap, HashSet},
    net::SocketAddr,
    path::PathBuf,
    sync::{Arc, Mutex},
};
use tokio::fs;
use tower_http::services::ServeDir;

const SESSION_TTL_HOURS: i64 = 24 * 14;
const MAX_AUTH_ATTEMPTS: u32 = 25;
const AUTH_WINDOW_SECS: i64 = 60 * 15;
const MAX_FILE_DATA_URL_LEN: usize = 12 * 1024 * 1024;
const MAX_RESOURCE_DATA_URL_LEN: usize = 16 * 1024 * 1024;
const MAX_API_BODY_BYTES: usize = 20 * 1024 * 1024;

#[derive(Clone)]
struct AppState {
    db: Pool<SqliteConnectionManager>,
    auth_attempts: Arc<Mutex<HashMap<String, AttemptState>>>,
    uploads_dir: PathBuf,
    resource_uploads_dir: PathBuf,
    http_client: reqwest::Client,
}

#[derive(Clone)]
struct AttemptState {
    count: u32,
    first_ts: i64,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct User {
    id: String,
    email: String,
    username: String,
    password: String,
    created_at: String,
}

#[derive(Debug, Serialize, Deserialize, Clone)]
struct Profile {
    id: String,
    email: String,
    username: Option<String>,
    role: String,
    field_of_study: Option<String>,
    semester: Option<String>,
    section: Option<String>,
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

    let db_path = data_dir.join("nexu.db");
    let manager = SqliteConnectionManager::file(&db_path);
    let pool = Pool::new(manager).expect("pool");
    migrate(&pool);

    let state = AppState {
        db: pool,
        auth_attempts: Arc::new(Mutex::new(HashMap::new())),
        uploads_dir,
        resource_uploads_dir,
        http_client: reqwest::Client::new(),
    };

    let api = Router::new()
        .route("/auth/signup", post(auth_signup))
        .route("/auth/signin", post(auth_signin))
        .route("/auth/session", get(auth_session))
        .route("/auth/signout", post(auth_signout))
        .route("/profiles/students", get(list_students))
        .route("/profiles/:id", get(profile_by_id))
        .route(
            "/attendance/student/:student_id",
            get(attendance_for_student),
        )
        .route("/attendance/upsert", post(attendance_upsert))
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

fn migrate(pool: &Pool<SqliteConnectionManager>) {
    let conn = pool.get().expect("db");
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            username TEXT NOT NULL UNIQUE,
            password TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS profiles (
            id TEXT PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            username TEXT,
            role TEXT NOT NULL CHECK (role IN ('student', 'teacher')),
            field_of_study TEXT,
            semester TEXT,
            section TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS attendance (
            id TEXT PRIMARY KEY,
            student_id TEXT NOT NULL,
            date TEXT NOT NULL,
            subject TEXT NOT NULL,
            status TEXT NOT NULL CHECK (status IN ('present', 'absent')),
            marked_by TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL,
            UNIQUE (student_id, date, subject)
        );
        CREATE TABLE IF NOT EXISTS resources (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            file_url TEXT NOT NULL,
            type TEXT NOT NULL CHECK (type IN ('note', 'assignment')),
            teacher_id TEXT NOT NULL,
            field_of_study TEXT NOT NULL,
            semester TEXT,
            section TEXT,
            deadline TEXT,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS submissions (
            id TEXT PRIMARY KEY,
            student_id TEXT NOT NULL,
            resource_id TEXT NOT NULL,
            file_name TEXT NOT NULL,
            file_data_url TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS assignments (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            title TEXT NOT NULL,
            description TEXT,
            due_date TEXT NOT NULL,
            status TEXT NOT NULL CHECK (status IN ('pending', 'done')),
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS schedules (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            title TEXT NOT NULL,
            day TEXT NOT NULL,
            slot TEXT NOT NULL,
            location TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS channels (id TEXT PRIMARY KEY, name TEXT NOT NULL UNIQUE);
        CREATE TABLE IF NOT EXISTS channel_messages (
            id TEXT PRIMARY KEY,
            channel_id TEXT NOT NULL,
            sender_id TEXT NOT NULL,
            sender_email TEXT NOT NULL,
            body TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            user_agent TEXT,
            ip TEXT
        );
        CREATE INDEX IF NOT EXISTS sessions_user_id_idx ON sessions(user_id);
        CREATE INDEX IF NOT EXISTS sessions_expires_idx ON sessions(expires_at);
        "#,
    )
    .expect("migrate");
    conn.execute("ALTER TABLE profiles ADD COLUMN semester TEXT", [])
        .ok();
    conn.execute("ALTER TABLE profiles ADD COLUMN section TEXT", [])
        .ok();
    conn.execute("ALTER TABLE resources ADD COLUMN semester TEXT", [])
        .ok();
    conn.execute("ALTER TABLE resources ADD COLUMN section TEXT", [])
        .ok();
    conn.execute("ALTER TABLE submissions ADD COLUMN file_name TEXT", [])
        .ok();
    conn.execute("ALTER TABLE submissions ADD COLUMN file_data_url TEXT", [])
        .ok();
    conn.execute("ALTER TABLE submissions ADD COLUMN created_at TEXT", [])
        .ok();
    conn.execute(
        "UPDATE profiles SET semester='1' WHERE role='student' AND (semester IS NULL OR trim(semester)='')",
        [],
    )
    .ok();
    conn.execute(
        "UPDATE profiles SET section='A' WHERE role='student' AND (section IS NULL OR trim(section)='')",
        [],
    )
    .ok();
    conn.execute(
        "UPDATE resources SET semester='ALL' WHERE semester IS NULL OR trim(semester)=''",
        [],
    )
    .ok();
    conn.execute(
        "UPDATE resources SET section='ALL' WHERE section IS NULL OR trim(section)=''",
        [],
    )
    .ok();
    for (id, name) in [
        ("announcements", "Announcements"),
        ("faculty-desk", "Faculty Desk"),
        ("project-groups", "Project Groups"),
    ] {
        conn.execute(
            "INSERT OR IGNORE INTO channels (id, name) VALUES (?, ?)",
            params![id, name],
        )
        .ok();
    }
    ensure_auth_schema(&conn).ok();
}

fn ensure_auth_schema(conn: &Connection) -> Result<(), rusqlite::Error> {
    conn.execute_batch(
        r#"
        CREATE TABLE IF NOT EXISTS users (
            id TEXT PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            username TEXT NOT NULL UNIQUE,
            password TEXT NOT NULL,
            created_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS profiles (
            id TEXT PRIMARY KEY,
            email TEXT NOT NULL UNIQUE,
            username TEXT,
            role TEXT NOT NULL CHECK (role IN ('student', 'teacher')),
            field_of_study TEXT,
            semester TEXT,
            section TEXT,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        CREATE TABLE IF NOT EXISTS sessions (
            id TEXT PRIMARY KEY,
            user_id TEXT NOT NULL,
            token_hash TEXT NOT NULL UNIQUE,
            created_at TEXT NOT NULL,
            expires_at TEXT NOT NULL,
            last_seen_at TEXT NOT NULL,
            user_agent TEXT,
            ip TEXT
        );
        CREATE INDEX IF NOT EXISTS sessions_user_id_idx ON sessions(user_id);
        CREATE INDEX IF NOT EXISTS sessions_expires_idx ON sessions(expires_at);
        "#,
    )?;
    // Legacy-schema self-heal: add columns if an older table shape exists.
    conn.execute("ALTER TABLE users ADD COLUMN username TEXT", []).ok();
    conn.execute("ALTER TABLE users ADD COLUMN password TEXT", []).ok();
    conn.execute("ALTER TABLE users ADD COLUMN created_at TEXT", []).ok();
    conn.execute("ALTER TABLE profiles ADD COLUMN username TEXT", []).ok();
    conn.execute("ALTER TABLE profiles ADD COLUMN role TEXT", []).ok();
    conn.execute("ALTER TABLE profiles ADD COLUMN field_of_study TEXT", [])
        .ok();
    conn.execute("ALTER TABLE profiles ADD COLUMN created_at TEXT", [])
        .ok();
    conn.execute("ALTER TABLE profiles ADD COLUMN updated_at TEXT", [])
        .ok();
    conn.execute("ALTER TABLE sessions ADD COLUMN token_hash TEXT", [])
        .ok();
    conn.execute("ALTER TABLE sessions ADD COLUMN created_at TEXT", [])
        .ok();
    conn.execute("ALTER TABLE sessions ADD COLUMN expires_at TEXT", [])
        .ok();
    conn.execute("ALTER TABLE sessions ADD COLUMN last_seen_at TEXT", [])
        .ok();
    conn.execute("ALTER TABLE sessions ADD COLUMN user_agent TEXT", [])
        .ok();
    conn.execute("ALTER TABLE sessions ADD COLUMN ip TEXT", []).ok();
    Ok(())
}

fn err(code: StatusCode, message: &str) -> (StatusCode, Json<Value>) {
    (code, Json(json!({"error": message})))
}
fn ok(data: Value) -> (StatusCode, Json<Value>) {
    (StatusCode::OK, Json(data))
}

fn clean_text(v: &str, max: usize) -> String {
    v.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(max)
        .collect()
}
fn is_iso_date_only(v: &str) -> bool {
    Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap().is_match(v)
}

fn decode_base64(input: &str) -> Result<Vec<u8>, ()> {
    fn val(c: u8) -> Option<u8> {
        match c {
            b'A'..=b'Z' => Some(c - b'A'),
            b'a'..=b'z' => Some(c - b'a' + 26),
            b'0'..=b'9' => Some(c - b'0' + 52),
            b'+' => Some(62),
            b'/' => Some(63),
            _ => None,
        }
    }

    let mut bytes = Vec::with_capacity((input.len() * 3) / 4);
    let mut chunk = [0u8; 4];
    let mut n = 0usize;
    let mut pad = 0usize;

    for &b in input.as_bytes() {
        if b.is_ascii_whitespace() {
            continue;
        }
        if b == b'=' {
            chunk[n] = 0;
            n += 1;
            pad += 1;
        } else if let Some(v) = val(b) {
            chunk[n] = v;
            n += 1;
        } else {
            return Err(());
        }

        if n == 4 {
            bytes.push((chunk[0] << 2) | (chunk[1] >> 4));
            if pad < 2 {
                bytes.push((chunk[1] << 4) | (chunk[2] >> 2));
            }
            if pad == 0 {
                bytes.push((chunk[2] << 6) | chunk[3]);
            }
            n = 0;
            pad = 0;
        }
    }

    if n != 0 {
        return Err(());
    }
    Ok(bytes)
}
fn valid_subjects() -> HashSet<&'static str> {
    HashSet::from(["Physics", "Chemistry", "Maths"])
}
fn valid_branches() -> HashSet<&'static str> {
    HashSet::from(["AIML", "IIOT", "CSE"])
}
fn valid_semesters() -> HashSet<&'static str> {
    HashSet::from(["1", "2", "3", "4", "5", "6", "7", "8"])
}
fn valid_sections() -> HashSet<&'static str> {
    HashSet::from(["A", "B", "C"])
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
    headers
        .get("x-session-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string()
}

fn auth_rate_limit(state: &AppState, key: String) -> bool {
    let now = Utc::now().timestamp();
    let mut map = match state.auth_attempts.lock() {
        Ok(guard) => guard,
        // If a previous request panicked while holding the lock, recover instead of panicking again.
        Err(poisoned) => poisoned.into_inner(),
    };
    map.retain(|_, v| v.first_ts > now - AUTH_WINDOW_SECS);
    let entry = map.entry(key).or_insert(AttemptState {
        count: 0,
        first_ts: now,
    });
    if now - entry.first_ts > AUTH_WINDOW_SECS {
        *entry = AttemptState {
            count: 1,
            first_ts: now,
        };
        return true;
    }
    if entry.count >= MAX_AUTH_ATTEMPTS {
        return false;
    }
    entry.count += 1;
    true
}

fn session_user(state: &AppState, headers: &HeaderMap) -> Option<User> {
    let token = get_token(headers);
    if token.is_empty() {
        return None;
    }
    let conn = state.db.get().ok()?;
    ensure_auth_schema(&conn).ok()?;
    conn.execute(
        "DELETE FROM sessions WHERE expires_at <= ?",
        params![now_iso()],
    )
    .ok()?;
    conn.query_row(
        "SELECT u.id, u.email, u.username, u.password, u.created_at FROM sessions s JOIN users u ON u.id=s.user_id WHERE s.token_hash=? AND s.expires_at > ? LIMIT 1",
        params![token_hash(&token), now_iso()],
        |r| Ok(User{id:r.get(0)?, email:r.get(1)?, username:r.get(2)?, password:r.get(3)?, created_at:r.get(4)?})
    ).optional().ok()?
}

fn get_profile(state: &AppState, user_id: &str) -> Option<Profile> {
    let conn = state.db.get().ok()?;
    conn.query_row(
        "SELECT id, email, username, role, field_of_study, semester, section FROM profiles WHERE id=?",
        params![user_id],
        |r| {
            Ok(Profile {
                id: r.get(0)?,
                email: r.get(1)?,
                username: r.get(2)?,
                role: r.get(3)?,
                field_of_study: r.get(4)?,
                semester: r.get(5)?,
                section: r.get(6)?,
            })
        },
    )
    .optional()
    .ok()?
}

async fn auth_signup(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !auth_rate_limit(&state, format!("signup:{}", get_token(&headers))) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many auth attempts. Try again in a few minutes.",
        );
    }
    let email = body
        .get("email")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let username = body
        .get("username")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    let role = body
        .get("role")
        .and_then(|v| v.as_str())
        .unwrap_or("student");
    let field = body
        .get("fieldOfStudy")
        .and_then(|v| v.as_str())
        .unwrap_or("AIML");
    let semester = body
        .get("semester")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let section = body
        .get("section")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_uppercase();
    if username.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Username is required");
    }
    if email.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Email is required");
    }
    if password.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Password is required");
    }
    if password.len() < 8 {
        return err(
            StatusCode::BAD_REQUEST,
            "Password must be at least 8 characters",
        );
    }

    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    if let Err(e) = ensure_auth_schema(&conn) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    let existing: Option<String> = conn
        .query_row("SELECT id FROM users WHERE email=?", params![email], |r| {
            r.get(0)
        })
        .optional()
        .unwrap_or(None);
    if existing.is_some() {
        return err(StatusCode::CONFLICT, "User already registered");
    }
    let user_id = new_id();
    let created = now_iso();
    let role_norm = if role == "teacher" {
        "teacher"
    } else {
        "student"
    };
    if role_norm == "student" && !valid_branches().contains(field) {
        return err(StatusCode::BAD_REQUEST, "Invalid field of study");
    }
    if role_norm == "student" && !valid_semesters().contains(semester) {
        return err(StatusCode::BAD_REQUEST, "Invalid semester");
    }
    if role_norm == "student" && !valid_sections().contains(section.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid section");
    }
    let tx = match conn.unchecked_transaction() {
        Ok(tx) => tx,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    if let Err(e) = tx.execute(
        "INSERT INTO users (id,email,username,password,created_at) VALUES (?,?,?,?,?)",
        params![user_id, email, username, hash_password(password), created],
    ) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    if let Err(e) = tx.execute("INSERT INTO profiles (id,email,username,role,field_of_study,semester,section,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?,?)", params![user_id, email, username, role_norm, if role_norm=="student" {Some(field)} else {None}, if role_norm=="student" {Some(semester)} else {None}, if role_norm=="student" {Some(section)} else {None}, created, created]) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    if let Err(e) = tx.commit() {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }

    let mut token_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);
    let expires = (Utc::now() + Duration::hours(SESSION_TTL_HOURS)).to_rfc3339();
    if let Err(e) = conn.execute(
        "INSERT INTO sessions (id,user_id,token_hash,created_at,expires_at,last_seen_at,user_agent,ip) VALUES (?,?,?,?,?,?,?,?)",
        params![new_id(), user_id, token_hash(&token), now_iso(), expires, now_iso(), "", ""],
    ) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    ok(
        json!({"user": {"id": user_id, "email": email, "username": username, "created_at": created}, "session": {"user": {"id": user_id, "email": email, "username": username, "created_at": created}, "token": token, "expires_at": expires}}),
    )
}

async fn matrix_register(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    // SECURITY: Ensure the requester is an actively logged-in NexU user before 
    // abusing the Matrix Admin Token to provision accounts on the Synapse node.
    let _session = match session_user(&state, &headers) {
        Some(s) => s,
        None => return err(StatusCode::UNAUTHORIZED, "Must be logged into NexU to register a Matrix account"),
    };

    let base_url = body.get("baseUrl").and_then(|v| v.as_str()).unwrap_or("");
    let username = body.get("username").and_then(|v| v.as_str()).unwrap_or("");
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    
    // In production, you would fetch this from an ENV variable so it remains secret.
    // For local custom servers without one defined, we extract from environment or fallback.
    let admin_token = std::env::var("MATRIX_ADMIN_TOKEN").unwrap_or_else(|_| "admin".to_string());

    if base_url.is_empty() || username.is_empty() || password.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Homeserver, username, and password required");
    }

    let url = format!("{}/_matrix/client/v3/register", base_url);
    
    // Attempt standard Dummy registration as an Application Service
    let req_body = json!({
        "username": username,
        "password": password,
        "auth": {
            "type": "m.login.dummy"
        }
    });

    let res = match state.http_client.post(&url)
        .header("Authorization", format!("Bearer {}", admin_token))
        .json(&req_body)
        .send()
        .await
    {
        Ok(res) => res,
        Err(e) => return err(StatusCode::BAD_GATEWAY, &format!("Failed to connect to Matrix node: {}", e))
    };

    let status = res.status();
    let res_body: Value = match res.json().await {
        Ok(b) => b,
        Err(_) => return err(StatusCode::BAD_GATEWAY, "Invalid JSON from Matrix node")
    };

    if !status.is_success() {
        if status == StatusCode::FORBIDDEN && admin_token == "admin" {
            // It means MATRIX_ADMIN_TOKEN is missing or "admin" is not valid for this real deployment.
            return err(StatusCode::FORBIDDEN, "Matrix Server rejected registration. MATRIX_ADMIN_TOKEN environment variable not set or invalid for application service registration on this node.");
        }
        return (status, Json(res_body));
    }

    ok(res_body)
}

async fn auth_signin(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    if !auth_rate_limit(&state, format!("signin:{}", get_token(&headers))) {
        return err(
            StatusCode::TOO_MANY_REQUESTS,
            "Too many auth attempts. Try again in a few minutes.",
        );
    }
    let ident = body
        .get("identifier")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_lowercase();
    let password = body.get("password").and_then(|v| v.as_str()).unwrap_or("");
    if ident.is_empty() || password.is_empty() {
        return err(
            StatusCode::BAD_REQUEST,
            "Identifier and password are required",
        );
    }
    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    if let Err(e) = ensure_auth_schema(&conn) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    let user: Option<User> = conn
        .query_row(
            "SELECT id,email,username,password,created_at FROM users WHERE lower(email)=? OR lower(username)=? LIMIT 1",
            params![ident, ident],
            |r| {
                Ok(User {
                    id: r.get(0)?,
                    email: r.get(1)?,
                    username: r.get(2)?,
                    password: r.get(3)?,
                    created_at: r.get(4)?,
                })
            },
        )
        .optional()
        .unwrap_or(None);
    let Some(user) = user else {
        return err(StatusCode::UNAUTHORIZED, "Invalid login credentials");
    };
    if !verify_password(password, &user.password) {
        return err(StatusCode::UNAUTHORIZED, "Invalid login credentials");
    }
    let mut token_bytes = [0u8; 32];
    rand::rngs::OsRng.fill_bytes(&mut token_bytes);
    let token = hex::encode(token_bytes);
    let expires = (Utc::now() + Duration::hours(SESSION_TTL_HOURS)).to_rfc3339();
    if let Err(e) = conn.execute(
        "INSERT INTO sessions (id,user_id,token_hash,created_at,expires_at,last_seen_at,user_agent,ip) VALUES (?,?,?,?,?,?,?,?)",
        params![new_id(), user.id, token_hash(&token), now_iso(), expires, now_iso(), "", ""],
    ) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    ok(
        json!({"user": {"id": user.id, "email": user.email, "username": user.username, "created_at": user.created_at}, "session": {"user": {"id": user.id, "email": user.email, "username": user.username, "created_at": user.created_at}, "token": token, "expires_at": expires}}),
    )
}

async fn auth_session(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    if let Some(u) = session_user(&state, &headers) {
        ok(
            json!({"session": {"user": {"id":u.id,"email":u.email,"username":u.username,"created_at":u.created_at}}}),
        )
    } else {
        ok(json!({"session": Value::Null}))
    }
}

async fn auth_signout(State(state): State<AppState>, headers: HeaderMap) -> impl IntoResponse {
    let token = get_token(&headers);
    if !token.is_empty() {
        state
            .db
            .get()
            .unwrap()
            .execute(
                "DELETE FROM sessions WHERE token_hash=?",
                params![token_hash(&token)],
            )
            .ok();
    }
    ok(json!({"ok": true}))
}

async fn list_students(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(p) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if p.role != "teacher" {
        return err(StatusCode::FORBIDDEN, "Only teachers can view all students");
    }
    let field = q.get("field").cloned().unwrap_or_else(|| "ALL".to_string());
    let semester = q
        .get("semester")
        .cloned()
        .unwrap_or_else(|| "ALL".to_string());
    let section = q
        .get("section")
        .map(|v| v.to_uppercase())
        .unwrap_or_else(|| "ALL".to_string());
    if field != "ALL" && !valid_branches().contains(field.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid branch filter");
    }
    if semester != "ALL" && !valid_semesters().contains(semester.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid semester filter");
    }
    if section != "ALL" && !valid_sections().contains(section.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid section filter");
    }
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    let mut stmt = match conn.prepare("SELECT id,email,username,role,field_of_study,semester,section,created_at,updated_at FROM profiles WHERE role='student' AND (?='ALL' OR field_of_study=?) AND (?='ALL' OR semester=?) AND (?='ALL' OR section=?) ORDER BY email ASC LIMIT ? OFFSET ?") {
        Ok(s) => s,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    let rows = match stmt.query_map(params![field, field, semester, semester, section, section, limit, offset], |r| {
        Ok(json!({"id":r.get::<_,String>(0)?,"email":r.get::<_,String>(1)?,"username":r.get::<_,Option<String>>(2)?,"role":r.get::<_,String>(3)?,"field_of_study":r.get::<_,Option<String>>(4)?,"semester":r.get::<_,Option<String>>(5)?,"section":r.get::<_,Option<String>>(6)?,"created_at":r.get::<_,String>(7)?,"updated_at":r.get::<_,String>(8)?}))
    }) {
        Ok(rows) => rows,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    let data: Vec<Value> = rows.filter_map(Result::ok).collect();
    ok(json!({"data": data}))
}

async fn profile_by_id(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" && reqp.id != id {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }
    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    let row: Option<Value> = match conn
        .query_row(
            "SELECT id,email,username,role,field_of_study,semester,section,created_at,updated_at FROM profiles WHERE id=?",
            params![id],
            |r| {
                Ok(json!({"id":r.get::<_,String>(0)?,"email":r.get::<_,String>(1)?,"username":r.get::<_,Option<String>>(2)?,"role":r.get::<_,String>(3)?,"field_of_study":r.get::<_,Option<String>>(4)?,"semester":r.get::<_,Option<String>>(5)?,"section":r.get::<_,Option<String>>(6)?,"created_at":r.get::<_,String>(7)?,"updated_at":r.get::<_,String>(8)?}))
            },
        )
        .optional()
    {
        Ok(v) => v,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    ok(json!({"data": row}))
}

async fn attendance_for_student(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(student_id): Path<String>,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role == "student" && reqp.id != student_id {
        return err(StatusCode::FORBIDDEN, "Access denied");
    }
    let subject = q.get("subject").cloned().unwrap_or_else(|| "ALL".into());
    if subject != "ALL" && !valid_subjects().contains(subject.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid subject filter");
    }
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = state.db.get().unwrap();
    let mut stmt = if subject == "ALL" {
        conn.prepare("SELECT * FROM attendance WHERE student_id=? ORDER BY date DESC LIMIT ? OFFSET ?")
            .unwrap()
    } else {
        conn.prepare("SELECT * FROM attendance WHERE student_id=? AND subject=? ORDER BY date DESC LIMIT ? OFFSET ?")
            .unwrap()
    };
    let data: Vec<Value> = if subject == "ALL" {
        stmt.query_map(params![student_id, limit, offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"student_id":r.get::<_,String>(1)?,"date":r.get::<_,String>(2)?,"subject":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"marked_by":r.get::<_,String>(5)?,"created_at":r.get::<_,String>(6)?,"updated_at":r.get::<_,String>(7)?})))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    } else {
        stmt.query_map(params![student_id, subject, limit, offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"student_id":r.get::<_,String>(1)?,"date":r.get::<_,String>(2)?,"subject":r.get::<_,String>(3)?,"status":r.get::<_,String>(4)?,"marked_by":r.get::<_,String>(5)?,"created_at":r.get::<_,String>(6)?,"updated_at":r.get::<_,String>(7)?})))
            .unwrap()
            .filter_map(Result::ok)
            .collect()
    };
    ok(json!({"data": data}))
}

async fn attendance_upsert(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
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
    let conn = state.db.get().unwrap();
    let tx = conn.unchecked_transaction().unwrap();
    for record in records {
        let student_id = record
            .get("student_id")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let date = record
            .get("date")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let subject = record
            .get("subject")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .trim();
        let status = if record
            .get("status")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .eq_ignore_ascii_case("present")
        {
            "present"
        } else {
            "absent"
        };
        if student_id.is_empty() || !is_iso_date_only(date) || !valid_subjects().contains(subject) {
            return err(StatusCode::BAD_REQUEST, "Invalid attendance record payload");
        }
        tx.execute("INSERT INTO attendance (id,student_id,date,subject,status,marked_by,created_at,updated_at) VALUES (?,?,?,?,?,?,?,?) ON CONFLICT(student_id,date,subject) DO UPDATE SET status=excluded.status,marked_by=excluded.marked_by,updated_at=excluded.updated_at", params![new_id(), student_id, date, subject, status, reqp.id, now_iso(), now_iso()]).unwrap();
    }
    tx.commit().unwrap();
    ok(json!({"ok": true}))
}

async fn list_resources(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let field = if reqp.role == "student" {
        reqp.field_of_study.clone().unwrap_or_default()
    } else {
        q.get("field").cloned().unwrap_or_default()
    };
    let semester = if reqp.role == "student" {
        reqp.semester.clone().unwrap_or_default()
    } else {
        q.get("semester").cloned().unwrap_or_default()
    };
    let section = if reqp.role == "student" {
        reqp.section.clone().unwrap_or_default()
    } else {
        q.get("section")
            .map(|v| v.to_uppercase())
            .unwrap_or_default()
    };
    if !valid_branches().contains(field.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid field of study");
    }
    if !valid_semesters().contains(semester.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid semester");
    }
    if !valid_sections().contains(section.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid section");
    }
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    let mut stmt = match conn.prepare("SELECT id,title,file_url,type,teacher_id,field_of_study,semester,section,deadline,created_at FROM resources WHERE field_of_study=? AND (semester=? OR semester IS NULL OR semester='ALL') AND (section=? OR section IS NULL OR section='ALL') ORDER BY created_at DESC LIMIT ? OFFSET ?") {
        Ok(s) => s,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    let rows = match stmt.query_map(params![field, semester, section, limit, offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"title":r.get::<_,String>(1)?,"file_url":r.get::<_,String>(2)?,"type":r.get::<_,String>(3)?,"teacher_id":r.get::<_,String>(4)?,"field_of_study":r.get::<_,String>(5)?,"semester":r.get::<_,Option<String>>(6)?,"section":r.get::<_,Option<String>>(7)?,"deadline":r.get::<_,Option<String>>(8)?,"created_at":r.get::<_,String>(9)?}))) {
        Ok(rows) => rows,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    ok(json!({"data": rows.filter_map(Result::ok).collect::<Vec<_>>()}))
}

async fn upload_resource_pdf(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
    body: Bytes,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(StatusCode::FORBIDDEN, "Only teachers can upload resources");
    }
    if body.len() == 0 || body.len() > MAX_FILE_DATA_URL_LEN {
        return err(StatusCode::BAD_REQUEST, "PDF file size must be under 12MB");
    }
    let name = q
        .get("name")
        .cloned()
        .unwrap_or_else(|| "resource.pdf".into());
    let file_name = std::path::Path::new(&name)
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("resource.pdf");
        
    let safe: String = file_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || "._-".contains(c) {
                c
            } else {
                '_'
            }
        })
        .collect();
    let final_name = if safe.to_lowercase().ends_with(".pdf") {
        safe
    } else {
        format!("{}.pdf", safe)
    };
    let stored = format!("{}-{}", new_id(), final_name);
    let path = state.resource_uploads_dir.join(&stored);
    if let Err(e) = fs::create_dir_all(&state.resource_uploads_dir).await {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!(
                "Failed to prepare upload directory '{}': {}",
                state.resource_uploads_dir.display(),
                e
            ),
        );
    }
    if let Err(e) = fs::write(&path, body).await {
        return err(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("Failed to write upload '{}': {}", path.display(), e),
        );
    }
    ok(json!({"file_url": format!("/uploads/resources/{}", stored)}))
}

async fn create_resource(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(StatusCode::FORBIDDEN, "Only teachers can upload resources");
    }
    let title = clean_text(
        body.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        140,
    );
    let file_url = body
        .get("file_url")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let rtype = body
        .get("type")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let field = body
        .get("field_of_study")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let semester = body
        .get("semester")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_string();
    let section = body
        .get("section")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim()
        .to_uppercase();
    let deadline = body
        .get("deadline")
        .and_then(|v| v.as_str())
        .map(|v| v.to_string());
    if title.is_empty()
        || file_url.is_empty()
        || rtype.is_empty()
        || field.is_empty()
        || semester.is_empty()
        || section.is_empty()
    {
        return err(StatusCode::BAD_REQUEST, "Missing required resource fields");
    }
    if !["note", "assignment"].contains(&rtype.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid resource type");
    }
    if !valid_branches().contains(field.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid field of study");
    }
    if !valid_semesters().contains(semester.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid semester");
    }
    if !valid_sections().contains(section.as_str()) {
        return err(StatusCode::BAD_REQUEST, "Invalid section");
    }
    let is_uploaded_file = file_url.starts_with("/uploads/resources/");
    let is_data_url = file_url.starts_with("data:application/pdf;base64,");
    if !is_uploaded_file && !is_data_url {
        return err(
            StatusCode::BAD_REQUEST,
            "file_url must be an uploaded resource path or PDF data URL",
        );
    }
    if is_uploaded_file {
        let stored = state
            .uploads_dir
            .join(file_url.trim_start_matches("/uploads/"));
        if !stored.exists() || !stored.starts_with(&state.resource_uploads_dir) {
            return err(StatusCode::BAD_REQUEST, "Uploaded file not found");
        }
    }
    if is_data_url && file_url.len() > MAX_RESOURCE_DATA_URL_LEN {
        return err(
            StatusCode::BAD_REQUEST,
            "PDF data URL is too large (max 16MB encoded)",
        );
    }
    if rtype == "assignment" && !is_iso_date_only(deadline.as_deref().unwrap_or("")) {
        return err(
            StatusCode::BAD_REQUEST,
            "Deadline is required for assignments",
        );
    }
    if is_data_url {
        let Some((_, encoded)) = file_url.split_once(',') else {
            return err(StatusCode::BAD_REQUEST, "Invalid PDF data URL");
        };
        let pdf_bytes = match decode_base64(encoded) {
            Ok(bytes) => bytes,
            Err(_) => return err(StatusCode::BAD_REQUEST, "Invalid base64 PDF content"),
        };
        if pdf_bytes.is_empty() || pdf_bytes.len() > MAX_FILE_DATA_URL_LEN {
            return err(StatusCode::BAD_REQUEST, "PDF file size must be under 12MB");
        }
        if pdf_bytes.len() < 4 || &pdf_bytes[0..4] != b"%PDF" {
            return err(StatusCode::BAD_REQUEST, "Uploaded content is not a valid PDF");
        }
    }

    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    if let Err(e) = conn.execute("INSERT INTO resources (id,title,file_url,type,teacher_id,field_of_study,semester,section,deadline,created_at) VALUES (?,?,?,?,?,?,?,?,?,?)", params![new_id(), title, file_url, rtype, reqp.id, field, semester, section, deadline, now_iso()]) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    ok(json!({"ok": true}))
}

async fn create_submission(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "student" {
        return err(
            StatusCode::FORBIDDEN,
            "Only students can submit assignments",
        );
    }
    let resource_id = body
        .get("resource_id")
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .trim();
    let file_name = clean_text(
        body.get("file_name").and_then(|v| v.as_str()).unwrap_or(""),
        180,
    );
    let file_data_url = body
        .get("file_data_url")
        .and_then(|v| v.as_str())
        .unwrap_or("");
    if resource_id.is_empty() || file_name.is_empty() || file_data_url.is_empty() {
        return err(
            StatusCode::BAD_REQUEST,
            "Missing required submission fields",
        );
    }
    if !file_data_url.starts_with("data:application/pdf;base64,")
        || file_data_url.len() > MAX_FILE_DATA_URL_LEN
    {
        return err(
            StatusCode::BAD_REQUEST,
            "Only PDF uploads are allowed, and file size must be under 12MB",
        );
    }
    let conn = match state.db.get() {
        Ok(c) => c,
        Err(e) => return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e)),
    };
    if let Err(e) = conn.execute(
        "INSERT INTO submissions (id,student_id,resource_id,file_name,file_data_url,created_at) VALUES (?,?,?,?,?,?)",
        params![new_id(), reqp.id, resource_id, file_name, file_data_url, now_iso()],
    ) {
        return err(StatusCode::INTERNAL_SERVER_ERROR, &format!("{}", e));
    }
    ok(json!({"ok": true}))
}

async fn list_assignments(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let user_id = if reqp.role == "teacher" {
        q.get("userId").cloned().unwrap_or(reqp.id)
    } else {
        reqp.id
    };
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = state.db.get().unwrap();
    let mut stmt=conn.prepare("SELECT id,user_id,title,description,due_date,status,created_at,updated_at FROM assignments WHERE user_id=? ORDER BY due_date ASC, created_at DESC LIMIT ? OFFSET ?").unwrap();
    let rows=stmt.query_map(params![user_id, limit, offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"user_id":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"description":r.get::<_,String>(3)?,"due_date":r.get::<_,String>(4)?,"status":r.get::<_,String>(5)?,"created_at":r.get::<_,String>(6)?,"updated_at":r.get::<_,String>(7)?}))).unwrap();
    ok(json!({"data": rows.filter_map(Result::ok).collect::<Vec<_>>()}))
}

async fn create_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(
            StatusCode::FORBIDDEN,
            "Only teachers can create assignments",
        );
    }
    let title = clean_text(
        body.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        120,
    );
    let desc = clean_text(
        body.get("description")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        1200,
    );
    let due = body.get("due_date").and_then(|v| v.as_str()).unwrap_or("");
    if title.is_empty() || !is_iso_date_only(due) {
        return err(
            StatusCode::BAD_REQUEST,
            "Missing required assignment fields",
        );
    }
    state.db.get().unwrap().execute("INSERT INTO assignments (id,user_id,title,description,due_date,status,created_at,updated_at) VALUES (?,?,?,?,?,'pending',?,?)", params![new_id(), reqp.id, title, desc, due, now_iso(), now_iso()]).unwrap();
    ok(json!({"ok": true}))
}

async fn update_assignment(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(
            StatusCode::FORBIDDEN,
            "Only teachers can update assignments",
        );
    }
    let status = body.get("status").and_then(|v| v.as_str()).unwrap_or("");
    if !["pending", "done"].contains(&status) {
        return err(StatusCode::BAD_REQUEST, "Invalid status");
    }
    state
        .db
        .get()
        .unwrap()
        .execute(
            "UPDATE assignments SET status=?, updated_at=? WHERE id=? AND user_id=?",
            params![status, now_iso(), id, reqp.id],
        )
        .unwrap();
    ok(json!({"ok": true}))
}

async fn list_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(q): Query<HashMap<String, String>>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let user_id = if reqp.role == "teacher" {
        q.get("userId").cloned().unwrap_or(reqp.id)
    } else {
        reqp.id
    };
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = state.db.get().unwrap();
    let mut stmt=conn.prepare("SELECT id,user_id,title,day,slot,location,created_at FROM schedules WHERE user_id=? ORDER BY day ASC, slot ASC LIMIT ? OFFSET ?").unwrap();
    let rows=stmt.query_map(params![user_id, limit, offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"user_id":r.get::<_,String>(1)?,"title":r.get::<_,String>(2)?,"day":r.get::<_,String>(3)?,"slot":r.get::<_,String>(4)?,"location":r.get::<_,String>(5)?,"created_at":r.get::<_,String>(6)?}))).unwrap();
    ok(json!({"data": rows.filter_map(Result::ok).collect::<Vec<_>>()}))
}

async fn create_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(
            StatusCode::FORBIDDEN,
            "Only teachers can create schedule entries",
        );
    }
    let title = clean_text(
        body.get("title").and_then(|v| v.as_str()).unwrap_or(""),
        120,
    );
    let day = clean_text(body.get("day").and_then(|v| v.as_str()).unwrap_or(""), 32);
    let slot = clean_text(body.get("slot").and_then(|v| v.as_str()).unwrap_or(""), 32);
    let location = clean_text(
        body.get("location").and_then(|v| v.as_str()).unwrap_or(""),
        90,
    );
    if title.is_empty() || day.is_empty() || slot.is_empty() || location.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Missing required schedule fields");
    }
    state.db.get().unwrap().execute("INSERT INTO schedules (id,user_id,title,day,slot,location,created_at) VALUES (?,?,?,?,?,?,?)", params![new_id(), reqp.id, title, day, slot, location, now_iso()]).unwrap();
    ok(json!({"ok": true}))
}

async fn delete_schedule(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    if reqp.role != "teacher" {
        return err(
            StatusCode::FORBIDDEN,
            "Only teachers can delete schedule entries",
        );
    }
    state
        .db
        .get()
        .unwrap()
        .execute(
            "DELETE FROM schedules WHERE id=? AND user_id=?",
            params![id, reqp.id],
        )
        .unwrap();
    ok(json!({"ok": true}))
}

async fn list_channels(State(state): State<AppState>, headers: HeaderMap, Query(q): Query<HashMap<String, String>>) -> impl IntoResponse {
    if session_user(&state, &headers).is_none() {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    }
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = state.db.get().unwrap();
    let mut stmt = conn
        .prepare("SELECT id,name FROM channels ORDER BY name ASC LIMIT ? OFFSET ?")
        .unwrap();
    let rows = stmt
        .query_map(params![limit, offset], |r| {
            Ok(json!({"id":r.get::<_,String>(0)?,"name":r.get::<_,String>(1)?}))
        })
        .unwrap();
    ok(json!({"data": rows.filter_map(Result::ok).collect::<Vec<_>>()}))
}

async fn list_messages(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Query(q): Query<HashMap<String, String>>
) -> impl IntoResponse {
    if session_user(&state, &headers).is_none() {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    }
    let limit = q.get("limit").and_then(|v| v.parse::<i64>().ok()).unwrap_or(100);
    let offset = q.get("offset").and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let conn = state.db.get().unwrap();
    let mut stmt=conn.prepare("SELECT id,channel_id,sender_id,sender_email,body,created_at FROM channel_messages WHERE channel_id=? ORDER BY created_at ASC LIMIT ? OFFSET ?").unwrap();
    let rows=stmt.query_map(params![id, limit, offset], |r| Ok(json!({"id":r.get::<_,String>(0)?,"channel_id":r.get::<_,String>(1)?,"sender_id":r.get::<_,String>(2)?,"sender_email":r.get::<_,String>(3)?,"body":r.get::<_,String>(4)?,"created_at":r.get::<_,String>(5)?}))).unwrap();
    ok(json!({"data": rows.filter_map(Result::ok).collect::<Vec<_>>()}))
}

async fn post_message(
    State(state): State<AppState>,
    headers: HeaderMap,
    Path(id): Path<String>,
    Json(body): Json<Value>,
) -> impl IntoResponse {
    let Some(u) = session_user(&state, &headers) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let Some(reqp) = get_profile(&state, &u.id) else {
        return err(StatusCode::UNAUTHORIZED, "Unauthorized");
    };
    let content = clean_text(
        body.get("body").and_then(|v| v.as_str()).unwrap_or(""),
        1000,
    );
    if content.is_empty() {
        return err(StatusCode::BAD_REQUEST, "Message body is required");
    }
    state.db.get().unwrap().execute("INSERT INTO channel_messages (id,channel_id,sender_id,sender_email,body,created_at) VALUES (?,?,?,?,?,?)", params![new_id(), id, reqp.id, reqp.email, content, now_iso()]).unwrap();
    ok(json!({"ok": true}))
}
