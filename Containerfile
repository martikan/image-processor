# One image, two commands: `serve` (API, default) and `queue:work` (worker).
#   podman build -t localhost/image-processor:dev .
#   podman run localhost/image-processor:dev                          # API on :8000
#   podman run localhost/image-processor:dev queue:work --concurrency=2

FROM docker.io/library/rust:1.100-slim-trixie AS build
WORKDIR /src
COPY . .
# target/ lives in a cache mount, so the binary must be copied out in the same step.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked \
    && cp target/release/image-processor /image-processor

FROM gcr.io/distroless/cc-debian13:nonroot
WORKDIR /app
COPY --from=build /image-processor /app/image-processor
COPY resources/watermark/ /app/resources/watermark/
ENV SERVER_HOST=0.0.0.0 \
    SERVER_PORT=8000
EXPOSE 8000
USER 65532
ENTRYPOINT ["/app/image-processor"]
CMD ["serve"]
