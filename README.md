# NexU Campus OS

<p align="center">
  <img src="NEXU.png" alt="NexU" width="180">
</p>

NexU is a full-stack campus platform with a Rust (Axum) backend and React (Vite) frontend.
It includes authentication, role-based dashboard flows, attendance, resource uploads, notifications, matrix chat integration, and admin operations.

---

## 1) Monorepo Layout

- `backend/` — Rust API service (Axum + Scylla + PostgreSQL + S3-compatible storage).
- `frontend/` — React SPA (Vite, TanStack Query, route-based lazy loading).
- `docs/` — Architecture, schema, UI, and release notes.
- `render.yaml` — Render deployment config.
- `Dockerfile` / `docker-compose.yml` — containerized dev/deploy support.

---

## 2) Current Capability Matrix

### Implemented backend routes
- Health: `GET /healthz`, `GET /api/healthz`
- Auth: signup/signin/session/signout
- Profiles: get by id, update metadata, link RFID, admin list
- Teacher attendance: RFID log, manual update, list for teacher
- Resources: list, create, upload
- Notifications: list/create
- Channels/messages and Matrix register proxy

### Contract-stubbed (501 Not Implemented) routes
Frontend-declared but currently stubbed in backend return structured `501` responses:
- profile student listing and teacher-access APIs
- admin teacher access + whitelist upload APIs
- student attendance list/upsert
- submissions/assignments/schedule APIs

> This keeps frontend/backend contract explicit while implementation is in progress.

---

## 3) Security + Stability Highlights

- Configurable CORS via `CORS_ALLOWED_ORIGINS` with localhost-safe defaults.
- Request body cap via `MAX_API_BODY_BYTES`.
- Security headers: `X-Content-Type-Options: nosniff`, `X-Frame-Options: DENY`.
- Session TTL enforcement and expired-session cleanup.
- Signup role sanitization (prevents privilege escalation through crafted role values).
- Constant-time password hash verification comparison.
- Rate limiting + audit logs for:
  - login attempts (IP + identifier)
  - heavy admin profile listing endpoint

---

## 4) Performance Notes

- Added Postgres table `profile_attendance_summary` to cache attendance aggregates used by admin dashboards.
- Added profile and summary indexes for high-frequency dashboard reads.
- Dashboard profile list reads cached summary when available and backfills missing rows.
- Frontend now lazy-loads Matrix route/provider and uses chunk splitting for heavy libraries (`matrix-js-sdk`, export tooling).

---

## 5) Local Setup

## Prerequisites
- Rust (stable) + Cargo
- Node.js 18+
- PostgreSQL, Scylla/Cassandra-compatible node, S3-compatible storage (or local docker-compose)

## Environment
1. Copy root env:
```bash
cp .env.example .env
```
2. Copy frontend env:
```bash
cp frontend/.env.example frontend/.env
```

Set critical variables before running:
- `DATABASE_URL`
- `SCYLLA_URI`
- `CORS_ALLOWED_ORIGINS`
- `PUBLIC_BASE_URL`
- storage (`MINIO_*` / `S3_*` depending on infra)
- frontend `VITE_API_BASE_URL` for split deploys

## Run backend
```bash
cd backend
cargo run
```

## Run frontend
```bash
cd frontend
npm install
npm run dev
```

---

## 6) Build + Validation Commands

### Backend
```bash
cd backend
cargo check
cargo test --all-targets
```

### Frontend
```bash
cd frontend
npm run lint
npm run build
```

---

## 7) Deployment (Vercel + Render split)

### Backend (Render)
- Deploy from repo root (`Dockerfile` / `render.yaml`).
- Health check path: `/healthz`.
- Set backend envs (`DATABASE_URL`, `SCYLLA_URI`, storage creds, `CORS_ALLOWED_ORIGINS`, `PUBLIC_BASE_URL`).

### Frontend (Vercel)
- Deploy `frontend/`.
- Set `VITE_API_BASE_URL=https://<backend-domain>`.
- Ensure backend CORS list includes Vercel origin.

---

## 8) Documentation

- [Architecture](docs/architecture.md)
- [Database Schema](docs/db_schema.md)
- [UI System](docs/ui_system.md)
- [Release Notes](docs/release_notes.md)

---

## License

Proprietary. Private use only.
