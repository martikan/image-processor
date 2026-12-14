use app::jobs::ProcessImage;
use app::models::{ImageJob, ImageJobStatus};
use laravel::http::client::Attachment;
use laravel::str::Uuid;
use laravel::testing::prelude::*;
use laravel::{queue, storage};
use sha2::{Digest, Sha256};

fn upload(name: &str) -> Attachment {
    Attachment::from_path(format!("tests/fixtures/{name}"))
}

#[laravel::test]
async fn accepts_jpeg_returns_202(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("s3")?;
    let queue = queue::fake();

    let response = app
        .post("/api/v1/images")
        .attach("image", upload("landscape.jpg"))
        .await;

    response.assert_status(202);
    response.assert_json_path("status", "queued");
    let job_id = response.json()["job_id"].as_str().unwrap().to_owned();
    let path = format!("/api/v1/jobs/{job_id}");
    response.assert_header("location", &path);
    assert!(response.json()["status_url"].as_str().unwrap().ends_with(&path));

    disk.assert_exists(&format!("originals/{job_id}.jpg")).await;
    queue.assert_pushed_times::<ProcessImage>(1);
    queue.assert_pushed_where::<ProcessImage>(|job| job.job_id.to_string() == job_id);

    let job = ImageJob::find_or_fail(job_id.parse::<Uuid>().unwrap()).await?;
    assert_eq!(job.status, ImageJobStatus::Queued);
    assert_eq!(job.original_content_type, "image/jpeg");
    assert_eq!(job.original_key, format!("originals/{job_id}.jpg"));
    let fixture = std::fs::read("tests/fixtures/landscape.jpg").unwrap();
    assert_eq!(job.original_size_bytes, fixture.len() as i64);
    assert_eq!(job.content_sha256, Sha256::digest(&fixture).to_vec());
    Ok(())
}

#[laravel::test]
async fn rejects_gif_422(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let queue = queue::fake();

    app.post("/api/v1/images")
        .attach("image", upload("anim.gif"))
        .await
        .assert_unprocessable()
        .assert_invalid(&["image"]);

    queue.assert_nothing_pushed();
    app.assert_database_count("image_jobs", 0).await;
    Ok(())
}

#[laravel::test]
async fn rejects_missing_file_422(app: Application) {
    app.post("/api/v1/images")
        .form([("other", "x")])
        .await
        .assert_unprocessable()
        .assert_invalid(&["image"]);
}

#[laravel::test]
async fn rejects_huge_dimensions_422(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;
    let queue = queue::fake();

    app.post("/api/v1/images")
        .attach("image", upload("huge-header.png"))
        .await
        .assert_unprocessable()
        .assert_json_path("errors.image.0", "image exceeds 40 megapixels");

    queue.assert_nothing_pushed();
    Ok(())
}

#[laravel::test]
async fn rejects_over_16mb_413(app: Application) {
    app.post("/api/v1/images")
        .attach("image", Attachment::from_data(vec![0_u8; 17 * 1024 * 1024], "big.jpg"))
        .await
        .assert_status(413);
}

fn app_with_dead_redis() -> Application {
    app::testing::configure()
        .with_env("QUEUE_CONNECTION", "redis")
        .with_env("REDIS_URL", "redis://127.0.0.1:1")
        .create()
}

#[laravel::test(app = app_with_dead_redis)]
async fn enqueue_failure_marks_failed_503(app: Application) -> laravel::Result<()> {
    storage::fake("s3")?;

    app.post("/api/v1/images")
        .attach("image", upload("landscape.jpg"))
        .await
        .assert_status(503);

    app.assert_database_has(
        "image_jobs",
        json!({ "status": "failed", "error": "could not enqueue job" }),
    )
    .await;
    Ok(())
}
