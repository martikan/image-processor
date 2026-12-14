use app::models::{ImageJob, ImageJobStatus, Output};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::testing::prelude::*;

async fn queued_job() -> laravel::Result<ImageJob> {
    create!(ImageJob {
        status: ImageJobStatus::Queued,
        original_key: "originals/x.jpg",
        original_content_type: "image/jpeg",
        original_size_bytes: 1234_i64,
        content_sha256: vec![7_u8; 32],
    })
    .await
}

#[laravel::test]
async fn image_job_round_trip(app: Application) -> laravel::Result<()> {
    let job = queued_job().await?;
    assert_eq!(job.id.get_version_num(), 7);

    let found = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(found.status, ImageJobStatus::Queued);
    assert_eq!(found.attempts, 0);
    assert!(found.outputs.0.is_empty());
    assert_eq!(found.content_sha256, vec![7_u8; 32]);
    assert!(found.width.is_none() && found.error.is_none() && found.finished_at.is_none());

    app.assert_database_has(
        "image_jobs",
        json!({ "id": job.id.to_string(), "status": "queued", "attempts": 0 }),
    )
    .await;
    Ok(())
}

#[laravel::test]
async fn outputs_are_stored_as_json(_app: Application) -> laravel::Result<()> {
    let mut job = queued_job().await?;
    let outputs = Json(vec![Output {
        preset: "thumb".into(),
        key: "jobs/x/thumb.webp".into(),
        width: 150,
        height: 100,
        size_bytes: 999,
    }]);
    update!(job {
        status: ImageJobStatus::Done,
        outputs
    })
    .await?;

    let found = ImageJob::find_or_fail(job.id).await?;
    assert_eq!(found.status, ImageJobStatus::Done);
    assert_eq!(found.outputs.0[0].key, "jobs/x/thumb.webp");
    Ok(())
}

#[laravel::test]
async fn image_job_rejects_bad_status(_app: Application) -> laravel::Result<()> {
    let job = queued_job().await?;
    let id = job.id;
    let result = db::query!("UPDATE image_jobs SET status = 'nope' WHERE id = {id}")
        .update()
        .await;
    assert!(result.is_err(), "CHECK constraint must reject unknown status");
    Ok(())
}
