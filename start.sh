#!/bin/bash

echo "========================================="
echo "      Starting NexU Fullstack App        "
echo "      (Linux Shell Mode)                 "
echo "========================================="

echo -e "\n[0/4] Pulling Docker images..."
docker pull scylladb/scylla:latest
docker pull minio/minio:latest
docker pull getmeili/meilisearch:v1.13
docker pull postgres:16

echo -e "\n[1/4] Starting Scylla + MinIO + Meilisearch + PostgreSQL..."
docker compose up -d scylla-node1 scylla-node2 scylla-node3 minio meilisearch postgres

echo -e "\n[2/4] Starting Rust Backend..."
export SCYLLA_RF=3
export SCYLLA_URI=127.0.0.1:9042,127.0.0.1:9043,127.0.0.1:9044
export MINIO_ENDPOINT=http://127.0.0.1:9000
export MINIO_ACCESS_KEY=nexu_admin
export MINIO_SECRET_KEY=nexu_secret_123
export MINIO_BUCKET=nexu-resources
export MEILI_URL=http://127.0.0.1:7700
export MEILI_MASTER_KEY=nexu_meili_master
export MEILI_INDEX_RESOURCES=resources
export MEILI_INDEX_STUDENTS=students
export DATABASE_URL=postgres://nexu_admin:nexu_secret_123@127.0.0.1:5432/nexu
cargo run --manifest-path backend/Cargo.toml &
BACKEND_PID=$!

echo -e "\n[3/4] Starting Vite Frontend..."
cd frontend || exit 1
npm run dev &
FRONTEND_PID=$!

echo -e "\nAll services are starting up!"
echo "Backend PID: $BACKEND_PID"
echo "Frontend PID: $FRONTEND_PID"

cleanup() {
    echo -e "\nStopping all services..."
    kill $BACKEND_PID
    kill $FRONTEND_PID
    docker compose stop
    exit
}

trap cleanup SIGINT
wait
