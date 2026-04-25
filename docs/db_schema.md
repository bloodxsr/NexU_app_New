# Database Schema (Current)

NexU uses a dual-database strategy:
- **PostgreSQL** for relational entities and dashboard cache tables.
- **ScyllaDB** for high-volume operational/event data.

## PostgreSQL

### Core tables

#### `users`
- `id` (PK)
- `email` (unique)
- `username` (unique)
- `password`
- `created_at`

#### `profiles`
- `id` (PK, FK -> users)
- `email`, `username`, `role`
- `field_of_study`, `semester`, `section`
- `rfid_uid` (unique)
- `about_me`, `degrees`, `resume_url`, `payout_details`
- `created_at`, `updated_at`

### Aggregation cache table

#### `profile_attendance_summary`
- `profile_id` (PK, FK -> profiles)
- `role`
- `present_count`
- `total_count`
- `attendance_percentage`
- `updated_at`

Used by admin dashboard list to avoid recomputing attendance percentages on every request.

### Indexes (dashboard/read optimizations)

- `idx_profiles_role`
- `idx_profiles_field_sem_section`
- `idx_profiles_email`
- `idx_profiles_updated_at`
- `idx_profile_attendance_summary_role`
- `idx_profile_attendance_summary_updated_at`

## ScyllaDB

### Auth/session + user denormalization
- `users`
- `users_by_email`
- `users_by_username`
- `sessions`
- `sessions_by_user`
- `profiles`
- `profiles_by_role`
- `profiles_by_rfid`

### Attendance / academic flow
- `attendance`
- `teacher_attendance`
- `teacher_subject_access`
- `class_home_teacher`
- `home_classes_by_teacher`

### Content + communication
- `resources`
- `submissions`
- `assignments`
- `schedules`
- `notifications`
- `channels`
- `channel_messages`

### Whitelist/authorization support
- `authorized_students`
- `authorized_teachers`

## Object Storage

S3-compatible bucket is used for binary content (resource files, resumes, etc.).

