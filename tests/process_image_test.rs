use app::jobs::ProcessImage;
use app::models::{ImageJob, ImageJobStatus};
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

async fn seed(fixture: Option<&str>) -> laravel::Result<ImageJob> {
    let id = laravel::str::uuid7();
    let key = format!("originals/{id}.jpg");
    if let Some(name) = fixture {
        let bytes = std::fs::read(format!("tests/fixtures/{name}")).unwrap();
        storage::put(&key, bytes.as_slice()).await?;
    }
    create!(ImageJob {
        id,
        status: ImageJobStatus::Queued,
        original_key: &key,
        original_content_type: "image/jpeg",
        original_size_bytes: 1_i64,
        content_sha256: vec![0_u8; 32],
    })
    .await
}

#[laravel::test]
async fn processes_jpeg_to_three_webps(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("s3")?;
    let job = seed(Some("landscape.jpg")).await?;

    app.job(ProcessImage { job_id: job.id }).await.assert_succeeded();

    let job = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(job.status, ImageJobStatus::Done);
    assert_eq!(job.attempts, 1);
    assert_eq!((job.width, job.height), (Some(3000), Some(2000)));
    assert!(job.finished_at.is_some() && job.error.is_none());
    let outputs: Vec<_> = job
        .outputs
        .0
        .iter()
        .map(|o| (o.preset.as_str(), o.width, o.height))
        .collect();
    assert_eq!(
        outputs,
        [("thumb", 150, 100), ("medium", 800, 533), ("large", 1600, 1067)]
    );
    for output in &job.outputs.0 {
        assert_eq!(output.key, format!("jobs/{}/{}.webp", job.id, output.preset));
        assert!(output.size_bytes > 0);
        disk.assert_exists(&output.key).await;
    }
    Ok(())
}

#[laravel::test]
async fn corrupt_image_fails_without_retry(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let job = seed(Some("truncated.jpg")).await?;

    app.job(ProcessImage { job_id: job.id }).await.assert_failed();

    let job = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(job.status, ImageJobStatus::Failed);
    assert_eq!(job.error.as_deref(), Some("unsupported or corrupt image"));
    assert_eq!(job.attempts, 1);
    assert!(job.finished_at.is_some());
    Ok(())
}

#[laravel::test]
async fn rerun_after_partial_upload_overwrites(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let mut job = seed(Some("landscape.jpg")).await?;
    let thumb = format!("jobs/{}/thumb.webp", job.id);
    storage::put(&thumb, "junk").await?;
    update!(job {
        status: ImageJobStatus::Processing,
        attempts: 1
    })
    .await?;

    app.job(ProcessImage { job_id: job.id })
        .attempt(2)
        .await
        .assert_succeeded();

    let job = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(job.status, ImageJobStatus::Done);
    assert_eq!(job.attempts, 2);
    assert_eq!(job.outputs.0.len(), 3);
    assert_eq!(&storage::get(&thumb).await?[..4], b"RIFF");
    Ok(())
}

#[laravel::test]
async fn done_job_is_noop(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("s3")?;
    let mut job = seed(Some("landscape.jpg")).await?;
    update!(job {
        status: ImageJobStatus::Done,
        attempts: 1
    })
    .await?;

    app.job(ProcessImage { job_id: job.id }).await.assert_succeeded();

    assert_eq!(ImageJob::find_or_fail(job.id).await?.attempts, 1);
    disk.assert_missing(&format!("jobs/{}/thumb.webp", job.id)).await;
    Ok(())
}

#[laravel::test]
async fn missing_original_is_retried(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let job = seed(None).await?;

    app.job(ProcessImage { job_id: job.id }).await.assert_failed();

    let job = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(job.status, ImageJobStatus::Processing, "transient: left for retry");
    assert!(job.error.is_none());
    Ok(())
}

#[laravel::test]
async fn failed_hook_sets_safe_message(_app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let job = seed(None).await?;

    ProcessImage::record_failure(job.id).await?;

    let job = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(job.status, ImageJobStatus::Failed);
    assert_eq!(job.error.as_deref(), Some("processing failed"));
    Ok(())
}

#[laravel::test]
async fn failed_hook_keeps_specific_message(_app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let mut job = seed(None).await?;
    update!(job {
        status: ImageJobStatus::Failed,
        error: "unsupported or corrupt image",
    })
    .await?;

    ProcessImage::record_failure(job.id).await?;

    let job = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(job.error.as_deref(), Some("unsupported or corrupt image"));
    Ok(())
}
