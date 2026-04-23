#!/bin/bash

echo "========================================="
echo "      Starting NexU Fullstack App        "
echo "      (Linux Shell Mode)                 "
echo "========================================="

# 1. Pull latest images
echo -e "\n[0/3] Pulling Docker images..."
docker pull scylladb/scylla:latest


# 2. Start ScyllaDB Cluster
echo -e "\n[1/3] Starting ScyllaDB Cluster..."
docker compose up -d scylla-node1 scylla-node2 scylla-node3

# 2. Start Backend in background
echo -e "\n[2/3] Starting Rust Backend..."
export SCYLLA_RF=3
export SCYLLA_URI=127.0.0.1:9042,127.0.0.1:9043,127.0.0.1:9044
cargo run --manifest-path backend/Cargo.toml &
BACKEND_PID=$!

# 3. Start Frontend in background
echo -e "\n[3/3] Starting Vite Frontend..."
cd frontend
npm run dev &
FRONTEND_PID=$!

echo -e "\nAll services are starting up!"
echo "Backend PID: $BACKEND_PID"
echo "Frontend PID: $FRONTEND_PID"
echo "ScyllaDB nodes are running in Docker."

# Function to kill background processes on exit
cleanup() {
    echo -e "\nStopping all services..."
    kill $BACKEND_PID
    kill $FRONTEND_PID
    docker compose stop
    exit
}

trap cleanup SIGINT

# Keep the script running to see logs
wait
