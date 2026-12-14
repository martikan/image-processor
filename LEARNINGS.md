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
