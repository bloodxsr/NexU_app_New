why @echo off
echo =========================================
echo       Starting NexU Fullstack App
echo       3-Node ScyllaDB Cluster
echo =========================================

echo.
echo [0/4] Pulling Docker images...
docker pull scylladb/scylla:latest

echo.
echo [1/4] Starting ScyllaDB 3-Node Cluster...
docker compose up -d scylla-node1

echo.
echo [2/4] Waiting for Node 1 to be healthy...
:wait_loop
timeout /t 5 /nobreak >nul
docker exec nexu-scylla-node1 cqlsh -e "SELECT now() FROM system.local" >nul 2>&1
if %errorlevel% neq 0 (
    echo     Still waiting for Node 1...
    goto wait_loop
)
echo     Node 1 is ready!

echo.
echo [2/4] Starting Nodes 2 and 3...
docker compose up -d scylla-node2 scylla-node3

echo.
echo [3/4] Starting Rust Backend (opens in new window)...
start "NexU Backend" cmd /k "title NexU Backend && set SCYLLA_RF=3 && set SCYLLA_URI=127.0.0.1:9042,127.0.0.1:9043,127.0.0.1:9044 && cargo run --manifest-path backend/Cargo.toml"

echo.
echo [4/4] Starting Vite Frontend (opens in new window)...
start "NexU Frontend" cmd /k "title NexU Frontend && cd frontend && npm run dev"

echo.
echo All services started successfully!
echo ScyllaDB: 3 nodes with replication_factor=3
echo You can close this window.
pause
