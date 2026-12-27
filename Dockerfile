# "frontend" adalah repo itenary-system-fe, diatur lewat additional_contexts di compose.yaml.
FROM node:22-slim AS tampilan
WORKDIR /app
COPY --from=frontend package.json package-lock.json ./
RUN npm ci
COPY --from=frontend index.html vite.config.js ./
COPY --from=frontend public ./public
COPY --from=frontend src ./src
RUN npm run build

FROM rust:1-slim-bookworm AS server
RUN apt-get update && apt-get install -y --no-install-recommends build-essential cmake pkg-config && rm -rf /var/lib/apt/lists/*
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY data ./data
COPY src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/* \
    && useradd --system aplikasi && install -d -o aplikasi /data
COPY --from=server /app/target/release/itenary-ai /usr/local/bin/itenary-ai
COPY --from=tampilan /app/dist /srv/dist
ENV DIST_DIR=/srv/dist BERKAS_KUOTA=/data/kuota.json DATA_DIR=/data/pribadi HOST_DENGAR=0.0.0.0 PORT=8080
USER aplikasi
EXPOSE 8080
CMD ["itenary-ai"]
