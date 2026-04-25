# NexU Architecture (Current)

This document reflects the **current** repo implementation.

## 1. System Topology

- **Frontend**: React SPA (Vite) served separately (Vercel-style split is supported).
- **Backend API**: Rust Axum service exposing `/api/*` and `/healthz`.
- **PostgreSQL**: relational source for users/profiles and optimized dashboard summary cache.
- **ScyllaDB**: high-throughput event/operational tables (attendance, sessions, resources, messaging).
- **Object Storage (S3/MinIO)**: binary uploads and file hosting.

## 2. Backend Request Flow

1. Client calls backend route (`/api/...`).
2. API parses session token from `x-session-token`.
3. Session lookup verifies expiry; expired sessions are removed and rejected.
4. Route-level authorization validates role/access.
5. Data fetched from Postgres/Scylla depending on operation.

## 3. Auth + Session Model

- Signup writes user/profile rows (role sanitized to public-safe values).
- Signin validates credentials and creates hashed session token record.
- Session TTL is enforced during auth checks.
- Login endpoint uses in-memory rate-limiting by `(client_ip, identifier)` and emits audit logs.

## 4. Dashboard Performance Path

`profiles.list_all` is high-cost and now optimized as follows:

- Read `profiles` + cached `profile_attendance_summary` from Postgres.
- For missing summary rows, compute attendance aggregates from Scylla.
- Backfill/UPSERT summary cache for subsequent requests.
- Endpoint has protective rate limiting + audit logging.

## 5. Security Surface

- Configurable CORS allowlist.
- Body-size limit (`MAX_API_BODY_BYTES`).
- Response hardening headers (`nosniff`, `X-Frame-Options`).
- Constant-time hash comparison in password verification.
- Structured security audit events (stderr JSON).

## 6. Frontend Loading Strategy

- Route-level lazy loading for pages.
- Matrix integration isolated in lazy `MatrixRoute` to avoid pulling Matrix SDK into base route payload.
- Manual chunk strategy in Vite separates common vendor and heavy libs.

## 7. Deployment Pattern

Recommended split:
- Frontend on Vercel
- Backend on Render/Railway
- Managed DB/storage/search

Health endpoint for platform checks:
- `GET /healthz`

