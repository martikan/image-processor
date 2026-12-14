use laravel::http::UploadedFile;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::invalid;
use laravel::{db, storage};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::imaging::{self, MAX_KILOBYTES, MAX_MEGAPIXELS, Probe};
use crate::jobs::ProcessImage;
use crate::models::{ImageJob, ImageJobStatus};

const ENQUEUE_FAILED: &str = "could not enqueue job";

// `max_kilobytes(..)` takes a literal; keep it in step with the constant.
const _: () = assert!(MAX_KILOBYTES == 16384);

#[laravel::input]
#[validate(anyone)]
pub struct UploadImage {
    #[validate(required, mimes("jpg", "png", "webp"), max_kilobytes(16384))]
    image: UploadedFile,
}

pub async fn store(Valid(form): Valid<UploadImage>) -> laravel::Result<Response> {
    let bytes = form.image.bytes().await?.to_vec();
    let probed = probe(&bytes, MAX_MEGAPIXELS).await?;

    let id = laravel::str::uuid7();
    let key = format!("originals/{id}.{}", probed.format.extension());
    storage::put(&key, bytes.as_slice()).await?;

    let queued = db::transaction(async |_tx| {
        create!(ImageJob {
            id,
            status: ImageJobStatus::Queued,
            original_key: &key,
            original_content_type: probed.format.mime(),
            original_size_bytes: bytes.len() as i64,
            content_sha256: Sha256::digest(&bytes).to_vec(),
        })
        .await?;
        ProcessImage { job_id: id }.dispatch().await?;
        Ok(())
    })
    .await;

    if let Err(error) = queued {
        // The row is committed before the push; if it exists, only the push failed.
        let Some(mut job) = ImageJob::find(id).await? else {
            return Err(error);
        };
        tracing::error!(%id, %error, "enqueue failed after commit");
        update!(job {
            status: ImageJobStatus::Failed,
            error: ENQUEUE_FAILED,
            finished_at: laravel::now(),
        })
        .await?;
        return Ok(Json(json!({ "message": ENQUEUE_FAILED })).with_status(StatusCode::SERVICE_UNAVAILABLE));
    }

    let path = format!("/api/v1/jobs/{id}");
    let status_url = format!("{}{path}", laravel::config().app.url.trim_end_matches('/'));
    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "job_id": id, "status": "queued", "status_url": status_url })),
    )
        .into_response()
        .with_header("location", path))
}

async fn probe(bytes: &[u8], max_megapixels: u32) -> laravel::Result<Probe> {
    let owned = bytes.to_vec();
    let probed = tokio::task::spawn_blocking(move || imaging::probe(&owned, max_megapixels))
        .await
        .map_err(|e| laravel::Error::msg(e.to_string()))?;
    match probed {
        Ok(p) => Ok(p),
        Err(e) => invalid!(image => e.safe_message()),
    }
}
