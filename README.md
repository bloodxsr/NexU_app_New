# NEXU ERP (Local SQLite Edition)

<p align="center">
  <img src="./NEXU.png" alt="NEXU Logo" width="200" />
</p>

NEXU is a role-based college ERP web app for students and teachers, running fully on a local Rust + SQLite backend.

## Features

- Auth with username + email + password
- Role-based app flows
  - Student: attendance, resources, assignments, channels
  - Teacher: attendance marking, resource publish, schedule/assignment management
- Academic targeting
  - Branch/field: `AIML`, `IIOT`, `CSE`
  - Semester: `1-8`
  - Section: `A`, `B`, `C`
- Attendance tracking by subject (`Physics`, `Chemistry`, `Maths`)
- Resources split by type (`note`, `assignment`) with deadline support
- Matrix-like channels (Announcements, Faculty Desk, Project Groups)
- Local session handling with token hashing in DB

## Tech Stack

- Frontend: React 19 + Vite + React Router
- State/data: TanStack Query
- Backend: Rust + Axum + Tokio
- Database: SQLite (`rusqlite` + `r2d2`)

## Matrix Integration

NEXU includes a fully integrated Matrix chat interface (inspired by Cinny) to connect students and faculty via customized Matrix homeservers (such as Synapse or Dendrite).

### Automated Account Registration (Admin Proxy)

By default, Matrix homeservers strictly disable open, unauthenticated account registration to prevent spam. This ordinarily causes a `403 Forbidden` error when users attempt to register directly from a web client. 

To solve this efficiently for the college network, NEXU's Rust backend contains a **Matrix Application Service Proxy**. It securely bypasses this restriction by using an administrative token to provision accounts on behalf of verified users.

#### 1. Configure the Matrix Homeserver (Synapse Example)
To allow the Rust backend to register users, you must configure your Matrix homeserver to accept Application Service registrations.

Generate an admin registration token (a secure, random string):
```bash
openssl rand -hex 32
```

In your `homeserver.yaml` (for Synapse), ensure the token is configured:
```yaml
# Enable registration
enable_registration: true

# But restrict it to requests holding this specific token
registration_shared_secret: "YOUR_GENERATED_TOKEN_HERE"
```
*Note: Depending on your Matrix distribution, you may instead need to register NEXU as an official AppService via an `appservice.yaml` file.*

#### 2. Run the NEXU Backend with the Token
When deploying the `nexu-backend`, pass the token to the server environment using the `MATRIX_ADMIN_TOKEN` variable:

```bash
export MATRIX_ADMIN_TOKEN="YOUR_GENERATED_TOKEN_HERE"
cargo run --manifest-path backend/Cargo.toml
```

#### 3. How the Registration Flow Works
1. A student goes to the NEXU Matrix login page and clicks **Register**.
2. The React frontend (`matrix-js-sdk`) sends their desired username and password to the Rust backend at `POST /api/matrix/register`.
3. **Security Check:** The Rust backend intercepts the request and cryptographically verifies the user holds a valid `x-session-token` (they must be currently logged into the NEXU ERP).
4. If authorized, the Rust backend attaches the `MATRIX_ADMIN_TOKEN` and forwards a privileged `POST /_matrix/client/v3/register` request directly to your Matrix node.
5. The Matrix node successfully provisions the user and returns their `access_token` and `device_id`.
6. Our backend proxies those credentials back to the frontend, instantly logging the student into the Matrix chat without them realizing the proxy occurred.


## Project Structure

- `src/`: frontend app
- `backend/src/main.rs`: API routes, schema migration, auth/session logic
- `data/nexu.db`: SQLite DB (auto-created)
- `data/uploads/`: static upload path served at `/uploads` (legacy/optional)

## API Groups

- `/api/auth/*`: signup, signin, session, signout
- `/api/profiles/*`: student listing and profile lookup
- `/api/attendance/*`: attendance fetch/upsert
- `/api/resources`: list/create resources
- `/api/submissions`: student assignment submissions
- `/api/assignments*`: teacher assignment CRUD-lite
- `/api/schedule*`: teacher schedule CRUD-lite
- `/api/channels*`: channel list + messages

## Commands

Install dependencies:

```bash
npm install
```

Run backend (Axum on `3001`):

```bash
npm start
```

Run backend directly with Cargo:

```bash
cargo run --manifest-path backend/Cargo.toml
```

Run frontend dev server (Vite on `5173`):

```bash
npm run dev
```

Build frontend:

```bash
npm run build
```

Lint frontend:

```bash
npm run lint
```

Preview production frontend bundle:

```bash
npm run preview
```

Backend compile check:

```bash
cargo check --manifest-path backend/Cargo.toml --locked
```

## Local Development Flow

Use two terminals:

1. `npm start`
2. `npm run dev`

Vite proxies `/api` to `http://localhost:3001`.

## Database Notes

On backend startup, schema migrations run automatically and default channels are inserted if missing.

Clear all table data (keep schema):

```bash
python3 - <<'PY'
import sqlite3
conn = sqlite3.connect('data/nexu.db')
cur = conn.cursor()
cur.execute("PRAGMA foreign_keys=OFF")
cur.execute("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
for (t,) in cur.fetchall():
    cur.execute(f'DELETE FROM "{t}"')
conn.commit()
conn.close()
print("Database cleared.")
PY
```

## Upload Behavior (Current)

- Teacher resource uploads are currently persisted inline as PDF data URLs in SQLite via `/api/resources`.
- Student submissions are also stored as PDF data URLs in SQLite.
- `/api/uploads/resources` still exists as a file-upload endpoint, but the current UI flow uses `/api/resources` data URLs.

## Troubleshooting

- `manifest path backend/Cargo.toml does not exist`:
  run commands from the project root:
  `/media/asper/KALI LINUX/NexU_app-Backend-in-rust`
- `socket hang up` or `EPIPE` from Vite proxy:
  ensure backend (`npm start`) is running before frontend dev server.
- Stale UI chunks after major UI changes:
  hard refresh with `Ctrl+Shift+R`.
