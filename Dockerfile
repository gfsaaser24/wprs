# syntax=docker/dockerfile:1
# Multi-stage production container for WPRS (wprs).
# Works directly with:
#   - Vercel Container Runtime (auto-detected via root Dockerfile + vercel.json)
#   - Cloudflare Containers (deploy/cloudflare/wrangler.jsonc)
#   - Fly.io, Railway, Render, and standard Docker (`docker build -t wprs .`)
#
# By default the image compiles `wprs` from the source in this checkout (with
# BuildKit cargo caches), so it always runs this repository's own code,
# including custom Rust plugins and themes.
#
# Optional fast path: `--build-arg WPRS_PREBUILT_VERSION=<version>` installs
# the prebuilt binary from that GitHub Release of WPRS_RELEASE_REPO (default:
# this fork, gfsaaser24/wprs) after checking it against the release's .sha256
# file. If the download or the check fails, the build compiles from source.

FROM rust:1-bookworm AS builder

ARG TARGETARCH
# Empty (default): compile wprs from the source in this checkout.
# Set to a release version (e.g. 1.2.3) to install that GitHub Release's
# prebuilt binary from WPRS_RELEASE_REPO instead.
ARG WPRS_PREBUILT_VERSION=
ARG WPRS_RELEASE_REPO=gfsaaser24/wprs
# 1 always compiles from source, even when WPRS_PREBUILT_VERSION is set.
ARG BUILD_FROM_SOURCE=0

WORKDIR /src

# Copy workspace manifests and source.
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
COPY wp-content ./wp-content
COPY assets ./assets
COPY deploy/entrypoint.sh ./deploy/entrypoint.sh

ENV CARGO_INCREMENTAL=0 \
    CARGO_PROFILE_RELEASE_LTO=thin \
    CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/usr/local/cargo/git \
    --mount=type=cache,target=/src/target \
    set -eu; \
    case "${TARGETARCH:-$(uname -m)}" in \
      amd64|x86_64) rel_arch="x86_64" ;; \
      arm64|aarch64) rel_arch="aarch64" ;; \
      *) rel_arch="" ;; \
    esac; \
    mkdir -p /srv/bin /srv/stage/wp-content; \
    used_prebuilt=0; \
    if [ "${BUILD_FROM_SOURCE}" != "1" ] && [ -n "${WPRS_PREBUILT_VERSION}" ] && [ -n "${rel_arch}" ]; then \
      ver="${WPRS_PREBUILT_VERSION#v}"; \
      url="https://github.com/${WPRS_RELEASE_REPO}/releases/download/v${ver}/wprs-${ver}-linux-${rel_arch}.tar.gz"; \
      echo "Fetching prebuilt wprs ${ver} from ${WPRS_RELEASE_REPO} ..."; \
      if curl -fsSL --retry 2 --max-time 120 "${url}" -o /tmp/wprs-prebuilt.tar.gz \
         && curl -fsSL --retry 2 --max-time 30 "${url}.sha256" -o /tmp/wprs-prebuilt.tar.gz.sha256 \
         && [ "$(awk '{print $1; exit}' /tmp/wprs-prebuilt.tar.gz.sha256)" = "$(sha256sum /tmp/wprs-prebuilt.tar.gz | awk '{print $1}')" ]; then \
        mkdir -p /tmp/wprs-prebuilt \
        && tar -xzf /tmp/wprs-prebuilt.tar.gz --strip-components=1 -C /tmp/wprs-prebuilt \
        && cp /tmp/wprs-prebuilt/bin/wprs /srv/bin/wprs \
        && chmod 0755 /srv/bin/wprs \
        && used_prebuilt=1; \
      fi; \
      rm -rf /tmp/wprs-prebuilt /tmp/wprs-prebuilt.tar.gz /tmp/wprs-prebuilt.tar.gz.sha256; \
      if [ "${used_prebuilt}" != "1" ]; then \
        echo "Prebuilt wprs ${ver} not found in ${WPRS_RELEASE_REPO}, or its SHA-256 did not match; compiling from source." >&2; \
      fi; \
    fi; \
    if [ "${used_prebuilt}" != "1" ]; then \
      cargo build --release --no-default-features --locked -p wprs --bin wprs; \
      cp /src/target/release/wprs /srv/bin/wprs; \
      strip /srv/bin/wprs; \
    fi; \
    cp -R /src/assets/. /srv/stage/; \
    cp -R /src/wp-content/. /srv/stage/wp-content/; \
    find /srv/stage/wp-content \( -name 'Cargo.toml' -o -name 'Cargo.lock' -o -name '*.rs' \) -delete; \
    find /srv/stage/wp-content -type d \( -name 'src' -o -name 'target' -o -name 'tests' -o -name 'uploads' -o -name 'cache' -o -name 'languages' -o -name 'database' \) -prune -exec rm -rf {} +

FROM ubuntu:24.04 AS runtime

ARG TARGETARCH
ARG LITESTREAM_VERSION=0.5.19
ENV DEBIAN_FRONTEND=noninteractive

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && case "${TARGETARCH:-$(uname -m)}" in \
         amd64|x86_64) ls_arch="x86_64" ;; \
         arm64|aarch64) ls_arch="arm64" ;; \
         *) echo "Unsupported arch: ${TARGETARCH:-$(uname -m)}" >&2; exit 1 ;; \
       esac \
    && curl -fsSL "https://github.com/benbjohnson/litestream/releases/download/v${LITESTREAM_VERSION}/litestream-${LITESTREAM_VERSION}-linux-${ls_arch}.tar.gz" \
       | tar -xz -C /usr/local/bin litestream \
    && chmod 0755 /usr/local/bin/litestream \
    && groupadd --system --gid 1001 wprs \
    && useradd --system --uid 1001 --gid wprs --home-dir /srv/wprs --shell /usr/sbin/nologin wprs

WORKDIR /srv/wprs

COPY --from=builder /srv/bin/wprs /usr/local/bin/wprs
COPY --from=builder /src/deploy/entrypoint.sh /usr/local/bin/wprs-entrypoint.sh
COPY --from=builder /srv/stage/ /srv/wprs/

RUN chmod 0755 /usr/local/bin/wprs /usr/local/bin/wprs-entrypoint.sh \
    && mkdir -p /srv/wprs/wp-content/uploads \
             /srv/wprs/wp-content/database \
             /srv/wprs/wp-content/languages \
             /srv/wprs/wp-content/cache \
             /var/log/wprs \
    && chown -R wprs:wprs /srv/wprs/wp-content/uploads \
                          /srv/wprs/wp-content/database \
                          /srv/wprs/wp-content/languages \
                          /srv/wprs/wp-content/cache \
                          /var/log/wprs

USER wprs

EXPOSE 8080

HEALTHCHECK --interval=15s --timeout=3s --start-period=10s --retries=3 \
    CMD curl -fsS http://127.0.0.1:${PORT:-8080}/__wprs/health >/dev/null || exit 1

ENTRYPOINT ["/usr/local/bin/wprs-entrypoint.sh"]
CMD []
