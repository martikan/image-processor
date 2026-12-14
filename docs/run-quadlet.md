# Run the stack with Podman Quadlet

The units in `deploy/quadlet/` run the whole stack under `systemd --user` on one Podman network
`imgproc` (`10.89.20.0/24`). The API and worker use the same image (`localhost/image-processor:dev`),
read-only, uid 65532, with a tmpfs `/tmp`.

| Unit | Container / DNS name | Notes |
|---|---|---|
| `imgproc-postgres` | `postgres` | volume `imgproc-stack-pg`, ready when `pg_isready` passes |
| `imgproc-redis` | `redis` | volume `imgproc-stack-redis`, `--appendonly yes` |
| `imgproc-minio` | `minio` | volume `imgproc-stack-minio`, S3 on `127.0.0.1:9000` |
| `imgproc-bucket` | `imgproc-bucket` | oneshot: creates the private bucket `images` |
| `imgproc-migrate` | `imgproc-migrate` | oneshot: `migrate --force` on every start |
| `imgproc-api@N` | `imgproc-api-N`, alias `api` | `serve` on port 8000, not published |
| `imgproc-worker@N` | `imgproc-worker-N` | `queue:work --concurrency=2` |

Non-secret settings come from `deploy/stack.env`; secrets come from Podman
(`scripts/stack-secrets.sh`, see `.env.example`). The API is not published on the host yet; the
proxy on `127.0.0.1:8080` comes with the Caddy unit.

## Prerequisites

- Podman 6 with Quadlet, systemd user session.
- `loginctl enable-linger $USER`, so the units keep running after you log out.
- The dev stack must be down (`scripts/dev-stack.sh down`): both publish `127.0.0.1:9000`.

## Start

```sh
scripts/quadlet.sh install   # link deploy/ to ~/.config/containers/systemd/imgproc, daemon-reload
scripts/quadlet.sh up 2 2    # 2 API replicas, 2 workers (build image, pull images, create secrets)
scripts/quadlet.sh status
```

`up` runs `install` when the link is missing, and it is safe to run again. It builds the image
only when it is missing: after a code change run `podman build -t localhost/image-processor:dev .`
and restart the API and worker units.

Try it from a throwaway container on the network (the API is not on the host yet):

```sh
podman run --rm --network imgproc -v ./tests/fixtures:/f:ro,Z registry.fedoraproject.org/fedora:45 \
  curl -sS -H 'Host: 127.0.0.1:8080' -F image=@/f/small.png http://api:8000/api/v1/images
```

`Host` must match `APP_URL`: in production the framework answers other hosts with `400`.
Output URLs point to `http://127.0.0.1:9000` and download from the host.

## Scale

```sh
systemctl --user start imgproc-api@3       # one more API replica (joins the `api` alias)
systemctl --user stop imgproc-worker@2     # one worker less
```

## Logs

```sh
scripts/quadlet.sh logs                    # every unit
journalctl --user -u imgproc-worker@1      # one unit
```

## Stop and reset

```sh
scripts/quadlet.sh down     # stop every unit; volumes, data and secrets stay
scripts/quadlet.sh reset    # down + delete the data volumes
```

A worker gets `SIGTERM` and up to 300 s (`StopTimeout`) to finish its jobs; an API replica gets 30 s.
Units do not start at boot: run `up` again after a reboot.
