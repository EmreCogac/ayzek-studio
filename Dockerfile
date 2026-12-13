# SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
# SPDX-FileCopyrightText: 2026 ayzek-studio contributors
# syntax=docker/dockerfile:1

# ── web ──
FROM node:22-alpine AS web
WORKDIR /web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# ── rust (cargo-chef ile bağımlılık önbelleği) ──
FROM rust:1-bookworm AS chef
RUN cargo install cargo-chef --locked
WORKDIR /app

FROM chef AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

FROM chef AS builder
COPY --from=planner /app/recipe.json recipe.json
RUN cargo chef cook --release --recipe-path recipe.json
COPY . .
RUN cargo build --release -p ayzek-app

# ── çalışma ──
FROM debian:bookworm-slim AS runtime
RUN apt-get update \
 && apt-get install -y --no-install-recommends ffmpeg fonts-dejavu-core ca-certificates curl \
 && apt-get clean \
 && useradd --system --uid 10001 --create-home ayzek
WORKDIR /app
COPY --from=builder /app/target/release/ayzek-app /usr/local/bin/ayzek-app
COPY --from=web /web/dist /app/web/dist
COPY config /app/config
ENV FONT_FILE=/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf WEB_DIR=/app/web/dist CONFIG_DIR=/app/config DATA_DIR=/data BIND=0.0.0.0:8080
RUN mkdir -p /data && chown ayzek:ayzek /data
USER ayzek
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=5s --retries=3 CMD curl -fsS http://127.0.0.1:8080/readyz || exit 1
ENTRYPOINT ["ayzek-app"]
CMD ["--role", "all"]
