@echo off
echo =========================================
echo       Starting NexU Fullstack App
echo       Scylla + MinIO + Meili + PG
echo =========================================

echo.
echo Checking status of database and service containers...
call check_db_status.bat
echo.
echo Proceeding to start services...

echo.
echo [0/4] Pulling Docker images...
docker pull scylladb/scylla:latest
docker pull minio/minio:latest
docker pull getmeili/meilisearch:v1.13
docker pull postgres:16

echo.
echo [1/4] Starting infra containers...
docker compose up -d scylla-node1

echo.
echo [2/4] Waiting for Scylla Node 1 to be healthy...
:wait_loop
timeout /t 5 /nobreak >nul
docker exec nexu-scylla-node1 cqlsh -e "SELECT now() FROM system.local" >nul 2>&1
if %errorlevel% neq 0 (
    echo     Still waiting for Node 1...
    goto wait_loop
)
echo     Node 1 is ready!

docker compose up -d scylla-node2 scylla-node3 minio meilisearch postgres

echo.
echo [3/4] Starting Rust Backend (opens in new window)...
start "NexU Backend" cmd /k "title NexU Backend && set SCYLLA_RF=3 && set SCYLLA_URI=127.0.0.1:9042,127.0.0.1:9043,127.0.0.1:9044 && set MINIO_ENDPOINT=http://127.0.0.1:9000 && set MINIO_ACCESS_KEY=nexu_admin && set MINIO_SECRET_KEY=nexu_secret_123 && set MINIO_BUCKET=nexu-resources && set MEILI_URL=http://127.0.0.1:7700 && set MEILI_MASTER_KEY=nexu_meili_master && set MEILI_INDEX_RESOURCES=resources && set MEILI_INDEX_STUDENTS=students && set DATABASE_URL=postgres://nexu_admin:nexu_secret_123@127.0.0.1:5432/nexu && cargo run --manifest-path backend/Cargo.toml"

echo.
echo [4/4] Starting Vite Frontend (opens in new window)...
start "NexU Frontend" cmd /k "title NexU Frontend && cd frontend && npm install"
cmd /k "npm run dev"

echo.
echo All services started successfully!
echo You can close this window.
pause
