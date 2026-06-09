# ============ Build Stage ============
FROM rust:1.83-slim-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    pkg-config libssl-dev curl \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

# Copy workspace manifests first (dependency caching)
COPY Cargo.toml Cargo.lock ./
COPY shared/Cargo.toml ./shared/
COPY server/Cargo.toml ./server/

# Create dummy source to cache dependencies
RUN mkdir -p shared/src server/src && \
    echo "fn main() {}" > server/src/main.rs && \
    echo "" > shared/src/lib.rs

RUN cargo build --release --package server 2>/dev/null || true

# Copy actual source
COPY shared/src ./shared/src
COPY server/src ./server/src
COPY server/migrations ./server/migrations

# Force rebuild with real code
RUN touch server/src/main.rs && \
    cargo build --release --package server

# ============ Runtime Stage ============
FROM debian:bookworm-slim

RUN apt-get update && apt-get install -y --no-install-recommends \
    ca-certificates curl \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /app

COPY --from=builder /app/target/release/server /app/server
COPY --from=builder /app/server/migrations /app/migrations

EXPOSE 3000

HEALTHCHECK --interval=30s --timeout=5s --retries=3 \
    CMD curl -f http://localhost:3000/health || exit 1

ENTRYPOINT ["/app/server"]
