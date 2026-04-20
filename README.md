# NEXU ERP (ScyllaDB Edition)

<p align="center">
  <img src="./NEXU.png" alt="NEXU Logo" width="200" />
</p>

NEXU is a role-based college ERP web app built with React + Rust (Axum), now running on ScyllaDB (CQL).


## Highlights

- **Unified PDF Viewer:** Inline PDF viewing for resources and assignments, with seamless overlay experience.
- **Subject-Based Organization:** Notes and assignments are grouped and filtered by subject (Physics, Chemistry, Maths, etc.) for clarity.
- **Teacher Upload Constraints:** Teachers can only upload resources/assignments for subjects they are authorized for, enforced by backend and UI.
- **ScyllaDB-backed backend** with automatic keyspace/table bootstrap.
- **Role-aware app flows** for student, teacher, and admin views.
- **Teacher attendance marking** and student attendance retrieval.
- **Teacher RFID attendance module.**
- **Attendance export** to Excel and PDF with branch/semester/section and date-range filters.
- **Binary file upload** flow for resources and notification attachments.
- **Matrix protocol integration** for secure, decentralized communication.


## Tech Stack

- **Frontend:** React 19, Vite, React Router, TanStack Query, GSAP, modern CSS modules.
- **Backend:** Rust, Axum, Tokio async runtime.
- **Database:** ScyllaDB (CQL, distributed, high-performance), with legacy SQLite for local dev.
- **Realtime Messaging:** Matrix protocol (decentralized, E2E encrypted, official channels).
- **PDF & Document Handling:** jsPDF, jspdf-autotable, native browser PDF rendering.
- **Other:** Docker Compose (multi-node dev), Android Studio (planned mobile expansion).


## Core Features

- **Authentication:** Signup, signin, session, signout, role-based access.
- **Profiles:** Student/teacher/admin profiles, RFID linking, metadata update.
- **Attendance:** Student attendance upsert/fetch, teacher RFID/manual marking, PDF/Excel export.
- **Assignments:** Upload, deadline calendar, subject grouping, teacher upload constraints, PDF viewing.
- **Notes/Resources:** Upload, subject grouping, inline PDF viewer, teacher upload constraints.
- **Notifications:** List/create with optional file attachment.
- **Matrix Messaging:** Secure, decentralized, E2E encrypted communication for official channels.
- **Admin Portal:** Manage teacher access, assign home classes, subject permissions.
- **Mobile Ready:** Responsive UI, Android Studio support for future native app.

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

- `src/`: Frontend React app
- `backend/src/main.rs`: Rust backend (Axum), routes, session logic, Scylla migration/bootstrap
- `docker-compose.yml`: Scylla 3-node setup + app service
- `start.bat`: One-click local startup workflow

## Troubleshooting

- Backend starts but cannot connect to DB:
  verify Scylla containers are healthy and SCYLLA_URI is correct.
- File upload rejected:
  ensure session is valid and file size is under limit.
- Frontend API calls failing:
  confirm backend is running on expected port and frontend dev server is active.
- After large UI/runtime changes:
  rebuild frontend and hard refresh the browser.
