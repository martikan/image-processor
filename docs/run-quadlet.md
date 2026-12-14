# Run the app with Podman Quadlet

Quadlet runs only the app: the units in `deploy/quadlet/` start migrations, N API replicas and
M workers under `systemd --user`, all from one image (`localhost/image-processor:dev`),
read-only, uid 65532, with a tmpfs `/tmp`. Quadlet is one way to run the app; Kubernetes is
another, with the same image, env and secrets.

Infra is not a unit. Locally the dev stack pod (`scripts/dev-stack.sh stack`) joins the Podman
network `imgproc` (`10.89.20.0/24`) with the names `postgres`, `redis` and `minio`, and the app
reaches it there. Anywhere else, point `deploy/stack.env` and the secrets at managed services.

| Unit | Container / DNS name | Notes |
|---|---|---|
| `imgproc-migrate` | `imgproc-migrate` | oneshot: `migrate --force` on every start |
| `imgproc-api@N` | `imgproc-api-N`, alias `api` | `serve` on port 8000, not published |
| `imgproc-worker@N` | `imgproc-worker-N` | `queue:work --concurrency=2` |

Non-secret settings come from `deploy/stack.env`. Secrets come from Podman
(`scripts/stack-secrets.sh`, see `.env.example`): `APP_KEY` is generated, and `DATABASE_URL`,
`AWS_ACCESS_KEY_ID`, `AWS_SECRET_ACCESS_KEY` are the infra's credentials, which `quadlet.sh up`
takes from the dev stack's `.env`. The API is not published on the host yet; the proxy on
`127.0.0.1:8080` comes with the Caddy unit.

## Prerequisites

- Podman 6 with Quadlet, systemd user session.
- `loginctl enable-linger $USER`, so the units keep running after you log out.
- `.env` for the dev stack (`cp .env.example .env`).
- Host processes from `scripts/dev-stack.sh up` can run next to the units: they share the same
  database and queue.

## Start

```sh
scripts/quadlet.sh up 2 2    # 2 API replicas, 2 workers
scripts/quadlet.sh status
```

`up` links `deploy/` to `~/.config/containers/systemd/imgproc` and reloads systemd, starts the dev
stack, builds the image if it is missing, creates missing secrets, then starts the units. It is
safe to run again. After a code change run `podman build -t localhost/image-processor:dev .` and
restart the API and worker units.

Try it from a throwaway container on the network (the API is not on the host yet):

```sh
podman run --rm --network imgproc -v ./tests/fixtures:/f:ro,Z registry.fedoraproject.org/fedora:45 \
  curl -sS -H 'Host: 127.0.0.1:8080' -F image=@/f/small.png http://api:8000/api/v1/images
```

`Host` must match `APP_URL`: in production the framework answers other hosts with `400`
(`/up` excepted). Output URLs point to `http://127.0.0.1:9000` and download from the host.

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

## Stop

```sh
scripts/quadlet.sh down        # stop every app unit; dev stack and secrets stay
scripts/dev-stack.sh down      # stop the infra too
```

A worker gets `SIGTERM` and up to 300 s (`StopTimeout`) to finish its jobs; an API replica gets 30 s.
Units do not start at boot: run `up` again after a reboot. After changing the infra credentials,
run `scripts/stack-secrets.sh rotate` with them in the environment (it also makes a new `APP_KEY`).
