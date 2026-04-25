use axum::{extract::Path, http::StatusCode, response::IntoResponse};

use crate::core::err;

fn not_implemented(endpoint: &str) -> impl IntoResponse {
    err(
        StatusCode::NOT_IMPLEMENTED,
        &format!(
            "Endpoint '{endpoint}' is declared by frontend but not implemented on backend yet"
        ),
    )
}

pub async fn profiles_students_list() -> impl IntoResponse {
    not_implemented("/api/profiles/students")
}

pub async fn profiles_teacher_access() -> impl IntoResponse {
    not_implemented("/api/profiles/teacher/access")
}

pub async fn admin_teacher_access_get(Path(_teacher_id): Path<String>) -> impl IntoResponse {
    not_implemented("/api/admin/teacher-access/:teacher_id")
}

pub async fn admin_teacher_access_subject_add(
    Path(_teacher_id): Path<String>,
) -> impl IntoResponse {
    not_implemented("/api/admin/teacher-access/:teacher_id/subject")
}

pub async fn admin_teacher_access_subject_remove(
    Path(_teacher_id): Path<String>,
) -> impl IntoResponse {
    not_implemented("/api/admin/teacher-access/:teacher_id/subject/remove")
}

pub async fn admin_teacher_access_home_add(Path(_teacher_id): Path<String>) -> impl IntoResponse {
    not_implemented("/api/admin/teacher-access/:teacher_id/home")
}

pub async fn admin_teacher_access_home_remove(
    Path(_teacher_id): Path<String>,
) -> impl IntoResponse {
    not_implemented("/api/admin/teacher-access/:teacher_id/home/remove")
}

pub async fn admin_whitelist_students_upload() -> impl IntoResponse {
    not_implemented("/api/admin/whitelist/students")
}

pub async fn admin_whitelist_teachers_upload() -> impl IntoResponse {
    not_implemented("/api/admin/whitelist/teachers")
}

pub async fn attendance_student_list(Path(_student_id): Path<String>) -> impl IntoResponse {
    not_implemented("/api/attendance/student/:student_id")
}

pub async fn attendance_upsert() -> impl IntoResponse {
    not_implemented("/api/attendance/upsert")
}

pub async fn submissions_create() -> impl IntoResponse {
    not_implemented("/api/submissions")
}

pub async fn assignments_list() -> impl IntoResponse {
    not_implemented("/api/assignments")
}

pub async fn assignments_create() -> impl IntoResponse {
    not_implemented("/api/assignments")
}

pub async fn assignments_update(Path(_id): Path<String>) -> impl IntoResponse {
    not_implemented("/api/assignments/:id")
}

pub async fn schedule_list() -> impl IntoResponse {
    not_implemented("/api/schedule")
}

pub async fn schedule_create() -> impl IntoResponse {
    not_implemented("/api/schedule")
}

pub async fn schedule_delete(Path(_id): Path<String>) -> impl IntoResponse {
    not_implemented("/api/schedule/:id")
}
