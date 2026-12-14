# Laravel for Rust: learnings

What we found while building the image processor on Laravel for Rust (`laravel-rust` 0.3.0,
CLI 0.5.5, Rust 1.100). One entry per finding.

Severity: **blocker** (had to stop or bypass the framework), **annoying** (cost time, has a
workaround), **fine** (worth knowing, no harm), **good** (something it does well).

## M1

### Web docs lag the crate version
- **Area:** docs
- **What happened:** laravel.com docs show `laravel-rust = "0.1"`; `laravel new` scaffolds `0.3`.
- **Workaround:** use the docs bundled in the crate (`node .agents/skills/writing-laravel-rust-apps/scripts/docs-path.mjs` prints the path). They match the installed version.
- **Severity:** annoying

### Version-matched docs and agent skills ship with the app
- **Area:** docs, tooling
- **What happened:** the scaffold adds `AGENTS.md`, `CLAUDE.md` and `.agents/skills/*` that point at the crate's own Markdown docs.
- **Severity:** good

### CLI installs cleanly with mise
- **Area:** tooling
- **What happened:** the `curl | sh` installer is a cargo-dist script that downloads from GitHub `laravel/cli-releases`. `mise use -g github:laravel/cli-releases@0.5.5` works without the script.
- **Severity:** good

### No API-only option in `laravel new` (O2)
- **Area:** scaffold
- **What happened:** `laravel new --rust` has no flags; it always sets up Inertia + React + Vite and runs `npm install`.
- **Workaround:** stripped by hand: `package*.json`, `tsconfig.json`, `vite.config.ts`, `resources/`, `public/`, Inertia middleware, web routes, broadcast channels, session auth, the `inertia-frontend` skill, the frontend CI job. The `inertia-laravel-rust` crate is still compiled in (default feature of `laravel-rust`).
- **Severity:** annoying

### Redis queue needs no `jobs` table, but `failed_jobs` stays in the DB (O1)
- **Area:** queue
- **What happened:** the scaffold's `create_jobs_table` migration (`laravel::queue::tables!()`) is still needed for `failed_jobs` and batches, even with `QUEUE_CONNECTION=redis`.
- **Severity:** fine

### Worker crash recovery is built in (O4)
- **Area:** queue
- **What happened:** docs (`queues.md`): "If a worker is killed abruptly or its server crashes, another worker reclaims its in-flight jobs roughly a minute later. The interrupted run counts as one attempt." To be proven in M2 (B6); if it holds, B7 is not needed.
- **Severity:** good (pending proof)

### `/up` is not in `route:list` and returns HTML
- **Area:** routing, ops
- **What happened:** `.health("/up")` answers `200` with a small HTML page and does not show in `laravel route:list`. Fine for liveness probes; readiness (DB/Redis/S3) is ours to build (M5, E4).
- **Severity:** fine

### `/_workflow/resume` route is registered by default
- **Area:** routing, security
- **What happened:** `route:list` shows `GET|POST /_workflow/resume` even though we use no workflows. Check in M3 what it accepts and whether it can be turned off.
- **Severity:** fine (to check)

### Not the framework: official MinIO images are gone
- **Area:** infra
- **What happened:** `quay.io/minio/minio` and `docker.io/minio/minio` are no longer pullable. Using `docker.io/chainguard/minio` and `chainguard/minio-client`.
- **Severity:** annoying

### Typed config sections are pleasant
- **Area:** config
- **What happened:** `#[derive(Section)]` with `#[env("X", default = .., minutes)]` gives typed config (`PathBuf`, `f32`, `ExactDuration`) with no registration. Read with `laravel::config().section::<T>()`. The returned config must be bound to a variable before calling `section` (temporary borrow).
- **Severity:** good

### S3 disk and Redis queue need no config code
- **Area:** storage, queue
- **What happened:** `FILESYSTEM_DISK=s3`, `AWS_ENDPOINT`, `AWS_USE_PATH_STYLE_ENDPOINT`, `QUEUE_CONNECTION=redis` in `.env` are enough. No `filesystems.rs` / `queue.rs` needed.
- **Severity:** good

### `timestamps()` is `timestamp` without time zone on PostgreSQL
- **Area:** schema
- **What happened:** spec asked for `timestamptz`; `table.timestamps()` / `table.timestamp()` create `timestamp(6) without time zone`. Docs say Laravel always writes UTC, so values are correct, but raw SQL readers must know it is UTC.
- **Severity:** fine

### Schema builder covers uuid, jsonb, CHECK
- **Area:** schema
- **What happened:** `table.uuid("id").primary()`, `table.jsonb(..).default("[]")`, `table.check(name, col("status").is_in([..]))` all work; no raw SQL needed. `Uuid` keys get UUIDv7 on `create!` automatically.
- **Severity:** good

### `update!` mutates in place and returns `()`
- **Area:** models
- **What happened:** `update!(job { .. }).await?` needs `let mut job` and returns nothing; easy to trip on when coming from builders that return the model.
- **Severity:** fine

### Not the framework: truncated JPEGs decode "fine"
- **Area:** imaging (`image` 0.25 / `zune-jpeg`)
- **What happened:** a JPEG cut to its first 2 KB decodes without error; missing scan data comes back gray. We would have shipped gray thumbnails as `done`.
- **Workaround:** `decode_oriented` walks the JPEG marker structure from SOI and requires the main image's EOI. (A first version scanned backwards for FFD9-after-last-FFDA; review caught that it rejects Pixel Motion Photos and Samsung files, which append data after EOI.)
- **Severity:** annoying

### Handler errors explain themselves
- **Area:** routing
- **What happened:** putting `Section<T>` after `Valid<T>` fails with "this function can't handle requests", and the note says the body extractor must be last and suggests `#[laravel::routing::debug_handler]`. Clear.
- **Severity:** good

### `Uuid::now_v7()` is not available; use `laravel::str::uuid7()`
- **Area:** strings
- **What happened:** `laravel::str::Uuid` is the `uuid` crate type without the `v7` feature. `laravel::str::uuid7()` is the helper.
- **Severity:** fine

### Validation fits an API well
- **Area:** validation
- **What happened:** `mimes("jpg", "png", "webp")` checks file bytes (the `image` rule would also allow GIF/BMP). `invalid!(image => msg)` from handler code gives the same `422` JSON as rule failures. Oversized bodies get `413` before routing.
- **Severity:** good

### Enqueue failure after commit is testable
- **Area:** queue, testing
- **What happened:** `db::transaction` returns the push error after commit (row stays). A test app with `QUEUE_CONNECTION=redis` + `REDIS_URL=redis://127.0.0.1:1` (`#[laravel::test(app = ..)]`) reproduces it in ~1 s, no containers needed.
- **Severity:** good

### Job testing is good, but the `failed` hook needs an `Attempt`
- **Area:** queue, testing
- **What happened:** `app.job(job).attempt(2).await.assert_succeeded()` / `assert_failed()` runs one attempt through the real pipeline. Test attempts never call `failed`, and calling `failed` by hand needs an `&Attempt` that tests can't build.
- **Workaround:** hook logic lives in `ProcessImage::record_failure(job_id)`; the hook calls it, tests call it.
- **Severity:** annoying

### `attempt.fail(..)` for permanent errors
- **Area:** queue
- **What happened:** bad input should not retry. `attempt.fail(err)` + `Ok(())` fails the job at once and still lands it in `failed_jobs` and the `failed` hook. We set the specific safe message first; the hook keeps it.
- **Severity:** good

### Storage infers Content-Type from the key
- **Area:** storage
- **What happened:** `storage::put("jobs/../medium.webp", bytes)` stores `Content-Type: image/webp` in MinIO; no option needed (and there is none on `put`).
- **Severity:** good

### Model binding by UUID gives 404s for free
- **Area:** routing, models
- **What happened:** `route.get("/v1/jobs/{image_job}", jobs::show)` with `show(image_job: ImageJob)` loads by UUID; unknown or malformed ids return `404`. The parameter name must be the snake-case model name (`{image_job}`, not `{id}`).
- **Severity:** good

### `temporary_url` works against MinIO and under `storage::fake`
- **Area:** storage
- **What happened:** presigned S3 URLs (`X-Amz-*`) download fine from MinIO; the fake disk returns a signed local URL, so tests need no S3.
- **Severity:** good

### `assert_failed_with::<E>()` tells failure paths apart
- **Area:** queue, testing
- **What happened:** `assert_failed()` passes for both `attempt.fail(..)` and a returned `Err`. Passing the typed error to `attempt.fail(laravel::Error::from(err))` lets a test assert the permanent branch ran with `assert_failed_with::<ImagingError>()`. There is no public assertion for "settled vs will retry" itself.
- **Severity:** fine

### Validation rule arguments must be literals
- **Area:** validation
- **What happened:** `max_kilobytes(MAX_KILOBYTES)` does not compile ("expected `max_kilobytes(10)`"). We keep `16384` and add `const _: () = assert!(MAX_KILOBYTES == 16384);`. Limits are therefore constants, not env config.
- **Severity:** annoying

## M2

### An API-only app needs only the binary
- **Area:** deployment
- **What happened:** `deployment.md` says to put `public/`, `resources/views/` and `storage/` next to the binary. The API-only app needs none of them: migrations are built in, logs go to stderr, files go to S3. The image holds only the binary and `resources/watermark/` (our own file). It runs as uid 65532 with `--read-only` and a tmpfs `/tmp` (for the framework's temp upload file): `/up` → 200, upload → 202, worker finishes the job.
- **Severity:** good

### Release image is small and builds without extra packages
- **Area:** deployment, tooling
- **What happened:** `rust:1.100-slim-trixie` builds the release binary as is (gcc is enough for `libwebp-sys`, `aws-lc-sys`, `mimalloc`; no cmake, no openssl). On `distroless/cc-debian13:nonroot` the image is 96 MB. A clean build takes about 2 min on a 20-thread laptop. No shell in the image, so health checks come from outside (Caddy on `/up`).
- **Severity:** good

### A second S3 disk gives presigned URLs a public host
- **Area:** storage, configuration
- **What happened:** in the stack the app reaches MinIO as `http://minio:9000`, but clients need `http://127.0.0.1:9000`, and the `s3` disk has no "public endpoint" setting (`AWS_URL` only changes `url()`, not `temporary_url`). The documented way to add a disk (`src/config/filesystems.rs`, `Filesystems::from_env` + `add_disk`) plus `S3Disk::from_env(env).endpoint(..)` gives an `s3_public` disk in four lines. `Section<Filesystems>` in the handler tells whether it is registered. Signing is local: with `AWS_PUBLIC_ENDPOINT=http://unreachable.invalid:9000` `GET` still returns URLs, and with `127.0.0.1:9000` while `AWS_ENDPOINT` is unreachable every URL downloads `200`. `storage::fake` works per disk name, and the fake URL carries the disk name (`/s3_public/<key>`), so the test can tell which disk signed.
- **Severity:** good

### No `*_FILE` env convention; secrets arrive as env
- **Area:** configuration, deployment
- **What happened:** the docs name no way to read a setting from a file (`APP_KEY_FILE`, `DATABASE_URL_FILE`), so mounted secrets are not an option for the app. Podman secrets with `type=env` set `APP_KEY`, `DATABASE_URL`, `AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` directly; only Postgres reads its password from a file (`POSTGRES_PASSWORD_FILE`). The key comes from the documented `key:generate --show`, run in the image (no `.env` needed), and goes to `podman secret create` over stdin.
- **Severity:** fine

### `migrate --force` fits a oneshot unit
- **Area:** database, deployment
- **What happened:** with `APP_ENV=production`, `migrate` asks for confirmation; `--force` skips it. As a Quadlet oneshot (`Type=oneshot`, `RemainAfterExit=yes`) that API and workers `Require`, it runs once per stack start: the first run applies 4 migrations, later runs print "No pending migrations found." and exit 0. Starting extra replicas does not run it again.
- **Severity:** good

### Trusted hosts skip `/up`
- **Area:** routing, deployment
- **What happened:** in production every route answers `400` unless `Host` matches `APP_URL`, but `/up` answers `200` for any host. Health checks by container name (`http://api:8000/up`) therefore work without setting `Host`; real requests through the network need `Host: 127.0.0.1:8080` until the proxy passes it on.
- **Severity:** good

### `queue:work` in a container: defaults are enough
- **Area:** queue, deployment
- **What happened:** with only `QUEUE_CONNECTION=redis` and `REDIS_URL` the worker logs "Processing jobs from `redis:default`" and picks up the API's jobs; no `REDIS_QUEUE*` settings needed. On `SIGTERM` an idle worker exits in under a second, so `StopTimeout=300` costs nothing on a normal stop. Stopping two workers while six jobs waited left them `queued`; after restart all six finished on attempt 1.
- **Severity:** good
