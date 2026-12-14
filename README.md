# image-processor

Async image processing API built on [Laravel for Rust](https://laravel.com/rust/docs)
(`laravel-rust` 0.3, beta). Its real purpose is to **evaluate the framework** before using it
for real work. Findings go in [`LEARNINGS.md`](LEARNINGS.md).

Upload an image, get `202 Accepted` with a job id right away. A background worker resizes it
to three presets, adds a watermark, encodes WebP and stores the results in S3-compatible
storage.

```
client ──multipart──▶ API (stateless, N replicas)
                       ├─ original ──────────▶ MinIO / S3   originals/{id}.{ext}
                       ├─ INSERT image_jobs ─▶ Postgres     (queued)
                       └─ ProcessImage{id} ──▶ Redis queue
                                                 │
                       worker (queue:work) ◀─────┘
                       ├─ decode, orient, resize, watermark, WebP
                       ├─ outputs ──────────▶ MinIO / S3   jobs/{id}/{thumb,medium,large}.webp
                       └─ UPDATE image_jobs ▶ Postgres     (done | failed)

client ──GET /api/v1/jobs/{id}──▶ status + presigned URLs (15 min)
```

- API reference: [`docs/api.md`](docs/api.md)
- Design: [`docs/superpowers/specs/2026-12-14-async-image-processor-design.md`](docs/superpowers/specs/2026-12-14-async-image-processor-design.md)
- Roadmap: [GitHub milestones](https://github.com/martikan/image-processor/milestones) (M1 core → M2 Podman Quadlet + CI → M3 hardening → M4 auth → M5 observability → M6 Kubernetes)

## Prerequisites

- Rust 1.100 (`mise install` reads `mise.toml`)
- Podman
- `laravel` CLI (optional; `cargo run -- <command>` does the same):
  `mise use -g github:laravel/cli-releases@0.5.5`

## Run locally

```sh
cp .env.example .env
scripts/dev-stack.sh up          # Postgres 18, Redis 8, MinIO in pod `imgproc-dev`
cargo run -- key:generate
cargo run -- migrate
cargo run -- serve               # API on http://127.0.0.1:8000
cargo run -- queue:work          # worker, in a second terminal
```

Try it:

```sh
curl -s -F image=@tests/fixtures/landscape.jpg http://127.0.0.1:8000/api/v1/images
curl -s http://127.0.0.1:8000/api/v1/jobs/<job_id>
```

MinIO console: http://127.0.0.1:9001 (credentials from `.env`).
Stop with `scripts/dev-stack.sh down`; wipe data with `scripts/dev-stack.sh reset`.

## Tests

```sh
cargo nextest run        # unit + feature tests (needs Postgres from the dev stack)
scripts/e2e.sh           # end-to-end: starts API + worker against the dev stack
cargo clippy --all-targets -- -D warnings && cargo fmt --check
```

Feature tests use the framework's fakes (`storage::fake`, `queue::fake`) and an isolated
database copy per test. End-to-end tests are `#[ignore]` and run only through `scripts/e2e.sh`.

## Layout

| Path | What |
|---|---|
| `src/http/handlers/` | `images::store` (POST), `jobs::show` (GET) |
| `src/jobs/process_image.rs` | the queued worker job |
| `src/imaging/` | framework-free image work: probe, orient, resize, watermark, WebP |
| `src/models/image_job.rs` | `ImageJob` model, status enum, output JSON |
| `src/config/imaging.rs` | env-tunable limits (`IMAGING_*`) |
| `database/migrations/` | schema |
| `scripts/` | dev stack, e2e runner |
