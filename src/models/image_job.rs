use laravel::db::Json;
use laravel::model::model;
use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Enum)]
#[serde(rename_all = "snake_case")]
pub enum ImageJobStatus {
    Queued,
    Processing,
    Done,
    Failed,
}

/// One processed preset stored in object storage.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Output {
    pub preset: String,
    pub key: String,
    pub width: u32,
    pub height: u32,
    pub size_bytes: u64,
}

#[model]
pub struct ImageJob {
    pub id: Uuid,
    pub status: ImageJobStatus,
    pub original_key: String,
    pub original_content_type: String,
    pub original_size_bytes: i64,
    pub content_sha256: Vec<u8>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    #[default]
    pub outputs: Json<Vec<Output>>,
    #[default]
    pub attempts: i32,
    pub error: Option<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
    pub finished_at: Option<Timestamp>,
}
