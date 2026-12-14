# M1 Core Pipeline Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking. Update the Status column in the runbook table when a task starts (`doing`) and ends (`done` / `blocked: reason`).

**Goal:** Upload an image → `202` + job id → Redis-queued worker makes three watermarked WebP presets in MinIO → status endpoint with presigned URLs.

**Architecture:** One Laravel Rust app (Axum/Tokio) with two run modes: `serve` (API) and `queue:work` (worker). The API validates, writes the original to the S3 disk, inserts an `image_jobs` row and dispatches `ProcessImage { job_id }` inside one `db::transaction` (pushed after commit). Image work lives in a framework-free `imaging` module so it is unit-testable.

**Tech Stack:** Rust 1.100, `laravel-rust` 0.1 (features `redis`, `s3`, Postgres default), `image` 0.25 (decode, resize, orientation), `webp` (lossy encode via libwebp), `uuid` (v7), `sha2`, Postgres 18, Redis 8, MinIO, Podman.

**Spec:** `docs/superpowers/specs/2026-12-14-async-image-processor-design.md` · GitHub milestone "M1 Core pipeline", issues #1–#9.

## Global Constraints

- Rust ≥ 1.99 (pin `1.100` in `mise.toml`). Laravel Rust is 0.x beta: when a framework API in this plan differs from reality, use the real one and add a line to `LEARNINGS.md`.
- Prefer the framework's way. Any bypass gets a `LEARNINGS.md` entry with the reason.
- API is stateless: nothing written to local disk except the framework's per-request temp upload file.
- Endpoints under `/api/v1`. Job id UUIDv7. States `queued`, `processing`, `done`, `failed`.
- Inputs: JPEG, PNG, WebP only, detected from bytes. Max 16 MB (`413`). Max 40 megapixels (`422`).
- Presets: `thumb` 150, `medium` 800, `large` 1600, longest edge, keep aspect, never upscale. Watermark bottom-right on `medium` and `large` only.
- Auto-orient from EXIF, then strip metadata. Output WebP at `jobs/{job_id}/{preset}.webp`. Original at `originals/{job_id}.{ext}`, kept.
- Job: `tries = 3`, backoff `[10s, 60s]`, `timeout = 2 min`. Final failure → `failed` + safe message.
- Presigned output URLs, 15 min, made per `GET`.
- Secrets never committed. Bucket private.
- Each task: `cargo nextest run`, `cargo clippy --all-targets -- -D warnings`, `cargo fmt --check` green before commit. Commits end with the `Co-Authored-By` line.

## Review Focus

1. **Queue push fails after the DB commit** (Redis down): the row would sit `queued` forever. Expect: API answers `503`, row is marked `failed` with `"could not enqueue job"`. Test in Task 5.
2. **File passes the header probe but is truncated/corrupt**: expect the job to go `failed` on the first attempt with `"unsupported or corrupt image"`, not burn 3 retries. Test in Task 6.
3. **Image smaller than every preset** (e.g. 100×50): expect three outputs, all 100×50, no upscale. Test in Task 4.
4. **Phone photo with EXIF orientation 6**: expect portrait outputs (height > width). Test in Task 4.
5. **Job re-run after partial work or after `done`** (worker died after uploading `thumb`; duplicate delivery): expect overwrite of the same keys and exactly 3 outputs; a `done` job is a no-op. Test in Task 6.

## Runbook

| # | Step | Owner | Status |
|---|---|---|---|
| A1 | Task 1: Podman dev stack (#2) | Claude | done |
| A2 | Task 2: Scaffold Laravel Rust app, API only (#1) | Claude | done |
| A3 | Task 3: Config, migration, model (#3, #4) | Claude | done |
| A4 | Task 4: `imaging` module (part of #6) | Claude | done |
| A5 | Task 5: `POST /api/v1/images` (#5) | Claude | done |
| A6 | Task 6: `ProcessImage` job (#6) | Claude | done |
| A7 | Task 7: `GET /api/v1/jobs/{id}` (#7) | Claude | done |
| A8 | Task 8: End-to-end test (#8) | Claude | done |
| A9 | Task 9: Docs and LEARNINGS (#9) | Claude | done |

| # | Point | Blocks | Status |
|---|---|---|---|
| O1 | Redis driver needs no `jobs` table (docs say so); `failed_jobs` still in Postgres. Confirm in A2. | A3 | done |
| O2 | `laravel new` has no documented API-only flag. Strip frontend by hand in A2; record. | A2 | done |
| O4 | Docs: "another worker reclaims its in-flight jobs roughly a minute later", any driver. Proven in M2 B6; B7 likely closes as not needed. | B6 | |

---

### Task 1: Podman dev stack

**Files:**
- Create: `scripts/dev-stack.sh`, `.env.example`
- Modify: `.gitignore` (add `.env`, `storage/`)

**Interfaces:**
- Produces: pod `imgproc-dev` with Postgres `127.0.0.1:5432` (db `image_processor`, user `app`), Redis `127.0.0.1:6379`, MinIO API `127.0.0.1:9000` / console `9001`, bucket `images` (private). `.env.example` keys used by all later tasks: `APP_ENV`, `APP_KEY`, `APP_URL`, `DATABASE_URL`, `QUEUE_CONNECTION=redis`, `REDIS_URL`, `FILESYSTEM_DISK=s3`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY`, `AWS_DEFAULT_REGION=us-east-1`, `AWS_BUCKET=images`, `AWS_ENDPOINT=http://127.0.0.1:9000`, `AWS_USE_PATH_STYLE_ENDPOINT=true`, `IMAGING_WATERMARK_PATH=resources/watermark/logo.png`.

- [ ] **Step 1:** Write `scripts/dev-stack.sh up|down|status|reset`. `up`: `podman pod create --name imgproc-dev -p …`, then `docker.io/library/postgres:18`, `docker.io/library/redis:8`, `quay.io/minio/minio` (`server /data --console-address :9001`) with named volumes `imgproc-pg`, `imgproc-redis`, `imgproc-minio`; wait for health; create bucket with a one-shot `quay.io/minio/mc` container (`mc mb --ignore-existing`). Credentials read from `.env` (fail if missing). `reset` = `down` + remove volumes. Use plain `podman run` flags that map 1:1 to Quadlet keys (M2 converts them).
- [ ] **Step 2:** `cp .env.example .env`, run `scripts/dev-stack.sh up`.
- [ ] **Step 3: Verify.** `podman exec imgproc-dev-pg pg_isready` → `accepting connections`; `podman exec imgproc-dev-redis redis-cli ping` → `PONG`; `podman run --rm --pod imgproc-dev quay.io/minio/mc …ls local/images` → exit 0. Re-run `up` → no error (idempotent).
- [ ] **Step 4: Commit** `chore: podman dev stack for postgres, redis, minio`.

### Task 2: Scaffold Laravel Rust app (API only)

**Files:**
- Replace: `Cargo.toml`, `src/main.rs` with scaffold output; create `src/app.rs`, `src/routes/api.rs`, `src/config/*`, `database/migrations/`, `src/testing.rs`
- Modify: `mise.toml` (`rust = { version = "1.100", profile = "default" }`)
- Create: `LEARNINGS.md`
- Delete: frontend parts of scaffold (`resources/js`, `package.json`, Vite config, Inertia routes/views), unless the app will not build without them (then record)

**Interfaces:**
- Produces: lib crate `app`; `laravel-rust = { version = "0.1", features = ["redis", "s3"] }`; `/up` returns 200; `src/testing.rs` with `.refresh_database()` and `DATABASE_URL=postgres://app:…@127.0.0.1/image_processor_test`.

- [ ] **Step 1:** Install the `laravel` CLI (`curl -fsSL https://laravel.com/install.sh | sh`; ask the user before running it). Run `laravel new image-processor --rust` in the scratch dir, copy result into the repo (keep `.git`, `mise.toml`, `docs/`, `scripts/`, `.env.example`).
- [ ] **Step 2:** Strip frontend; remove `web` routes except none needed; keep `routing.api(...)` and `.health("/up")`. Add features `redis`, `s3`.
- [ ] **Step 3: Verify.** `cargo build` ok; `laravel migrate` ok against dev stack; `laravel route:list` shows `/up`; `laravel serve` (or `laravel dev` without Vite) + `curl -fsS localhost:8000/up` → 200. `cargo nextest run` green with scaffold tests.
- [ ] **Step 4:** Write `LEARNINGS.md` header + entries for O1, O2 and anything surprising in the scaffold.
- [ ] **Step 5: Commit** `chore: scaffold laravel rust app, api only`.

### Task 3: Config, migration, model

**Files:**
- Create: `src/imaging/mod.rs` (only `Preset` for now; Task 4 fills the module), `src/config/imaging.rs`, `database/migrations/<ts>_create_image_jobs_table.rs`, `src/models/image_job.rs`, `resources/watermark/logo.png`
- Modify: `src/config/mod.rs`, `src/config/filesystems.rs` (s3 disk → env above), `src/config/queue.rs` (redis default), `src/models/mod.rs`
- Test: `tests/config_test.rs`, `tests/image_job_model_test.rs`

**Interfaces:**
- Produces:
  - `pub struct Preset { pub name: String, pub max_edge: u32, pub watermark: bool }` (in `app::imaging`, re-exported by config)
  - `pub struct ImagingConfig { pub presets: Vec<Preset>, pub watermark_path: PathBuf, pub max_megapixels: u32, pub max_kilobytes: u32, pub webp_quality: f32, pub url_ttl: Duration }` with defaults: presets thumb/150/false, medium/800/true, large/1600/true; `max_megapixels = 40`; `max_kilobytes = 16384`; `webp_quality = 80.0`; `url_ttl = 15 min`. Accessor per framework config pattern (`config::get::<ImagingConfig>()` or equivalent).
  - `ImageJobStatus` enum `Queued | Processing | Done | Failed`, stored as text `queued|processing|done|failed`.
  - Model `ImageJob` with columns from spec §3: `id: Uuid`, `status`, `original_key: String`, `original_content_type: String`, `original_size_bytes: i64`, `content_sha256: Vec<u8>`, `width/height: Option<i32>`, `outputs: Json<Vec<Output>>` (default `[]`), `attempts: i32` (default 0), `error: Option<String>`, `created_at`, `updated_at`, `finished_at: Option<…>`.
  - `pub struct Output { pub preset: String, pub key: String, pub width: u32, pub height: u32, pub size_bytes: u64 }` (serde).
  - `idempotency_key`, `user_id` not added (M3/M4).

- [ ] **Step 1: Write failing tests.**
  - `imaging_config_defaults`: presets == `[("thumb",150,false),("medium",800,true),("large",1600,true)]`, `max_megapixels == 40`, `url_ttl == 15 min`.
  - `image_job_round_trip`: `create!(ImageJob { id: Uuid::now_v7(), status: Queued, … })`, then `ImageJob::find_or_fail(id)` returns same fields; `app.assert_database_has("image_jobs", json!({"id": id, "status": "queued", "attempts": 0}))`.
  - `image_job_rejects_bad_status`: raw insert with `status = 'nope'` fails (CHECK constraint).
- [ ] **Step 2: Run** `cargo nextest run config_test image_job_model_test` → FAIL (missing types/table).
- [ ] **Step 3:** Implement config section, migration (`uuid` PK, `jsonb` outputs default `'[]'`, `timestamptz` timestamps, `CHECK (status IN (...))`, index on `status`). If the schema builder lacks uuid/jsonb/CHECK, use `db::query!` raw SQL in the migration and record it. Implement model. Make `logo.png` (≈400×120, white text "SAMPLE" on transparent, ~60% alpha) with `magick`; commit the PNG.
- [ ] **Step 4: Run** tests → PASS. `laravel migrate` on dev DB ok.
- [ ] **Step 5: Commit** `feat: imaging config, image_jobs migration and model`.

### Task 4: `imaging` module

Framework-free. All CPU work; callers run it in `spawn_blocking`.

**Files:**
- Create: `src/imaging/mod.rs`, `src/imaging/probe.rs`, `src/imaging/render.rs`, `tests/fixtures/` (`landscape.jpg` 3000×2000, `small.png` 100×50 with alpha, `exif6.jpg` stored 400×300 with Orientation=6, `truncated.jpg` first 2 KB of `landscape.jpg`, `anim.gif`, `huge-header.png` header claiming 8000×6000)
- Modify: `Cargo.toml` (`image = { version = "0.25", default-features = false, features = ["jpeg","png","webp"] }`, `webp`, `sha2`)
- Test: unit tests in each file

**Interfaces:**
- Produces:
  - `pub enum InputFormat { Jpeg, Png, WebP }` with `fn extension(&self) -> &'static str` (`jpg|png|webp`) and `fn mime(&self) -> &'static str`.
  - `pub struct Probe { pub format: InputFormat, pub width: u32, pub height: u32 }`
  - `pub enum ImagingError { Unsupported, TooManyPixels { width: u32, height: u32 }, Corrupt(String), Encode(String) }` (`thiserror`). `fn safe_message(&self) -> &'static str`: `Unsupported|Corrupt` → `"unsupported or corrupt image"`, `TooManyPixels` → `"image exceeds 40 megapixels"`, `Encode` → `"processing failed"`.
  - `pub fn probe(bytes: &[u8], max_megapixels: u32) -> Result<Probe, ImagingError>`: guess format from magic bytes, read header dimensions only (no full decode).
  - `pub fn target_size(width: u32, height: u32, max_edge: u32) -> (u32, u32)`: longest edge to `max_edge`, aspect kept (round, min 1), never larger than input.
  - `pub fn decode_oriented(bytes: &[u8], max_megapixels: u32) -> Result<DynamicImage, ImagingError>`: decoder with `Limits` (max dims), read `orientation()`, `apply_orientation`. Re-encoding drops all metadata.
  - `pub fn apply_watermark(img: &mut RgbaImage, logo: &RgbaImage)`: scale logo to 20% of image width (keep aspect, never > logo native size), margin = 2% of width (min 4 px), alpha-blend bottom-right (`imageops::overlay`).
  - `pub struct Rendition { pub preset: String, pub width: u32, pub height: u32, pub webp: Vec<u8> }`
  - `pub fn render(img: &DynamicImage, presets: &[Preset], logo: &RgbaImage, quality: f32) -> Result<Vec<Rendition>, ImagingError>`: per preset `target_size` → `resize` (Lanczos3) → watermark if `preset.watermark` → lossy WebP with alpha at `quality`.

- [ ] **Step 1: Write failing tests.**
  - `target_size(3000, 2000, 800) == (800, 533)`; `target_size(2000, 3000, 150) == (100, 150)`; `target_size(100, 50, 1600) == (100, 50)`; `target_size(1, 5000, 150) == (1, 150)`.
  - `probe` on `landscape.jpg` → `Jpeg, 3000, 2000`; `small.png` → `Png`; `anim.gif` → `Err(Unsupported)`; `b"hello"` → `Err(Unsupported)`; `huge-header.png` with limit 40 → `Err(TooManyPixels { width: 8000, height: 6000 })`.
  - `decode_oriented(exif6.jpg)` → `height() > width()` (300×400).
  - `decode_oriented(truncated.jpg)` → `Err(Corrupt(_))`.
  - `render(small.png, default presets)` → 3 renditions, each 100×50 (Review Focus 3); each `webp` starts with `RIFF` and decodes back to the stated size with an alpha channel.
  - `render(landscape.jpg)` → sizes `150×100`, `800×533`, `1600×1067`.
  - `apply_watermark` on a 800×533 black image with an opaque white 400×120 logo: pixel at (800-16-1, 533-16-1) is white-ish; pixel (10,10) stays black; bounding box of changed pixels width == 160.
- [ ] **Step 2: Run** `cargo nextest run imaging` → FAIL.
- [ ] **Step 3:** Implement per Interfaces. Generate fixtures with `magick` (`exif6.jpg` via `exiftool -Orientation=6 -n`); commit fixtures (keep each < 1 MB).
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `feat: imaging module for probe, orient, resize, watermark, webp`.

### Task 5: `POST /api/v1/images`

**Files:**
- Create: `src/http/images.rs` (or the scaffold's controller dir), `src/services/uploads.rs`
- Modify: `src/routes/api.rs` (`route.post("/v1/images", images::store)`; `/api` prefix is automatic)
- Test: `tests/post_images_test.rs`

**Interfaces:**
- Consumes: `imaging::probe`, `ImageJob`, `ImagingConfig`, `ProcessImage { job_id: Uuid }` (struct defined here as a stub with an empty `handle`; Task 6 fills it).
- Produces:
  - Input `#[laravel::input] struct UploadImage { #[validate(required, image, max_kilobytes(16384))] image: UploadedFile }`.
  - `202` body `{"job_id": "<uuid>", "status": "queued", "status_url": "<APP_URL>/api/v1/jobs/<uuid>"}`, header `Location: /api/v1/jobs/<uuid>`.
  - `422` for GIF/BMP or > 40 MP, same JSON shape as framework validation errors (`errors.image[]`). Use a custom validation rule if the framework has one; otherwise build the same shape by hand and record.
  - Order: probe bytes → `storage::put` original to `originals/{id}.{ext}` → `db::transaction { create!(ImageJob{queued, sha256, size, content_type}); ProcessImage{job_id}.dispatch() }`. On transaction error after commit: `update!(job { status: Failed, error: "could not enqueue job" })`, return `503`. Upload before transaction (orphan object on DB failure is acceptable; record).

- [ ] **Step 1: Write failing tests** (`storage::fake("s3")`, `queue::fake()`):
  - `accepts_jpeg_returns_202`: attach `Attachment::from_path("tests/fixtures/landscape.jpg")` → `assert_status(202)`, `assert_json_path("status","queued")`, `Location` header == `/api/v1/jobs/{job_id}`; `disk.assert_exists("originals/{job_id}.jpg")`; `queue.assert_pushed_times::<ProcessImage>(1)`; `assert_database_has("image_jobs", {"id": job_id, "status": "queued", "original_content_type": "image/jpeg"})`.
  - `rejects_gif_422`: `anim.gif` → `assert_unprocessable()`, `assert_invalid(&["image"])`, nothing pushed, nothing stored.
  - `rejects_missing_file_422`.
  - `rejects_huge_dimensions_422`: `huge-header.png` → 422, message `"image exceeds 40 megapixels"`.
  - `rejects_over_16mb_413`: `Attachment::from_data(vec![0; 17 * 1024 * 1024], "big.jpg")` → `assert_status(413)`.
  - `enqueue_failure_marks_failed_503` (Review Focus 1): `with_env("QUEUE_CONNECTION","redis")` + `REDIS_URL=redis://127.0.0.1:1` → `assert_status(503)`; the single row has `status = failed`, `error = "could not enqueue job"`. If the test harness cannot override env per test, put this test in Task 8's e2e suite (stop Redis) and note it.
- [ ] **Step 2: Run** `cargo nextest run post_images_test` → FAIL.
- [ ] **Step 3:** Implement handler + `services::uploads::store_original(bytes, &Probe, job_id) -> laravel::Result<String>` (returns key). Probe runs in `spawn_blocking`.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `feat: POST /api/v1/images returns 202 and queues job`.

### Task 6: `ProcessImage` job

**Files:**
- Modify: `src/jobs/process_image.rs` (fill stub), `src/jobs/mod.rs`
- Test: `tests/process_image_test.rs`

**Interfaces:**
- Consumes: `ImageJob`, `imaging::{decode_oriented, render, ImagingError}`, `ImagingConfig`.
- Produces: `#[job(tries = 3, backoff = [10.seconds(), 60.seconds()], timeout = 2.minutes())] impl ProcessImage { async fn handle(self) -> laravel::Result<()>; async fn failed(self, error: &laravel::Error) -> laravel::Result<()> }`.

Behaviour of `handle`:
1. Load row; if `status == done` → return `Ok` (Review Focus 5).
2. `update!` `status = processing`, `attempts += 1`.
3. Read original (`get_with_limit`, 16 MB — `storage::get` caps at 8 MiB).
4. `spawn_blocking`: `decode_oriented` + `render`. Logo loaded once per worker process (`OnceLock<RgbaImage>`).
5. `ImagingError::{Unsupported, Corrupt, TooManyPixels}` → permanent: set `failed` + `safe_message()`, `finished_at`, return `Ok` (no retry). `Encode` and storage errors → return `Err` (retried).
6. Upload each rendition to `jobs/{id}/{preset}.webp` (`image/webp`), overwriting.
7. `update!` `status = done`, `width/height` (oriented original), `outputs` (exactly the 3 presets, built fresh), `error = None`, `finished_at = now`.

`failed`: set `status = failed`, `error = "processing failed"`, `finished_at`. Never put `error.to_string()` in the row; log it with `tracing::error!`.

- [ ] **Step 1: Write failing tests** (`storage::fake("s3")`; call `ProcessImage { job_id }.handle()` directly or via sync queue):
  - `processes_jpeg_to_three_webps`: seed row + original `landscape.jpg` → row `done`, `outputs` presets `[thumb, medium, large]` with sizes from Task 4, keys `jobs/{id}/thumb.webp` … exist, `attempts == 1`, `width == 3000`.
  - `corrupt_image_fails_without_retry` (Review Focus 2): original = `truncated.jpg` → `handle()` returns `Ok`, row `failed`, `error == "unsupported or corrupt image"`, `attempts == 1`.
  - `rerun_after_partial_upload_overwrites` (Review Focus 5): pre-put a junk `jobs/{id}/thumb.webp`, row `processing`, `attempts = 1` → after `handle()` row `done`, `outputs.len() == 3`, `attempts == 2`, thumb content is a valid WebP.
  - `done_job_is_noop`: row `done` → `handle()` `Ok`, `attempts` unchanged, no new puts.
  - `failed_hook_sets_safe_message`: call `failed(&err)` → row `failed`, `error == "processing failed"`.
  - `missing_original_is_retried`: no original in storage → `handle()` returns `Err`.
- [ ] **Step 2: Run** `cargo nextest run process_image_test` → FAIL.
- [ ] **Step 3:** Implement.
- [ ] **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `feat: ProcessImage job makes watermarked webp presets`.

### Task 7: `GET /api/v1/jobs/{id}`

**Files:**
- Create: `src/http/jobs.rs`
- Modify: `src/routes/api.rs` (`route.get("/v1/jobs/{job}", jobs::show)`)
- Test: `tests/get_job_test.rs`

**Interfaces:**
- Consumes: `ImageJob`, `ImagingConfig.url_ttl`, `storage::temporary_url`.
- Produces: `200` body
  ```json
  {"job_id": "…", "status": "done", "created_at": "…", "updated_at": "…", "error": null,
   "outputs": [{"preset": "thumb", "width": 150, "height": 100, "size_bytes": 1234, "url": "…"}]}
  ```
  `outputs` is `[]` unless `done`. `error` only non-null when `failed`. Unknown id or non-UUID → `404` (model binding / `Params<Uuid>`).

- [ ] **Step 1: Write failing tests:**
  - `queued_job_has_no_outputs`: `assert_json_path("status","queued")`, `assert_json_count_at("outputs", 0)`.
  - `done_job_has_presigned_urls`: 3 outputs, each `url` non-empty and contains `jobs/{id}/` (and an expiry param when the fake disk produces one).
  - `failed_job_shows_safe_error`.
  - `unknown_id_404`: random `Uuid::now_v7()` → 404. `not_a_uuid_404`: `/api/v1/jobs/abc` → 404.
- [ ] **Step 2: Run** → FAIL. **Step 3:** Implement. **Step 4: Run** → PASS.
- [ ] **Step 5: Commit** `feat: GET /api/v1/jobs/{id} with presigned output urls`.

### Task 8: End-to-end test

**Files:**
- Create: `tests/e2e_test.rs` (each test `#[ignore = "needs dev stack"]`), `scripts/e2e.sh`

**Interfaces:**
- Consumes: dev stack (Task 1), real binary.
- Produces: `scripts/e2e.sh`: `dev-stack.sh up` → `laravel migrate --force` → start `serve` and `queue:work --concurrency=2` in background → `cargo nextest run --run-ignored only e2e` → stop both. M2 CI reuses it.

- [ ] **Step 1: Write tests** (HTTP via `reqwest` against `APP_URL`):
  - `upload_to_done`: POST `landscape.jpg` → 202 within 1 s; poll GET every 250 ms up to 30 s → `done`; download each `url` → 200, `content-type: image/webp`, decodes to stated size.
  - `corrupt_upload_ends_failed`: POST `truncated.jpg`… if probe rejects it (422), assert 422 instead; record which.
  - `enqueue_failure_503` if moved from Task 5: `podman stop imgproc-dev-redis`, POST → 503, row `failed`; restart Redis.
- [ ] **Step 2: Run** `scripts/e2e.sh` → PASS. Run twice (idempotent stack).
- [ ] **Step 3: Commit** `test: end-to-end pipeline against podman stack`.

### Task 9: Docs and LEARNINGS

**Files:**
- Create: `README.md`, `docs/api.md`
- Modify: `LEARNINGS.md`

- [ ] **Step 1:** `README.md`: what it is (Laravel Rust evaluation), architecture diagram (text), prerequisites (Rust 1.100, Podman, `laravel` CLI), run locally (`dev-stack.sh up`, `migrate`, `serve`, `queue:work`), tests (unit/feature/e2e), milestone links.
- [ ] **Step 2:** `docs/api.md`: both endpoints, request/response examples with `curl`, every status code (`202, 200, 404, 413, 422, 503`), job states, URL lifetime.
- [ ] **Step 3:** `LEARNINGS.md`: one entry per finding from Tasks 2–8, format `### <title>` · **Area** · **What happened** · **Workaround** · **Severity** (blocker/annoying/fine). Tag matching GitHub issues with `framework-finding`.
- [ ] **Step 4: Verify** every command in README runs as written on a clean `dev-stack.sh reset`.
- [ ] **Step 5: Commit** `docs: readme, api reference, learnings for M1`.
