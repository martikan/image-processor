use laravel::config::filesystems::{Filesystems, S3Disk};
use laravel::config::{self, Env};

/// The `s3` bucket as clients reach it, for presigned URLs when `AWS_ENDPOINT` is in-network only.
pub const PUBLIC_S3_DISK: &str = "s3_public";

#[config::section]
fn filesystems(env: &Env) -> Filesystems {
    let mut filesystems = Filesystems::from_env(env);

    let public_endpoint = env.get::<String>("AWS_PUBLIC_ENDPOINT");
    if let Some(endpoint) = public_endpoint.filter(|endpoint| !endpoint.is_empty()) {
        filesystems.add_disk(PUBLIC_S3_DISK, S3Disk::from_env(env).endpoint(endpoint));
    }

    filesystems
}
