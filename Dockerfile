# syntax=docker/dockerfile:1
ARG RUNTIME_IMAGE=cgr.dev/chainguard/static:latest
FROM rust:1-alpine AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.lock Cargo.toml ./
COPY crates/ crates/
ENV CARGO_PROFILE_RELEASE_OPT_LEVEL=s \
    CARGO_PROFILE_RELEASE_STRIP=symbols \
    CARGO_PROFILE_RELEASE_LTO=thin
# A native musl target also links the SQLite implementation into the executable.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked --bin honor-push-server && \
    cp target/release/honor-push-server /server && \
    mkdir -p /volumes/data && chmod 0700 /volumes/data

FROM ${RUNTIME_IMAGE}
LABEL org.opencontainers.image.source="https://github.com/cute-rui/honor-push-sdk" \
      org.opencontainers.image.title="honor-push-server"
COPY --from=build --chown=65532:65532 /volumes/ /
COPY --from=build --chmod=0555 /server /honor-push-server
ENV PUSH_BIND=0.0.0.0:8080 PUSH_DB=/data/push.sqlite
USER 65532:65532
EXPOSE 8080
VOLUME ["/data"]
STOPSIGNAL SIGINT
ENTRYPOINT ["/honor-push-server"]
