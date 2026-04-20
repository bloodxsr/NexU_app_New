# NEXU ERP (ScyllaDB Edition)

<p align="center">
  <img src="./NEXU.png" alt="NEXU Logo" width="200" />
</p>

NEXU is a role-based college ERP web app built with React + Rust (Axum), now running on ScyllaDB (CQL).

## Highlights

- ScyllaDB-backed backend with automatic keyspace/table bootstrap.
- Role-aware app flows for student, teacher, and admin views.
- Teacher attendance marking and student attendance retrieval.
- Teacher RFID attendance module.
- Attendance export to Excel and PDF with branch/semester/section and date-range filters.
- Binary file upload flow for resources and notification attachments.
- Matrix registration proxy endpoint for controlled account provisioning.

## Tech Stack

- Frontend: React 19, Vite, React Router, TanStack Query.
- Backend: Rust, Axum, Tokio.
- Database: ScyllaDB using CQL via the scylla Rust driver.
- Documents/Exports: xlsx, jspdf, jspdf-autotable.

## Current Feature Coverage

Fully wired in the current backend:

- Auth: signup, signin, session, signout.
- Profiles: list students, list all profiles (admin), profile fetch, RFID link, metadata update.
- Attendance: student attendance upsert + fetch.
- Teacher attendance: RFID log + manual update + list.
- Resources: list, create, and file upload endpoint.
- Notifications: list/create with optional uploaded attachment URL.
- Matrix registration proxy endpoint.

Currently placeholder/stub handlers in this backend snapshot:

- Submissions.
- Assignments.
- Schedule.
- Channels/messages.

## Quick Start (Windows)

Use the launcher script:

```bat
start.bat
```

This script:

1. Starts a 3-node ScyllaDB cluster through Docker Compose.
2. Waits for node health.
3. Starts the Rust backend with SCYLLA_URI + SCYLLA_RF.
4. Starts the Vite frontend.

## Manual Local Setup

Prerequisites:

- Node.js 20+
- Rust stable
- Docker Desktop

Install frontend dependencies:

```bash
npm install
```

Start Scylla nodes:

```bash
docker compose up -d scylla-node1 scylla-node2 scylla-node3
```

Run backend (PowerShell example):

```powershell
$env:SCYLLA_RF="3"
$env:SCYLLA_URI="127.0.0.1:9042,127.0.0.1:9043,127.0.0.1:9044"
cargo run --manifest-path backend/Cargo.toml
```

Run frontend:

```bash
npm run dev
```

Build frontend:

```bash
npm run build
```

Backend compile check:

```bash
cd backend
cargo check
```

## Environment Variables

- PORT: backend bind port (default 3001).
- SCYLLA_URI: comma-separated Scylla nodes (default 127.0.0.1:9042).
- SCYLLA_RF: replication factor used in keyspace setup (default 3).
- MATRIX_ADMIN_TOKEN: optional token used by matrix register proxy.

## API Groups

- /api/auth/*
- /api/profiles/*
- /api/attendance/*
- /api/teacher_attendance/*
- /api/resources
- /api/uploads/resources
- /api/notifications
- /api/matrix/register

## Upload and Storage Behavior

- New resource/attachment uploads are stored as files under data/uploads/resources.
- Stored file_url values are served paths like /uploads/resources/<generated-name>.
- New uploads are no longer persisted as inline base64 data URLs.

## Why Data Folder Still Exists

The data folder is still used for local file storage and static serving:

- data/uploads/resources for uploaded documents.

You may still see legacy SQLite files such as data/nexu.db or backend/data/nexu.db from older project versions. They are not used by the current Scylla runtime path.

## Project Layout

- src: frontend app
- backend/src/main.rs: routes, auth/session logic, Scylla migration/bootstrap
- docker-compose.yml: Scylla 3-node setup + app service
- start.bat: one-click local startup workflow

## Troubleshooting

- Backend starts but cannot connect to DB:
  verify Scylla containers are healthy and SCYLLA_URI is correct.
- File upload rejected:
  ensure session is valid and file size is under limit.
- Frontend API calls failing:
  confirm backend is running on expected port and frontend dev server is active.
- After large UI/runtime changes:
  rebuild frontend and hard refresh the browser.
