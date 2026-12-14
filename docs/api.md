# API reference

Base path: `/api/v1`. All responses are JSON. No authentication yet (milestone M4).

## `POST /api/v1/images`

Upload an image for processing. `multipart/form-data` with one field:

| Field | Rules |
|---|---|
| `image` | required; JPEG, PNG or WebP (checked from file bytes, not the name); at most 16 MB; at most 40 megapixels |

```sh
curl -s -F image=@photo.jpg http://127.0.0.1:8000/api/v1/images
```

**`202 Accepted`**, header `Location: /api/v1/jobs/{job_id}`:

```json
{
  "job_id": "01a2744b-376c-7f54-8a2e-a401647bf331",
  "status": "queued",
  "status_url": "http://127.0.0.1:8000/api/v1/jobs/01a2744b-376c-7f54-8a2e-a401647bf331"
}
```

| Status | When | Body |
|---|---|---|
| `202` | accepted and queued | above |
| `413` | request body over 16 MB | framework default |
| `422` | missing file, wrong type (GIF, BMP, ...), over 40 MP, unreadable header | `{"message": "...", "errors": {"image": ["..."]}}` |
| `503` | job saved but the queue was unreachable; the job is marked `failed` | `{"message": "could not enqueue job"}` |

A file whose header is valid but whose body is corrupt (e.g. truncated) is accepted with `202`
and ends as `failed` (see below).

## `GET /api/v1/jobs/{job_id}`

```sh
curl -s http://127.0.0.1:8000/api/v1/jobs/01a2744b-376c-7f54-8a2e-a401647bf331
```

**`200 OK`**:

```json
{
  "job_id": "01a2744b-376c-7f54-8a2e-a401647bf331",
  "status": "done",
  "created_at": "2026-12-14T11:30:27.147796Z",
  "updated_at": "2026-12-14T11:30:30.355009Z",
  "error": null,
  "outputs": [
    { "preset": "thumb",  "width": 150,  "height": 100,  "size_bytes": 270,   "url": "https://..." },
    { "preset": "medium", "width": 800,  "height": 533,  "size_bytes": 4470,  "url": "https://..." },
    { "preset": "large",  "width": 1600, "height": 1067, "size_bytes": 12470, "url": "https://..." }
  ]
}
```

| Status | When |
|---|---|
| `200` | job exists |
| `404` | unknown id, or not a UUID |

### Job states

```
queued → processing → done
                    ↘ failed
```

| State | Meaning | `outputs` | `error` |
|---|---|---|---|
| `queued` | waiting for a worker | `[]` | `null` |
| `processing` | a worker has it (also between retries) | `[]` | `null` |
| `done` | all presets stored | 3 entries | `null` |
| `failed` | gave up | `[]` | safe message |

Error messages: `"unsupported or corrupt image"`, `"image exceeds 40 megapixels"` (bad input:
fails at once, no retry), `"processing failed"` (after 3 tries), `"could not enqueue job"`.

### Outputs

- Presets: `thumb` 150 px, `medium` 800 px, `large` 1600 px on the longest edge, aspect kept,
  never upscaled. `medium` and `large` carry a watermark bottom-right.
- WebP, EXIF orientation applied, all metadata stripped.
- `url` is a presigned link valid for 15 minutes (`IMAGING_URL_TTL`), new on every `GET`.
  Poll again for a fresh one. It points at `AWS_PUBLIC_ENDPOINT` when set (the container stack
  sets `http://127.0.0.1:9000`), else at `AWS_ENDPOINT`.
