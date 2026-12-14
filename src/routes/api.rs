use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::{images, jobs};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));
    route.post("/v1/images", images::store);
    route.get("/v1/jobs/{image_job}", jobs::show);
}
