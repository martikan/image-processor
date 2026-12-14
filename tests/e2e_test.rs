//! Runs against a live API + worker + dev stack. Use `scripts/e2e.sh`.

use std::time::{Duration, Instant};

use reqwest::multipart::{Form, Part};
use serde_json::Value;

fn base() -> String {
    std::env::var("APP_URL").unwrap_or_else(|_| "http://127.0.0.1:8000".into())
}

async fn upload(fixture: &str) -> (reqwest::StatusCode, Value, Duration) {
    let bytes = std::fs::read(format!("tests/fixtures/{fixture}")).unwrap();
    let form = Form::new().part("image", Part::bytes(bytes).file_name(fixture.to_owned()));
    let started = Instant::now();
    let response = reqwest::Client::new()
        .post(format!("{}/api/v1/images", base()))
        .multipart(form)
        .send()
        .await
        .unwrap();
    let elapsed = started.elapsed();
    (response.status(), response.json().await.unwrap(), elapsed)
}

async fn wait_until_finished(job_id: &str) -> Value {
    let deadline = Instant::now() + Duration::from_secs(30);
    loop {
        let job: Value = reqwest::get(format!("{}/api/v1/jobs/{job_id}", base()))
            .await
            .unwrap()
            .json()
            .await
            .unwrap();
        if matches!(job["status"].as_str(), Some("done" | "failed")) {
            return job;
        }
        assert!(Instant::now() < deadline, "job {job_id} stuck: {job}");
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
}

#[tokio::test]
#[ignore = "needs dev stack: scripts/e2e.sh"]
async fn upload_to_done() {
    let (status, body, elapsed) = upload("landscape.jpg").await;
    assert_eq!(status, 202, "{body}");
    assert!(elapsed < Duration::from_secs(1), "202 took {elapsed:?}");

    let job = wait_until_finished(body["job_id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "done", "{job}");

    let outputs = job["outputs"].as_array().unwrap();
    assert_eq!(outputs.len(), 3);
    for output in outputs {
        let response = reqwest::get(output["url"].as_str().unwrap()).await.unwrap();
        assert_eq!(response.status(), 200);
        assert_eq!(response.headers()["content-type"], "image/webp");
        let img = image::load_from_memory(&response.bytes().await.unwrap()).unwrap();
        assert_eq!(
            (u64::from(img.width()), u64::from(img.height())),
            (output["width"].as_u64().unwrap(), output["height"].as_u64().unwrap())
        );
    }
}

#[tokio::test]
#[ignore = "needs dev stack: scripts/e2e.sh"]
async fn corrupt_upload_ends_failed() {
    // Header is valid, so the API accepts it; the worker finds the truncated scan.
    let (status, body, _) = upload("truncated.jpg").await;
    assert_eq!(status, 202, "{body}");

    let job = wait_until_finished(body["job_id"].as_str().unwrap()).await;
    assert_eq!(job["status"], "failed");
    assert_eq!(job["error"], "unsupported or corrupt image");
    assert_eq!(job["outputs"].as_array().unwrap().len(), 0);
}
