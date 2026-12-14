use std::sync::OnceLock;

use image::RgbaImage;
use laravel::db::Json;
use laravel::model::update;
use laravel::queue::{Attempt, Queueable, job};
use laravel::storage;
use laravel::str::Uuid;

use crate::config::imaging::Imaging;
use crate::imaging::{self, ImagingError, PRESETS, Rendition};
use crate::models::{ImageJob, ImageJobStatus, Output};

const PROCESSING_FAILED: &str = "processing failed";

#[derive(Queueable)]
pub struct ProcessImage {
    pub job_id: Uuid,
}

#[job(tries = 3, backoff = [10.seconds(), 60.seconds()], timeout = 2.minutes())]
impl ProcessImage {
    async fn handle(self, attempt: &Attempt) -> laravel::Result<()> {
        let mut job = ImageJob::find_or_fail(self.job_id).await?;
        if job.status == ImageJobStatus::Done {
            return Ok(());
        }
        let attempts = job.attempts + 1;
        update!(job {
            status: ImageJobStatus::Processing,
            attempts
        })
        .await?;

        let config = laravel::config();
        let imaging = config.section::<Imaging>();
        let original =
            storage::get_with_limit(&job.original_key, (u64::from(imaging.max_kilobytes) + 1) * 1024).await?;
        let logo = logo(imaging)?;
        let (max_mp, quality) = (imaging.max_megapixels, imaging.webp_quality);

        let rendered = tokio::task::spawn_blocking(move || {
            let img = imaging::decode_oriented(&original, max_mp)?;
            let size = (img.width(), img.height());
            imaging::render(&img, &PRESETS, logo, quality).map(|r| (size, r))
        })
        .await
        .map_err(|e| laravel::Error::msg(e.to_string()))?;

        let ((width, height), renditions) = match rendered {
            Ok(done) => done,
            Err(error) if error.is_permanent() => return fail_permanently(job, &error, attempt).await,
            Err(error) => return Err(laravel::Error::msg(error.to_string())),
        };

        let outputs = upload(job.id, renditions).await?;
        update!(job {
            status: ImageJobStatus::Done,
            width: width as i32,
            height: height as i32,
            outputs: Json(outputs),
            error: None::<String>,
            finished_at: laravel::now(),
        })
        .await?;
        Ok(())
    }

    async fn failed(self, error: &laravel::Error, _attempt: &Attempt) -> laravel::Result<()> {
        tracing::error!(job_id = %self.job_id, %error, "image job failed for good");
        Self::record_failure(self.job_id).await
    }
}

impl ProcessImage {
    /// Mark the job failed with a generic message, keeping a specific one already recorded.
    pub async fn record_failure(job_id: Uuid) -> laravel::Result<()> {
        let Some(mut job) = ImageJob::find(job_id).await? else {
            return Ok(());
        };
        if job.status == ImageJobStatus::Failed && job.error.is_some() {
            return Ok(());
        }
        update!(job {
            status: ImageJobStatus::Failed,
            error: PROCESSING_FAILED,
            finished_at: laravel::now(),
        })
        .await
    }
}

async fn fail_permanently(mut job: ImageJob, error: &ImagingError, attempt: &Attempt) -> laravel::Result<()> {
    tracing::warn!(job_id = %job.id, %error, "image rejected");
    update!(job {
        status: ImageJobStatus::Failed,
        error: error.safe_message(),
        finished_at: laravel::now(),
    })
    .await?;
    attempt.fail(laravel::Error::msg(error.to_string()));
    Ok(())
}

async fn upload(job_id: Uuid, renditions: Vec<Rendition>) -> laravel::Result<Vec<Output>> {
    let mut outputs = Vec::with_capacity(renditions.len());
    for r in renditions {
        let key = format!("jobs/{job_id}/{}.webp", r.preset);
        storage::put(&key, r.webp.as_slice()).await?;
        outputs.push(Output {
            preset: r.preset.to_owned(),
            key,
            width: r.width,
            height: r.height,
            size_bytes: r.webp.len() as u64,
        });
    }
    Ok(outputs)
}

/// Loaded once per worker process.
fn logo(config: &Imaging) -> laravel::Result<&'static RgbaImage> {
    static LOGO: OnceLock<RgbaImage> = OnceLock::new();
    if let Some(logo) = LOGO.get() {
        return Ok(logo);
    }
    let img = image::open(&config.watermark_path)
        .map_err(|e| laravel::Error::msg(format!("watermark {}: {e}", config.watermark_path.display())))?
        .to_rgba8();
    Ok(LOGO.get_or_init(|| img))
}
