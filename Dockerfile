# syntax=docker/dockerfile:1
FROM rust:1.100-slim-bookworm AS builder
WORKDIR /app

# Build dependencies first against a dummy crate so this layer is cached
# until Cargo.toml or Cargo.lock change.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src \
    && echo 'fn main() {}' > src/main.rs \
    && touch src/lib.rs \
    && cargo build --release --locked \
    && rm -rf src target/release/team12401* target/release/deps/team12401* \
        target/release/deps/libteam12401* target/release/.fingerprint/team12401*

COPY src ./src
COPY templates ./templates
# COPY keeps the files' original mtimes, which can be older than the dummy
# build; touch them so cargo always rebuilds the real crate (otherwise the
# empty dummy binary gets shipped).
RUN touch src/main.rs src/lib.rs \
    && cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --no-create-home app
WORKDIR /app
COPY --from=builder /app/target/release/team12401 /app/team12401
COPY content ./content
COPY static ./static
USER app
ENV MAIL_MODE=smtp PORT=8080
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s --retries=3 \
    CMD curl -fsS -o /dev/null "http://127.0.0.1:${PORT:-8080}/healthz" || exit 1
CMD ["/app/team12401"]
