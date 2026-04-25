# Release Notes — April 2026 (Current Branch State)

## Backend Security

- Added session-expiry enforcement during auth lookups with expired-session cleanup.
- Added signup role sanitization for public registration safety.
- Added constant-time password hash comparison.
- Added login rate-limiting keyed by client IP + identifier.
- Added structured security audit events for suspicious auth patterns.

## Backend Performance + Data

- Added `profile_attendance_summary` cache table in Postgres.
- Added profile/summary indexes for dashboard-heavy queries.
- Updated admin profile listing to reuse cached attendance percentages and backfill missing summaries.
- Added protective rate-limiting for the high-cost dashboard list endpoint.

## HTTP Surface Hardening

- Added configurable CORS behavior.
- Added request body size limits.
- Added response security headers (`nosniff`, `X-Frame-Options`).
- Added stable health endpoint wiring (`/healthz`).

## Frontend

- Added lazy Matrix route wrapper (`MatrixRoute`) to isolate Matrix SDK load.
- Updated Vite chunk strategy for heavy libraries.
- Prior lint/runtime correctness fixes remain in place for admin/attendance/teacher pages.

## Compatibility State

- Backend includes both implemented and explicit `501` contract-stub endpoints for frontend-declared routes still pending full business logic.

