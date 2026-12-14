use app::models::{ImageJob, ImageJobStatus, Output};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;

async fn seed() -> laravel::Result<ImageJob> {
    create!(ImageJob {
        status: ImageJobStatus::Queued,
        original_key: "originals/x.jpg",
        original_content_type: "image/jpeg",
        original_size_bytes: 1_i64,
        content_sha256: vec![0_u8; 32],
    })
    .await
}

#[laravel::test]
async fn queued_job_has_no_outputs(app: Application) -> laravel::Result<()> {
    let job = seed().await?;

    app.get(format!("/api/v1/jobs/{}", job.id))
        .await
        .assert_ok()
        .assert_json_path("job_id", job.id.to_string())
        .assert_json_path("status", "queued")
        .assert_json_path("error", serde_json::Value::Null)
        .assert_json_count_at("outputs", 0);
    Ok(())
}

#[laravel::test]
async fn done_job_has_presigned_urls(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let mut job = seed().await?;
    let outputs: Vec<Output> = ["thumb", "medium", "large"]
        .into_iter()
        .map(|preset| Output {
            preset: preset.into(),
            key: format!("jobs/{}/{preset}.webp", job.id),
            width: 10,
            height: 10,
            size_bytes: 100,
        })
        .collect();
    for o in &outputs {
        storage::put(&o.key, "x").await?;
    }
    update!(job {
        status: ImageJobStatus::Done,
        outputs: Json(outputs)
    })
    .await?;

    let response = app.get(format!("/api/v1/jobs/{}", job.id)).await;
    response
        .assert_ok()
        .assert_json_path("status", "done")
        .assert_json_count_at("outputs", 3)
        .assert_json_path("outputs.0.preset", "thumb")
        .assert_json_path("outputs.0.width", 10)
        .assert_json_path("outputs.0.size_bytes", 100);
    for output in response.json()["outputs"].as_array().unwrap() {
        let url = output["url"].as_str().unwrap();
        assert!(url.contains(&format!("jobs/{}/", job.id)), "{url}");
        assert!(output.get("key").is_none(), "storage keys stay internal");
    }
    Ok(())
}

#[laravel::test]
async fn failed_job_shows_safe_error(app: Application) -> laravel::Result<()> {
    let mut job = seed().await?;
    update!(job {
        status: ImageJobStatus::Failed,
        error: "unsupported or corrupt image",
    })
    .await?;

    app.get(format!("/api/v1/jobs/{}", job.id))
        .await
        .assert_ok()
        .assert_json_path("status", "failed")
        .assert_json_path("error", "unsupported or corrupt image")
        .assert_json_count_at("outputs", 0);
    Ok(())
}

#[laravel::test]
async fn unknown_id_404(app: Application) {
    app.get(format!("/api/v1/jobs/{}", laravel::str::uuid7()))
        .await
        .assert_status(404);
}

#[laravel::test]
async fn not_a_uuid_404(app: Application) {
    app.get("/api/v1/jobs/abc").await.assert_status(404);
}
