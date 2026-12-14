use laravel::queue::{Queueable, job};
use laravel::str::Uuid;

#[derive(Queueable)]
pub struct ProcessImage {
    pub job_id: Uuid,
}

#[job]
impl ProcessImage {
    async fn handle(self) -> laravel::Result<()> {
        Ok(())
    }
}
