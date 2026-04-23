# Database Schema

NexU utilizes a hybrid database approach to balance relational consistency with massive scalability.

## ScyllaDB (nexu keyspace)

The keyspace is initialized with a Replication Factor (RF) of 3 by default in production.

### attendance
Stores daily attendance records. Partitioned by student_id to ensure fast retrieval of history.
- student_id: uuid (Partition Key)
- date: date (Clustering Key)
- subject: text
- status: text
- marked_by: uuid

### resources
Stores metadata for uploaded files.
- subject: text (Partition Key)
- resource_id: uuid (Clustering Key)
- title: text
- file_key: text (MinIO object key)
- uploaded_by: uuid
- created_at: timestamp

### sessions
High-speed session store for authentication tokens.
- token: text (Primary Key)
- user_id: uuid
- expires_at: timestamp

## PostgreSQL

Used for relational data that requires strict ACID compliance.
- Users: Core authentication data.
- Profiles: User roles, branch information, and class assignments.
- Class Relationships: Mapping of teachers to specific subjects and sections.
