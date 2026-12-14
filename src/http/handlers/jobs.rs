use laravel::config::Section;
use laravel::prelude::*;
use laravel::storage;
use serde_json::{Value, json};

use crate::config::imaging::Imaging;
use crate::models::{ImageJob, ImageJobStatus};

pub async fn show(config: Section<Imaging>, image_job: ImageJob) -> laravel::Result<Json<Value>> {
    let mut outputs = Vec::new();
    if image_job.status == ImageJobStatus::Done {
        for output in &image_job.outputs.0 {
            let url = storage::temporary_url(&output.key, config.url_ttl).await?;
            outputs.push(json!({
                "preset": output.preset,
                "width": output.width,
                "height": output.height,
                "size_bytes": output.size_bytes,
                "url": url,
            }));
        }
    }
    let error = (image_job.status == ImageJobStatus::Failed)
        .then_some(image_job.error.as_deref())
        .flatten();

    Ok(Json(json!({
        "job_id": image_job.id,
        "status": image_job.status,
        "created_at": image_job.created_at,
        "updated_at": image_job.updated_at,
        "error": error,
        "outputs": outputs,
    })))
}
