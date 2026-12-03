#!/usr/bin/env sh
set -eu

WPRS_BIN="${WPRS_BIN:-/usr/local/bin/wprs}"
WPRS_ROOT="${WPRS_ROOT:-/srv/wprs}"
CONFIG_PATH="${WPRS_CONFIG:-${WPRS_ROOT}/wprs.toml}"
PORT="${PORT:-8080}"
LITESTREAM_BIN="${LITESTREAM_BIN:-/usr/local/bin/litestream}"
LITESTREAM_CONFIG="${WPRS_LITESTREAM_CONFIG:-/tmp/litestream.yml}"

toml_escape() {
  printf '%s' "$1" | sed 's/\\/\\\\/g; s/"/\\"/g'
}

yaml_single_quote() {
  printf "'%s'" "$(printf '%s' "$1" | sed "s/'/''/g")"
}

# Derive site URL from WPRS_SITE_URL or Vercel's automatic deployment URLs.
SITE_URL="${WPRS_SITE_URL:-}"
if [ -z "$SITE_URL" ] && [ -n "${VERCEL_PROJECT_PRODUCTION_URL:-}" ]; then
  SITE_URL="https://${VERCEL_PROJECT_PRODUCTION_URL}"
elif [ -z "$SITE_URL" ] && [ -n "${VERCEL_URL:-}" ]; then
  SITE_URL="https://${VERCEL_URL}"
fi

DB_URL="${WPRS_DATABASE_URL:-${DATABASE_URL:-${POSTGRES_URL:-${POSTGRES_PRISMA_URL:-}}}}"
SQLITE_PATH="${WPRS_SQLITE_PATH:-${WPRS_ROOT}/wp-content/database/site.sqlite}"

# When no wprs.toml is mounted (Cloudflare Containers, Vercel Container Runtime,
# Fly.io, Railway, Render), generate one in /tmp/wprs.toml from env vars.
if [ ! -f "$CONFIG_PATH" ]; then
  CONFIG_PATH="${WPRS_GENERATED_CONFIG:-/tmp/wprs.toml}"
  DB_PREFIX="${WPRS_DB_PREFIX:-wp_}"

  STORAGE_DRIVER="${WPRS_STORAGE_DRIVER:-}"
  if [ -z "$STORAGE_DRIVER" ]; then
    if [ -n "${BLOB_READ_WRITE_TOKEN:-}" ]; then
      STORAGE_DRIVER="vercel_blob"
    elif [ -n "${R2_BUCKET:-${S3_BUCKET:-}}" ]; then
      STORAGE_DRIVER="s3"
    else
      STORAGE_DRIVER="local"
    fi
  fi

  # Multi-replica serverless hosts (such as Vercel Fluid Compute) disable
  # process-local caching by default so concurrent replicas stay consistent.
  if [ -n "${VERCEL:-}" ]; then
    DEFAULT_CACHE="false"
  else
    DEFAULT_CACHE="true"
  fi
  CACHE_SHARED="${WPRS_CACHE_SHARED:-$DEFAULT_CACHE}"
  PAGE_CACHE="${WPRS_PAGE_CACHE:-$DEFAULT_CACHE}"

  # Derive deterministic 64-hex keys from WPRS_SECRET_SEED if set, otherwise
  # fall back to a domain-separated hash of existing persistent platform secrets
  # so sessions survive container restarts with zero extra configuration.
  SEED_SOURCE="${WPRS_SECRET_SEED:-}"
  if [ -z "$SEED_SOURCE" ] && [ -n "${DB_URL}${BLOB_READ_WRITE_TOKEN:-}${R2_SECRET_ACCESS_KEY:-}" ]; then
    SEED_SOURCE="wprs-auto-seed:${DB_URL}:${BLOB_READ_WRITE_TOKEN:-}:${R2_SECRET_ACCESS_KEY:-}"
  fi

  gen_key() {
    label="$1"
    if [ -n "$SEED_SOURCE" ]; then
      if command -v sha256sum >/dev/null 2>&1; then
        printf '%s:%s' "$SEED_SOURCE" "$label" | sha256sum | cut -d' ' -f1
      else
        printf '%s:%s' "$SEED_SOURCE" "$label" | shasum -a 256 | cut -d' ' -f1
      fi
    else
      od -An -tx1 -N32 /dev/urandom | tr -d ' \n'
    fi
  }

  if [ -z "$SEED_SOURCE" ]; then
    echo "wprs: no persistent secret found; generating ephemeral auth salts (set WPRS_SECRET_SEED to keep sessions across restarts)" >&2
  fi

  {
    echo "[database]"
    if [ -n "$DB_URL" ]; then
      printf 'url = "%s"\n' "$(toml_escape "$DB_URL")"
    else
      echo 'driver = "sqlite"'
      printf 'path = "%s"\n' "$(toml_escape "$SQLITE_PATH")"
    fi
    printf 'prefix = "%s"\n' "$(toml_escape "$DB_PREFIX")"
    printf 'pool_max = %s\n' "${WPRS_DB_POOL_MAX:-16}"
    echo ""
    echo "[storage]"
    printf 'driver = "%s"\n' "$(toml_escape "$STORAGE_DRIVER")"
    echo ""
    echo "[cache]"
    printf 'shared = %s\n' "$CACHE_SHARED"
    printf 'page_cache = %s\n' "$PAGE_CACHE"
    echo ""
    echo "[server]"
    echo "compression = true"
    echo "bundle_admin_scripts = true"
    echo ""
    echo "[mail]"
    echo 'transport = "log"'
    echo 'log_path = "/tmp/wprs-mail.jsonl"'
    echo ""
    echo "[wordpress]"
    case "$SITE_URL" in
      https://*)
        echo "FORCE_SSL_ADMIN = true"
        ;;
      *)
        if [ -n "${VERCEL:-}" ]; then
          echo "FORCE_SSL_ADMIN = true"
        fi
        ;;
    esac
    printf 'AUTH_KEY = "%s"\n' "$(gen_key AUTH_KEY)"
    printf 'SECURE_AUTH_KEY = "%s"\n' "$(gen_key SECURE_AUTH_KEY)"
    printf 'LOGGED_IN_KEY = "%s"\n' "$(gen_key LOGGED_IN_KEY)"
    printf 'NONCE_KEY = "%s"\n' "$(gen_key NONCE_KEY)"
    printf 'AUTH_SALT = "%s"\n' "$(gen_key AUTH_SALT)"
    printf 'SECURE_AUTH_SALT = "%s"\n' "$(gen_key SECURE_AUTH_SALT)"
    printf 'LOGGED_IN_SALT = "%s"\n' "$(gen_key LOGGED_IN_SALT)"
    printf 'NONCE_SALT = "%s"\n' "$(gen_key NONCE_SALT)"
  } > "$CONFIG_PATH"
  chmod 600 "$CONFIG_PATH"
fi

if [ "$#" -gt 0 ]; then
  exec "$WPRS_BIN" "$@"
fi

# Automatic Litestream -> R2 / S3 SQLite replication when running embedded
# SQLite (no DATABASE_URL) with R2 or S3 credentials configured.
USE_LITESTREAM=0
LS_BUCKET="${WPRS_LITESTREAM_BUCKET:-${R2_BUCKET:-${S3_BUCKET:-}}}"
LS_ENDPOINT="${WPRS_LITESTREAM_ENDPOINT:-${R2_ENDPOINT:-${S3_ENDPOINT:-}}}"
LS_REGION="${WPRS_LITESTREAM_REGION:-${R2_REGION:-${S3_REGION:-${AWS_REGION:-auto}}}}"
LS_ACCESS_KEY="${WPRS_LITESTREAM_ACCESS_KEY_ID:-${R2_ACCESS_KEY_ID:-${S3_ACCESS_KEY_ID:-${AWS_ACCESS_KEY_ID:-}}}}"
LS_SECRET_KEY="${WPRS_LITESTREAM_SECRET_ACCESS_KEY:-${R2_SECRET_ACCESS_KEY:-${S3_SECRET_ACCESS_KEY:-${AWS_SECRET_ACCESS_KEY:-}}}}"
LS_PATH="${WPRS_LITESTREAM_PATH:-db/site.sqlite}"
LS_SYNC_INTERVAL="${WPRS_LITESTREAM_SYNC_INTERVAL:-1s}"

if [ -z "$DB_URL" ] \
   && [ "${WPRS_LITESTREAM:-auto}" != "false" ] \
   && [ -n "$LS_BUCKET" ] \
   && [ -n "$LS_ACCESS_KEY" ] \
   && [ -n "$LS_SECRET_KEY" ] \
   && [ -x "$LITESTREAM_BIN" ]; then
  USE_LITESTREAM=1
  mkdir -p "$(dirname "$SQLITE_PATH")"
  {
    echo "dbs:"
    printf "  - path: %s\n" "$(yaml_single_quote "$SQLITE_PATH")"
    echo "    replicas:"
    echo "      - type: s3"
    printf "        bucket: %s\n" "$(yaml_single_quote "$LS_BUCKET")"
    printf "        path: %s\n" "$(yaml_single_quote "$LS_PATH")"
    if [ -n "$LS_ENDPOINT" ]; then
      printf "        endpoint: %s\n" "$(yaml_single_quote "$LS_ENDPOINT")"
    fi
    printf "        region: %s\n" "$(yaml_single_quote "$LS_REGION")"
    printf "        access-key-id: %s\n" "$(yaml_single_quote "$LS_ACCESS_KEY")"
    printf "        secret-access-key: %s\n" "$(yaml_single_quote "$LS_SECRET_KEY")"
    printf "        sync-interval: %s\n" "$(yaml_single_quote "$LS_SYNC_INTERVAL")"
  } > "$LITESTREAM_CONFIG"
  chmod 600 "$LITESTREAM_CONFIG"

  if [ ! -f "$SQLITE_PATH" ]; then
    echo "wprs: restoring SQLite database from s3://${LS_BUCKET}/${LS_PATH} (if replica exists)..." >&2
    "$LITESTREAM_BIN" restore -if-replica-exists -config "$LITESTREAM_CONFIG" "$SQLITE_PATH"
  fi
fi

# Optional zero-click first-boot install when admin credentials are provided.
# If the database is already installed (or restored from R2), `wprs install`
# safely refuses without modifying data, and we continue straight into `serve`.
if [ -n "${WPRS_ADMIN_EMAIL:-}" ] && [ -n "${WPRS_ADMIN_PASSWORD:-}" ] && [ -n "$SITE_URL" ]; then
  if printf '%s\n' "$WPRS_ADMIN_PASSWORD" | "$WPRS_BIN" install \
      --config "$CONFIG_PATH" \
      --url "$SITE_URL" \
      --title "${WPRS_SITE_TITLE:-WordPress}" \
      --admin-user "${WPRS_ADMIN_USER:-admin}" \
      --admin-email "$WPRS_ADMIN_EMAIL" \
      --admin-password-stdin >/dev/null 2>&1; then
    echo "wprs: initialized fresh WordPress site at ${SITE_URL}" >&2
  fi
fi

# If WPRS_SITE_URL is explicitly configured and differs from an already-installed
# database's siteurl (e.g. migrating from *.workers.dev to a custom domain),
# sync both siteurl and home automatically.
if [ -n "${WPRS_SITE_URL:-}" ]; then
  CLEAN_SITE_URL="${WPRS_SITE_URL%/}"
  CUR_SITEURL="$("$WPRS_BIN" wp --config "$CONFIG_PATH" option get siteurl 2>/dev/null || true)"
  if [ -n "$CUR_SITEURL" ] && [ "$CUR_SITEURL" != "$CLEAN_SITE_URL" ]; then
    "$WPRS_BIN" wp --config "$CONFIG_PATH" option update siteurl "$CLEAN_SITE_URL" >/dev/null 2>&1 || true
    "$WPRS_BIN" wp --config "$CONFIG_PATH" option update home "$CLEAN_SITE_URL" >/dev/null 2>&1 || true
    echo "wprs: updated siteurl/home -> ${CLEAN_SITE_URL}" >&2
  fi
fi

if [ "$USE_LITESTREAM" -eq 1 ]; then
  echo "wprs: replicating SQLite -> s3://${LS_BUCKET}/${LS_PATH} (sync=${LS_SYNC_INTERVAL})" >&2
  exec "$LITESTREAM_BIN" replicate -config "$LITESTREAM_CONFIG" \
    -exec "${WPRS_BIN} serve --config ${CONFIG_PATH} --listen 0.0.0.0:${PORT} --root ${WPRS_ROOT}"
fi

exec "$WPRS_BIN" serve \
  --config "$CONFIG_PATH" \
  --listen "0.0.0.0:${PORT}" \
  --root "$WPRS_ROOT"
