use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("image_jobs", |table| {
            table.uuid("id").primary();
            table.string("status").length(16).index();
            table.string("original_key");
            table.string("original_content_type").length(32);
            table.big_integer("original_size_bytes");
            table.binary("content_sha256");
            table.integer("width").nullable();
            table.integer("height").nullable();
            table.jsonb("outputs").default("[]");
            table.integer("attempts").default(0);
            table.text("error").nullable();
            table.timestamps();
            table.timestamp("finished_at").nullable();
            table.check(
                "image_jobs_status_check",
                col("status").is_in(["queued", "processing", "done", "failed"]),
            );
        })
        .await
}
