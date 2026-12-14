# Async Image Processor on Laravel Rust (spec)

Date: 2026-12-14 · Status: **draft, for review** · Related: https://laravel.com/rust/docs, GitHub `martikan/image-processor`

## 1. Goal

Build a production-shaped sample API: a user uploads an image, the API answers `202 Accepted`
with a job id at once, and a background worker resizes, watermarks and uploads the results to
S3-compatible storage.

The real purpose is to **evaluate Laravel Rust (0.x beta) in depth before using it for real
work**. So the sample goes deep (hardening, auth, metrics, deployment, docs), is delivered in
milestones tracked as GitHub milestones and issues, and records what we learn about the framework.

### Success criteria

1. `POST /api/v1/images` returns `202` with a job id in well under a second for a 16 MB image,
   measured from the moment the request body is fully received, on a local network (Claude's call).
2. A worker produces three watermarked WebP presets plus keeps the original in MinIO; `GET
   /api/v1/jobs/{id}` reports `done` with presigned URLs.
3. The API runs as N stateless replicas under Podman Quadlet with no shared local disk; killing a
   replica or a worker mid-job loses no job.
4. Each milestone ships with tests, docs, and entries in `LEARNINGS.md`.
5. Later milestones add token auth, metrics/tracing and a Kubernetes deployment.

### Goals, non-goals, anti-goals

- **Goals:** realistic API + worker split; exercise framework upload, validation, queue, storage,
  DB, testing, config; reproducible local stack; honest framework findings.
- **Non-goals:** a frontend/UI (API only, no Inertia/Vite); webhooks/callbacks (client polls);
  image editing beyond resize + watermark; multi-tenant billing.
- **Anti-goals:** working around the framework so much that we no longer test it (prefer the
  framework's way; when we must bypass it, record why in `LEARNINGS.md`); any state on the API
  host's local disk; sample-quality shortcuts that would be unacceptable in prod (no secrets in
  repo, no public bucket).

## 2. Decisions

| # | Decision |
|---|---|
| D1 | Framework: Laravel Rust (`laravel-rust` 0.x, Axum/Tokio). Scaffold with `laravel new --rust`; it replaces the current plain `cargo` hello-world. Requires Rust ≥ 1.99 (update `mise.toml`). API only: no frontend build. |
| D2 | Database: **PostgreSQL** (framework default, most tested path; native `uuid`, `jsonb`). MariaDB rejected: only the `database-mysql` feature exists, MariaDB not named in docs. |
| D3 | Queue: **Redis** driver (`redis` feature). Postgres is the source of truth for job records and `failed_jobs`. |
| D4 | Storage: framework `s3` disk. **MinIO** locally and in test. Bucket is private. |
| D5 | Runtime: **Podman Quadlet** units for the app only (API, worker, migrate, proxy), local + test. Infra (Postgres, Redis, MinIO) is not a unit: the dev stack locally, managed services elsewhere. Kubernetes comes later (M6) as another way to run the same app image. (Changed 2026-12-14; first draft had infra units too.) |
| D6 | API is stateless and horizontally scalable. Uploads are streamed to MinIO by the API before dispatch; nothing kept on local disk beyond the framework's temp upload file for the request. |
| D7 | Upload flow **A**: client → multipart → API → MinIO `originals/{job_id}.{ext}` → `INSERT` job row (`queued`) → dispatch `ProcessImage { job_id }` (dispatch deferred until the transaction commits). Job payload carries only the id. |
| D8 | Endpoints (`/api/v1`): `POST /images` (multipart field `image`) → `202 {job_id, status, status_url}` with `Location` header; `GET /jobs/{id}` → `{job_id, status, created_at, updated_at, error?, outputs[]}`; `/up` health. |
| D9 | Job states: `queued → processing → done`, or `failed` after the last try. Job attributes: `tries = 3`, backoff `[10s, 60s]`, `timeout = 2 min`. Final failure sets `failed` with a safe error message (via the job's `failed` hook). A killed attempt counts against `tries` (Claude's call). |
| D10 | Input: JPEG, PNG, WebP only, detected from bytes (`content_type()`, not client headers). Max 16 MB (framework default), max 40 megapixels (checked from header before full decode). Otherwise `422` (`413` for oversized body). |
| D11 | Processing: auto-orient from EXIF, then strip metadata. Presets from config: `thumb` 150, `medium` 800, `large` 1600 (longest edge, keep aspect ratio, never upscale). Logo PNG watermark bottom-right on `medium` and `large`, skipped on `thumb`. Output WebP to `jobs/{job_id}/{preset}.webp`. Original kept. Image work uses the `image` crate (+ a WebP encoder), run in `spawn_blocking`. |
| D12 | Output URLs: presigned (`temporary_url`), 15 min lifetime, generated on each `GET /jobs/{id}`. |
| D13 | Job id: UUIDv7. |
| D14 | Docs ship with every milestone (README, run guide, API reference). `LEARNINGS.md` records framework gaps, bugs and surprises. |
| D16 | "Test" environment = CI runner + developer laptop. Quadlet units are used on the laptop; CI runs the same image with plain `podman run` (no systemd on runners). No shared test server for now. |
| D17 | No job lost on worker kill. Verify in A1 whether the Redis driver re-delivers a reserved job after a timeout. If it does not, the stuck-job sweeper (C5) moves into M2 (step B7) as the recovery path, still using the framework queue; the gap goes in `LEARNINGS.md`. No hand-written queue. |
| D18 | `Idempotency-Key` is unique per user: unique on `(user_id, idempotency_key)` with `NULLS NOT DISTINCT` (works before M4, when `user_id` is null). Same key + same image (SHA-256) → original job (`202`, same body). Same key + different image → `422`. (Claude's call.) |
| D15 | Tracking: one GitHub milestone per phase, issues with labels (type, area, priority). Tool: `gh` CLI. |

### Approaches considered (upload flow)

| | Approach | Trade-off | Verdict |
|---|---|---|---|
| A | API receives multipart, streams to MinIO, queues job id | Matches "upload → 202"; bytes pass through API (fine at 16 MB) | **Picked** |
| B | Presigned direct upload, then "start job" call | Best scaling, but two calls and late validation; not "upload → 202" | Possible later optional feature |
| C | Image bytes inside the Redis job payload | Simplest, but big blobs in Redis memory, lost on wipe | Rejected |

## 3. Data model

`image_jobs` (Postgres):

| Column | Type | Notes |
|---|---|---|
| `id` | `uuid` PK | UUIDv7 |
| `status` | `text` + `CHECK` (`queued`, `processing`, `done`, `failed`) | |
| `original_key` | `text` | `originals/{id}.{ext}` |
| `original_content_type` | `text` | detected from bytes |
| `original_size_bytes` | `bigint` | |
| `width`, `height` | `int` null | filled by worker |
| `outputs` | `jsonb` | `[{preset, key, width, height, size_bytes}]` |
| `attempts` | `int` | |
| `error` | `text` null | safe message only |
| `idempotency_key` | `text` null | M3; unique with `user_id` (D18) |
| `content_sha256` | `bytea` | hash of original, for idempotency check |
| `user_id` | FK null | M4 |
| `created_at`, `updated_at`, `finished_at` | `timestamptz` | |

Plus framework tables: `jobs` is not needed with Redis; `failed_jobs` lives in Postgres.

## 4. Milestones and steps

Docs and `LEARNINGS.md` updates are part of every milestone.

### M1. Core pipeline

| # | Step | Owner | Status |
|---|---|---|---|
| A1 | Scaffold Laravel Rust app in repo, Rust ≥ 1.99 in `mise.toml`, strip frontend | Claude | |
| A2 | Local dev stack: Postgres, Redis, MinIO as Podman containers (compose-free, Quadlet-ready) | Claude | |
| A3 | Config: S3 disk → MinIO, Redis queue, presets + watermark path in `src/config/` | Claude | |
| A4 | Migration + model `image_jobs` | Claude | |
| A5 | `POST /api/v1/images`: validation, stream to MinIO, insert, dispatch, `202` | Claude | |
| A6 | `ProcessImage` job: orient, strip, resize, watermark, WebP, upload, mark done/failed | Claude | |
| A7 | `GET /api/v1/jobs/{id}` with presigned URLs; `404` for unknown id | Claude | |
| A8 | Tests: unit (image ops), feature (`storage::fake`, `queue::fake`), one end-to-end against real stack | Claude | |
| A9 | README, API reference, `LEARNINGS.md` | Claude | |

### M2. Run it (Podman Quadlet + CI)

| # | Step | Owner | Status |
|---|---|---|---|
| B1 | Multi-stage `Containerfile` (one image, `serve` and `queue:work` entrypoints), non-root, slim base | Claude | |
| B2 | Quadlet units for the app: network, migrate (oneshot), API (scalable template `api@.container`), worker; infra from the dev stack | Claude | |
| B3 | Reverse proxy / load balancer in front of API replicas | Claude | |
| B4 | Secrets via Podman secrets, `.env.example` | Claude | |
| B5 | CI (GitHub Actions): fmt, clippy, nextest, cargo-deny, image build, e2e against containers | Claude | |
| B6 | Scale test: N API replicas + M workers, kill one mid-job, no job lost | Claude | |
| B7 | Only if A1 finds no re-delivery (D17): stuck-job sweeper pulled forward from C5 | Claude | |

### M3. Harden

| # | Step | Owner | Status |
|---|---|---|---|
| C1 | `Idempotency-Key` header support | Claude | |
| C2 | Decode-bomb and corrupt-file handling, safe error messages | Claude | |
| C3 | Graceful shutdown for API and worker (`SERVER_SHUTDOWN_TIMEOUT`, stop timeout > 2× job timeout) | Claude | |
| C4 | Failed jobs: inspect/retry runbook (`queue:failed`, `queue:retry`) | Claude | |
| C5 | Stuck-job sweeper (job in `processing` past timeout) via scheduler | Claude | |
| C6 | Consistent error format (problem+json), request id | Claude | |
| C7 | Load test with `hyperfine`/`oha`; profile worker | Claude | |
| C8 | Optional: presigned direct-upload flow (approach B) | Claude | |

### M4. Auth

| # | Step | Owner | Status |
|---|---|---|---|
| D1 | Users + API tokens (framework auth if it fits, record findings) | Claude | |
| D2 | Jobs owned by user; `GET /jobs/{id}` only for owner | Claude | |
| D3 | Rate limiting per token | Claude | |

### M5. Observability

| # | Step | Owner | Status |
|---|---|---|---|
| E1 | Structured JSON logs, request/job correlation id | Claude | |
| E2 | Prometheus metrics: request latency, queue depth, job duration, failures | Claude | |
| E3 | OpenTelemetry tracing API → queue → worker | Claude | |
| E4 | Readiness check (DB, Redis, S3) separate from `/up` liveness | Claude | |

### M6. Kubernetes

| # | Step | Owner | Status |
|---|---|---|---|
| F1 | Manifests or Helm chart: API Deployment, worker Deployment, migrate Job | Claude | |
| F2 | HPA for API (CPU) and workers (queue depth) | Claude | |
| F3 | Docs: running on a local cluster (kind/k3d) | Claude | |

## 5. Left to the builder

- Exact crate choices for WebP encoding and watermark compositing.
- Reverse proxy choice in M2 (Caddy/Traefik/nginx).
- Label set details and issue granularity beyond the steps above.
- Metric names, log fields.

## 6. Open points

| # | Point | Blocks | Status |
|---|---|---|---|
| O1 | Does the Redis queue driver need any Postgres `jobs` table? Verify in docs during A1. | A3 | |
| O2 | Does `laravel new --rust` allow API-only (no Node/Vite)? If not, record in `LEARNINGS.md` and strip by hand. | A1 | |
| O4 | Does the Redis driver re-deliver a reserved job after timeout (D17)? | B6, B7 | |
| O3 | Does framework auth provide API tokens, or must we build them? | D1 | |
