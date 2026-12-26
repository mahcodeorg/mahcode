# Web UI build stage: produces frontend/dist, which the daemon embeds
FROM node:22-alpine AS frontend

WORKDIR /frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend ./
# The list of 3D characters (the models themselves are downloaded on demand).
COPY assets/avatars-3d/catalog.json /assets/avatars-3d/catalog.json
RUN npm run build

# Build stage using official Rust on Debian Bookworm for glibc compatibility with DonSeTch
FROM rust:1-bookworm AS builder

RUN apt-get update && apt-get install -y --no-install-recommends \
    cmake \
    g++ \
    pkg-config \
    libssl-dev \
    ca-certificates \
    && rm -rf /var/lib/apt/lists/*

WORKDIR /workspace

# Copy dependency manifests, project code, and the Web UI bundle to embed
COPY Cargo.toml Cargo.lock ./
# Build flags for the speech engine.
COPY .cargo ./.cargo
COPY crates ./crates
COPY assets/avatars-3d/catalog.json ./assets/avatars-3d/catalog.json
COPY --from=frontend /frontend/dist ./frontend/dist

# Build optimized release binary
RUN cargo build --release --bin mahcode

# Strip binary to keep it as minimal as possible
RUN strip /workspace/target/release/mahcode

# Final minimal runtime image (glibc-based so DonSeTch and ONNX Runtime load cleanly)
FROM debian:bookworm-slim

# Install required tools and shared libraries for DonSeTch
RUN apt-get update && apt-get install -y --no-install-recommends \
    git \
    bash \
    curl \
    ca-certificates \
    openssh-client \
    tzdata \
    libstdc++6 \
    libgcc-s1 \
    && rm -rf /var/lib/apt/lists/* /tmp/*

# Create mahcode system group and user (UID/GID 1000)
RUN groupadd -g 1000 mahcode && \
    useradd -u 1000 -g mahcode -m -d /home/mahcode -s /bin/bash mahcode

# Create default directories and pre-install pinned DonSeTch v4.10.3
RUN set -eux; \
    mkdir -p \
        /data/web-provider/providers/donsetch/4.10.3 \
        /workspace \
        /home/mahcode/.config/mahcode \
        /home/mahcode/.local/share/mahcode/web-provider/providers/donsetch/4.10.3; \
    arch="$(uname -m)"; \
    case "$arch" in \
        aarch64|arm64) \
            asset="donsetch-linux-arm64.tar.gz"; \
            digest="6c5ae05709d4b08930629fd2aa3bb5f345c2ed3d2709ba92c212718c28913ce8"; \
            ;; \
        x86_64|amd64) \
            asset="donsetch-linux-x64.tar.gz"; \
            digest="400d56b2cb252587634c782923cfd3c4910024fdbf85189c42f97611e98be395"; \
            ;; \
        *) \
            echo "Unsupported architecture: $arch" >&2; \
            exit 1; \
            ;; \
    esac; \
    curl -fsSL "https://github.com/dondai44423/donsetch/releases/download/v4.10.3/${asset}" -o /tmp/donsetch.tar.gz; \
    echo "${digest}  /tmp/donsetch.tar.gz" | sha256sum -c -; \
    tar -xzf /tmp/donsetch.tar.gz -C /home/mahcode/.local/share/mahcode/web-provider/providers/donsetch/4.10.3; \
    chmod 0755 /home/mahcode/.local/share/mahcode/web-provider/providers/donsetch/4.10.3/donsetch; \
    cp -a /home/mahcode/.local/share/mahcode/web-provider/providers/donsetch/4.10.3/. /data/web-provider/providers/donsetch/4.10.3/; \
    rm -f /tmp/donsetch.tar.gz; \
    chown -R mahcode:mahcode /data /workspace /home/mahcode

# Copy minimal compiled binary
COPY --from=builder /workspace/target/release/mahcode /usr/local/bin/mahcode
RUN chmod +x /usr/local/bin/mahcode

ENV MAHCODE_DATA_DIR=/data \
    MAHCODE_INSTALL_KIND=container \
    HOME=/home/mahcode \
    PATH="/usr/local/bin:/usr/bin:/bin"

# Default: run as uid 1000 (secrets via env or *_FILE). The Helm chart's
# secretsAsFiles mode overrides this with runAsUser: 0 plus
# MAHCODE_RUN_AS=1000:1000: the daemon reads root-only secret files, then
# drops to 1000:1000 before serving. Locally:
#   docker run --user 0 --cap-drop ALL --cap-add SETUID --cap-add SETGID \
#     -e MAHCODE_RUN_AS=1000:1000 -e MAHCODE_API_TOKEN_FILE=/run/secrets/t \
#     -v "$PWD/token:/run/secrets/t:ro" <image>
USER mahcode
WORKDIR /workspace

EXPOSE 4040

ENTRYPOINT ["mahcode"]
CMD ["serve", "--host", "0.0.0.0", "--port", "4040"]
