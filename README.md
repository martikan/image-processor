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
cargo run -- key:generate
scripts/dev-stack.sh up      # Postgres, Redis, MinIO + build + migrate + worker + API
```

`up` waits until `http://127.0.0.1:8000/up` answers. Running it again is safe.

| Command | Does |
|---|---|
| `scripts/dev-stack.sh up` | containers, build, migrate, worker, API |
| `scripts/dev-stack.sh stack` | containers only (run the app yourself with `cargo run -- serve` / `queue:work`) |
| `scripts/dev-stack.sh status` | containers and app processes |
| `scripts/dev-stack.sh logs` | follow API and worker logs (`.run/*.log`) |
| `scripts/dev-stack.sh down` | stop API and worker, remove containers (data kept) |
| `scripts/dev-stack.sh reset` | `down` and delete data volumes |

Try it:

```sh
ID=$(curl -s -F image=@tests/fixtures/landscape.jpg http://127.0.0.1:8000/api/v1/images | jq -r .job_id)
curl -s http://127.0.0.1:8000/api/v1/jobs/$ID | jq
```

MinIO console: http://127.0.0.1:9001 (credentials from `.env`).

## Container image

One image runs both the API and the worker (`Containerfile`: release build on
`rust:1.100-slim-trixie`, runtime `gcr.io/distroless/cc-debian13:nonroot`, uid 65532, about 96 MB).

```sh
podman build -t localhost/image-processor:dev .
podman run --rm localhost/image-processor:dev --help                 # all commands

# against the dev stack (scripts/dev-stack.sh stack)
podman run --rm --network host --env-file .env --read-only --tmpfs /tmp \
  localhost/image-processor:dev                                      # API on :8000 (serve)
podman run --rm --network host --env-file .env --read-only --tmpfs /tmp \
  localhost/image-processor:dev queue:work --concurrency=2           # worker
```

The image listens on `0.0.0.0:8000`. It needs no volume: a tmpfs `/tmp` holds the upload
temp file, and everything else lives in Postgres, Redis and S3.

## App under Quadlet

The app (migrate, N API replicas, M workers) runs as Podman Quadlet units under
`systemd --user`, on top of the dev stack's Postgres, Redis and MinIO: `scripts/quadlet.sh up 2 2`.
See [docs/run-quadlet.md](docs/run-quadlet.md).

## Tests

```sh
cargo nextest run        # unit + feature tests (needs Postgres from the dev stack)
scripts/e2e.sh           # end-to-end: own API + worker against the dev stack (stop `up` first)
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
