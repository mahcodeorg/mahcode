# Build stage using official Rust on Alpine for static musl compilation
FROM rust:alpine AS builder

RUN apk add --no-cache musl-dev gcc make perl

WORKDIR /workspace

# Copy dependency manifests, project code, and embedded assets
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY frontend/dist ./frontend/dist

# Build optimized release binary
RUN cargo build --release --bin mahcode

# Strip binary to keep it as minimal as possible
RUN strip /workspace/target/release/mahcode

# Final minimal runtime image
FROM alpine:3.20

# Install required tools (git, bash, curl, ca-certificates) and clean cache
RUN apk add --no-cache \
    git \
    bash \
    curl \
    ca-certificates \
    openssh-client \
    tzdata \
    && rm -rf /var/cache/apk/* /tmp/*

# Create mahcode system group and user
RUN addgroup -g 1000 mahcode && \
    adduser -u 1000 -G mahcode -s /bin/bash -D mahcode

# Create default directories
RUN mkdir -p /data /workspace /home/mahcode/.config/mahcode /home/mahcode/.local/share/mahcode && \
    chown -R mahcode:mahcode /data /workspace /home/mahcode

# Copy minimal compiled binary
COPY --from=builder /workspace/target/release/mahcode /usr/local/bin/mahcode
RUN chmod +x /usr/local/bin/mahcode

ENV MAHCODE_DATA_DIR=/data \
    HOME=/home/mahcode \
    PATH="/usr/local/bin:/usr/bin:/bin"

USER mahcode
WORKDIR /workspace

EXPOSE 4040

ENTRYPOINT ["mahcode"]
CMD ["serve", "--host", "0.0.0.0", "--port", "4040"]
