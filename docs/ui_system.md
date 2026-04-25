# UI System (Current)

## Design Language

NexU uses a dark "Campus OS" visual style:
- dark surfaces
- glass-like cards
- accent-based action highlights
- module-like dashboard sections

## Frontend Stack

- React 19
- React Router
- TanStack Query
- Vite
- GSAP + Lenis for motion/scroll behavior

## Navigation + Layout

- `CardNav` provides top navigation across public/internal routes.
- Route transitions wrapped in `PageTransition`.
- Pages are lazy-loaded through React `lazy` + `Suspense`.

## Role-aware UX

Navigation and page options vary by authenticated role:
- student
- teacher
- admin

Admin-specific flows include directory controls, whitelist upload workflows, and teacher access management UI.

## Data Fetching

Client APIs are centralized in `frontend/src/lib/localBase.js` and call `/api/*` endpoints.
Session token is sent as `x-session-token` header.

## Bundle/Code-Splitting Strategy

- Route-level lazy loading for major pages.
- Matrix functionality isolated behind lazy `MatrixRoute`.
- Vite manual chunks for heavy third-party libs (vendor, matrix, export tools).

## Known Build Notes

Build currently succeeds with chunk warnings for very large optional feature bundles (e.g., matrix/export tooling).
Those bundles are now isolated so initial route cost is reduced.

