# NEXU ERP (ScyllaDB + Rust + React)

<p align="center">
  <img src="./NEXU.png" alt="NEXU Logo" width="200" />
</p>

NEXU is a premium, high-performance college ERP platform built for speed and aesthetics. It leverages a Rust (Axum) backend powered by ScyllaDB for extreme scalability and a modern React frontend with a high-end glassmorphic design system.

## Highlights

- **Premium Glassmorphism:** State-of-the-art UI featuring backdrop blurs, frosted glass cards, and a fixed dot-pattern foundation.
- **ScyllaDB Optimized:** High-performance data layer using prepared statements and native deserialization for sub-millisecond query responses.
- **Smooth UX:** Integrated Lenis smooth scrolling with intelligent scroll-control for nested overlays (PDF Viewers).
- **Unified PDF Viewer:** Full-screen immersive PDF viewing for resources and assignments without scroll-jacking.
- **Role-Based Workspace:** Specialized dashboards for Students, Teachers, and Admins with strict authorization gating.
- **Teacher Attendance Module:** Automated marking, bulk status updates, and advanced export capabilities (Excel/PDF).
- **Infrastructure Ready:** Fully containerized with Docker Compose, featuring a 3-node ScyllaDB cluster, MinIO for storage, and Meilisearch for discovery.

## Tech Stack

- **Frontend:** React 19, Vite, TanStack Query, GSAP (Animations), Lenis (Smooth Scroll), Vanilla CSS (Custom Design System).
- **Backend:** Rust, Axum, Tokio (Async Runtime), Scylla-Rust-Driver (Native Database Driver).
- **Databases:** 
  - **ScyllaDB:** Primary high-throughput store for attendance, resources, and logs.
  - **PostgreSQL:** Relational store for core user profiles and class hierarchies.
- **Object Storage:** MinIO (S3-compatible) for all document and resource assets.
- **Search:** Meilisearch for lightning-fast resource discovery.
- **Messaging:** Matrix Protocol integration (Secure, Decentralized communication).

## Quick Start (Windows)

Launch the entire ecosystem with a single command:

```bat
start.bat
```

The launcher will:
1. Initialize the 3-node ScyllaDB cluster.
2. Wait for node synchronization and health checks.
3. Boot the Rust backend (automatically migrating keyspaces and tables).
4. Start the Vite development server.

## Wiki and Documentation

For detailed information on architecture and implementation, refer to the internal documentation:
- [Architecture Overview](docs/architecture.md)
- [Database Schema](docs/db_schema.md)
- [UI Design Guidelines](docs/ui_system.md)
- [Release Notes](docs/release_notes.md)

## License

Proprietary License. Strictly for private use only. Unauthorized copying, distribution, or reverse engineering will lead to severe legal consequences.

---
*Built with care by the NexU Team.*
