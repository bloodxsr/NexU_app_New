# Release Notes (v1.1.0)

## Major UI/UX Upgrades
- Full Glassmorphic Interface: Every major module (Dashboard, Attendance, Resources, etc.) now features a premium backdrop-blur effect with semi-transparent frosted cards.
- Fixed Foundation: The background dot-pattern and gradients are now locked to the viewport, ensuring a stable visual anchor while content scrolls smoothly.
- Micro-Animations: Refined hover states on all feature cards and interactive elements for a more tactile experience.
- Clean Dashboard Hero: Removed redundant quick-action buttons from the hero section to prioritize the core module grid.

## Backend and Data Performance
- ScyllaDB Optimization: Attendance and Resource queries now use Prepared Statements and Native Type Deserialization, reducing latency and CPU overhead.
- Asynchronous Scalability: All database operations are fully non-blocking, leveraging the high-throughput capabilities of the 3-node ScyllaDB cluster.

## Stability and Bug Fixes
- React Hook Initialization: Resolved critical hook placement errors that were crashing the Dashboard and Resources pages.
- PDF Viewer Scrolling: Fixed layout constraints in the PDF overlay that prevented document scrolling; integrated Lenis-lock to stop background scrolling while a document is open.
- Consistent Navigation: Standardized the glassmorphic navigation bar across all routes.
