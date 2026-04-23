# Architecture Overview

NexU follows a modern, decoupled architecture designed for high availability and premium user experience.

## Frontend
A Vite-powered React 19 application. It uses a custom-built design system based on vanilla CSS to achieve high-performance glassmorphism blurs that are often difficult with utility-first frameworks. 

Key Libraries:
- TanStack Query: For asynchronous state management and server synchronization.
- GSAP: For advanced UI animations and transitions.
- Lenis: For high-fidelity smooth scrolling.

## Backend
A high-performance Rust service using the Axum framework. It handles authentication, authorization gating, and serves as an optimized bridge to the ScyllaDB cluster.

Performance Optimizations:
- Prepared Statements: Used for all frequent queries to reduce parsing overhead.
- Native Deserialization: Direct mapping of ScyllaDB rows to Rust structs for minimal latency.
- Non-blocking I/O: Leveraging the Tokio runtime for full concurrency.

## Storage Layer
- ScyllaDB: A distributed NoSQL database used for high-write/high-read data like attendance logs and resource metadata.
- PostgreSQL: Handles relational metadata and core user profiles.
- MinIO: S3-compatible object storage for PDF resources, assignments, and notification attachments.

## Infrastructure
The project is containerized via Docker Compose.
- 3-node ScyllaDB cluster for high availability.
- Meilisearch for ultra-fast document search.
- MinIO for private cloud storage.
