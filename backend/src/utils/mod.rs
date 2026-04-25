use axum::http::HeaderMap;
use chrono::Utc;
use regex::Regex;
use sha2::{Digest, Sha256};
use std::collections::HashSet;
use std::sync::OnceLock;
use subtle::ConstantTimeEq;
use uuid::Uuid;

pub fn now_iso() -> String {
    Utc::now().to_rfc3339()
}

pub fn new_id() -> String {
    Uuid::new_v4().to_string()
}

pub fn is_iso_date_only(v: &str) -> bool {
    static RE: OnceLock<Regex> = OnceLock::new();
    RE.get_or_init(|| Regex::new(r"^\d{4}-\d{2}-\d{2}$").unwrap())
        .is_match(v)
}

pub fn token_hash(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    hex::encode(hasher.finalize())
}

pub fn hash_password(password: &str) -> String {
    use rand::RngCore;
    let mut salt = [0u8; 16];
    rand::thread_rng().fill_bytes(&mut salt);
    let mut hasher = Sha256::new();
    hasher.update(salt);
    hasher.update(password.as_bytes());
    format!("{}${}", hex::encode(salt), hex::encode(hasher.finalize()))
}

pub fn verify_password(password: &str, stored: &str) -> bool {
    if let Some((salt, hash)) = stored.split_once('$') {
        if let Ok(salt_bytes) = hex::decode(salt) {
            let mut hasher = Sha256::new();
            hasher.update(salt_bytes);
            hasher.update(password.as_bytes());
            let computed = hex::encode(hasher.finalize());
            return computed.as_bytes().ct_eq(hash.as_bytes()).into();
        }
    }
    password.as_bytes().ct_eq(stored.as_bytes()).into()
}

pub fn get_token(headers: &HeaderMap) -> String {
    headers
        .get("x-session-token")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .trim()
        .to_string()
}

pub fn valid_branches() -> HashSet<&'static str> {
    HashSet::from(["AIML", "IIOT", "CSE", "CYBER", "AIDS", "CSAM"])
}
pub fn valid_semesters() -> HashSet<&'static str> {
    HashSet::from(["1", "2", "3", "4", "5", "6", "7", "8"])
}
pub fn valid_sections() -> HashSet<&'static str> {
    HashSet::from(["A", "B", "C"])
}
pub fn valid_subjects() -> HashSet<&'static str> {
    HashSet::from([
        "Electrical Science",
        "Applied Mathematics I",
        "Engineering Graphics",
        "Manufacturing Processes",
        "Communication Skills",
        "Applied Physics I",
        "Indian Constitution",
        "Engineering Mechanics",
        "Programming in C",
        "Workshop Practice",
        "Environmental Science",
        "Applied Chemistry",
        "Human Values and Professional Ethics",
        "Applied Physics II",
        "Applied Mathematics II",
        "Probability, Statistics and Linear Algebra",
        "Data Structures",
        "Critical Reasoning and System Thinking",
        "Digital Logic Design",
        "Universal Human Values",
        "Principles of Artificial Intelligence",
    ])
}

pub fn normalize_branch(value: &str) -> String {
    let v = value.trim().to_uppercase();
    if v == "CYBERSECURITY" || v == "CYBER SECURITY" {
        return "CYBER".to_string();
    }
    if v == "CS-AM" || v == "CS AM" {
        return "CSAM".to_string();
    }
    if v == "AI & DS" || v == "AI AND DS" {
        return "AIDS".to_string();
    }
    v
}

pub fn normalize_semester(value: &str) -> String {
    value.trim().to_string()
}

pub fn normalize_section(value: &str) -> String {
    value.trim().to_uppercase()
}

pub fn canonical_subject(value: &str) -> Option<String> {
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
        "human values and professional ethics" => {
            Some("Human Values and Professional Ethics".to_string())
        }
        "applied physics ii" => Some("Applied Physics II".to_string()),
        "applied mathematics ii" => Some("Applied Mathematics II".to_string()),
        "probability, statistics and linear algebra" => {
            Some("Probability, Statistics and Linear Algebra".to_string())
        }
        "data structures" => Some("Data Structures".to_string()),
        "critical reasoning and system thinking" => {
            Some("Critical Reasoning and System Thinking".to_string())
        }
        "digital logic design" => Some("Digital Logic Design".to_string()),
        "universal human values" => Some("Universal Human Values".to_string()),
        "principles of artificial intelligence" => {
            Some("Principles of Artificial Intelligence".to_string())
        }
        _ => {
            for s in valid_subjects() {
                if s.to_lowercase() == v {
                    return Some(s.to_string());
                }
            }
            None
        }
    }
}

pub fn normalize_class_triplet(
    field: &str,
    semester: &str,
    section: &str,
) -> Option<(String, String, String)> {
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

pub fn class_key(field_of_study: &str, semester: &str, section: &str) -> String {
    format!(
        "{}|{}|{}",
        normalize_branch(field_of_study),
        normalize_semester(semester),
        normalize_section(section)
    )
}

pub fn class_subject_key(
    field_of_study: &str,
    semester: &str,
    section: &str,
    subject: &str,
) -> String {
    format!(
        "{}|{}|{}|{}",
        normalize_branch(field_of_study),
        normalize_semester(semester),
        normalize_section(section),
        subject.trim()
    )
}
