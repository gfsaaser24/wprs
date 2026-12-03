#!/usr/bin/env bash
# One-command zero-Docker VPS deploy script for WPRS.
#
# Pushes a release tarball + SHA-256 checksum over SSH from your laptop to a
# Linux server, verifies integrity, pre-flights the new binary on a staging port,
# atomically swaps /usr/local/bin/wprs and static runtime assets (never touching
# wprs.toml or wp-content/uploads), triggers a graceful reload/restart, and
# verifies /__wprs/health (with automatic rollback if health check fails).
#
# Examples:
#   ./deploy/deploy-vps.sh user@my-server.com --domain example.com
#   ./deploy/deploy-vps.sh root@1.2.3.4 --tarball dist/wprs-0.1.0-linux-x86_64.tar.gz --domain example.com
#   ./deploy/deploy-vps.sh ubuntu@vps.example.com --target x86_64-unknown-linux-gnu --dry-run

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

REMOTE=""
DOMAIN=""
TARBALL=""
BINARY_PATH=""
TARGET=""
SLIM=1
SSH_PORT="22"
SSH_KEY=""
INSTALL_DIR="/srv/wprs"
BIN_DIR="/usr/local/bin"
LISTEN_ADDR="127.0.0.1:8080"
PID_FILE="/run/wprs/wprs.pid"
USE_SUDO=1
DRY_RUN=0

usage() {
    cat <<'EOF'
Usage: deploy/deploy-vps.sh <user@host> [OPTIONS]

Build/package and push a zero-Docker WPRS release directly to a
Linux VPS over SSH with checksum verification, staging pre-flight, atomic swap,
graceful reload, health check, and automatic rollback.

Options:
  --domain <host>       Site domain (used in deployment summary & URLs)
  --tarball <path>      Deploy an existing wprs-*.tar.gz tarball (skips local build)
  --binary <path>       Package a prebuilt Linux wprs binary via deploy/dist.sh
  --target <triple>     Rust target triple for local build (e.g. x86_64-unknown-linux-gnu)
  --slim                Strip .map / unminified duplicates when packaging (default)
  --full                Keep full unminified assets when packaging
  --port <num>          SSH port (default: 22)
  --ssh-key <path>      SSH private key path (-i)
  --install-dir <dir>   Remote site root directory (default: /srv/wprs)
  --bin-dir <dir>       Remote binary directory (default: /usr/local/bin)
  --listen <addr:port>  Remote wprs listen address (default: 127.0.0.1:8080)
  --pid-file <path>     Remote PID file path (default: /run/wprs/wprs.pid)
  --no-sudo             Run remote commands without sudo (when SSH user is root)
  --dry-run             Print planned build, upload, and remote swap steps only
  -h, --help            Show this help message
EOF
}

log() {
    printf '[deploy-vps] %s\n' "$*"
}

die() {
    printf '[deploy-vps] ERROR: %s\n' "$*" >&2
    exit 1
}

while [[ $# -gt 0 ]]; do
    case "$1" in
        --domain)
            [[ $# -ge 2 ]] || die "--domain requires a hostname"
            DOMAIN="$2"
            shift 2
            ;;
        --tarball)
            [[ $# -ge 2 ]] || die "--tarball requires a path"
            TARBALL="$2"
            shift 2
            ;;
        --binary)
            [[ $# -ge 2 ]] || die "--binary requires a path"
            BINARY_PATH="$2"
            shift 2
            ;;
        --target)
            [[ $# -ge 2 ]] || die "--target requires a Rust target triple"
            TARGET="$2"
            shift 2
            ;;
        --slim)
            SLIM=1
            shift
            ;;
        --full)
            SLIM=0
            shift
            ;;
        --port)
            [[ $# -ge 2 ]] || die "--port requires a number"
            SSH_PORT="$2"
            shift 2
            ;;
        --ssh-key)
            [[ $# -ge 2 ]] || die "--ssh-key requires a path"
            SSH_KEY="$2"
            shift 2
            ;;
        --install-dir)
            [[ $# -ge 2 ]] || die "--install-dir requires a path"
            INSTALL_DIR="$2"
            shift 2
            ;;
        --bin-dir)
            [[ $# -ge 2 ]] || die "--bin-dir requires a path"
            BIN_DIR="$2"
            shift 2
            ;;
        --listen)
            [[ $# -ge 2 ]] || die "--listen requires host:port"
            LISTEN_ADDR="$2"
            shift 2
            ;;
        --pid-file)
            [[ $# -ge 2 ]] || die "--pid-file requires a path"
            PID_FILE="$2"
            shift 2
            ;;
        --no-sudo)
            USE_SUDO=0
            shift
            ;;
        --dry-run)
            DRY_RUN=1
            shift
            ;;
        -h|--help)
            usage
            exit 0
            ;;
        -*)
            die "Unknown option: $1 (try --help)"
            ;;
        *)
            if [[ -z "${REMOTE}" ]]; then
                REMOTE="$1"
                shift
            else
                die "Unexpected positional argument: $1"
            fi
            ;;
    esac
done

[[ -n "${REMOTE}" ]] || { usage >&2; die "Missing required <user@host> argument"; }

SSH_OPTS=(-p "${SSH_PORT}" -o BatchMode=no -o ConnectTimeout=15)
SCP_OPTS=(-P "${SSH_PORT}" -o ConnectTimeout=15)
if [[ -n "${SSH_KEY}" ]]; then
    SSH_OPTS+=(-i "${SSH_KEY}")
    SCP_OPTS+=(-i "${SSH_KEY}")
fi

TMP_DIST_DIR=""
cleanup() {
    if [[ -n "${TMP_DIST_DIR}" && -d "${TMP_DIST_DIR}" ]]; then
        rm -rf "${TMP_DIST_DIR}"
    fi
}
trap cleanup EXIT

# Step 1: Build/package release tarball if none was provided.
if [[ -z "${TARBALL}" ]]; then
    DIST_CMD=("${SCRIPT_DIR}/dist.sh")
    if [[ "${SLIM}" -eq 1 ]]; then
        DIST_CMD+=(--slim)
    fi
    if [[ -n "${TARGET}" ]]; then
        DIST_CMD+=(--target "${TARGET}")
    fi
    if [[ -n "${BINARY_PATH}" ]]; then
        DIST_CMD+=(--binary "${BINARY_PATH}")
    fi

    if [[ "${DRY_RUN}" -eq 1 ]]; then
        log "[dry-run] Would package release with: ${DIST_CMD[*]} --out-dir <temp-dir>"
        TARBALL="<temp-dir>/wprs-<version>-linux-<arch>.tar.gz"
        CHECKSUM="${TARBALL}.sha256"
    else
        TMP_DIST_DIR="$(mktemp -d "${TMPDIR:-/tmp}/wprs-vps-dist.XXXXXX")"
        DIST_CMD+=(--out-dir "${TMP_DIST_DIR}")
        log "Packaging release bundle via deploy/dist.sh..."
        "${DIST_CMD[@]}"
        TARBALL="$(find "${TMP_DIST_DIR}" -maxdepth 1 -name 'wprs-*.tar.gz' | head -n 1)"
        [[ -n "${TARBALL}" && -f "${TARBALL}" ]] || die "deploy/dist.sh did not produce a tarball"
        CHECKSUM="${TARBALL}.sha256"
        [[ -f "${CHECKSUM}" ]] || die "Missing checksum file: ${CHECKSUM}"
    fi
else
    [[ "${DRY_RUN}" -eq 1 || -f "${TARBALL}" ]] || die "Tarball not found: ${TARBALL}"
    CHECKSUM="${TARBALL}.sha256"
    if [[ "${DRY_RUN}" -eq 0 && ! -f "${CHECKSUM}" ]]; then
        log "Generating missing checksum file ${CHECKSUM}..."
        local_dir="$(cd "$(dirname "${TARBALL}")" && pwd)"
        local_name="$(basename "${TARBALL}")"
        if command -v sha256sum >/dev/null 2>&1; then
            (cd "${local_dir}" && sha256sum "${local_name}") > "${CHECKSUM}"
        elif command -v shasum >/dev/null 2>&1; then
            (cd "${local_dir}" && shasum -a 256 "${local_name}") > "${CHECKSUM}"
        else
            die "Neither sha256sum nor shasum found locally"
        fi
    fi
fi

TARBALL_NAME="$(basename "${TARBALL}")"
CHECKSUM_NAME="$(basename "${CHECKSUM}")"
SUDO_PREFIX=""
[[ "${USE_SUDO}" -eq 1 ]] && SUDO_PREFIX="sudo"

log "Target VPS:   ${REMOTE} (SSH port ${SSH_PORT})"
log "Bundle:       ${TARBALL_NAME}"
log "Install dir:  ${INSTALL_DIR}"
log "Binary dir:   ${BIN_DIR}"
log "Health URL:   http://${LISTEN_ADDR}/__wprs/health"
if [[ -n "${DOMAIN}" ]]; then
    log "Site domain:  ${DOMAIN}"
fi

if [[ "${DRY_RUN}" -eq 1 ]]; then
    log "[dry-run] Would create remote temp dir on ${REMOTE}"
    log "[dry-run] Would scp ${TARBALL_NAME} and ${CHECKSUM_NAME} to ${REMOTE}:<remote-tmp>/"
    log "[dry-run] Would verify SHA-256 on ${REMOTE}"
    log "[dry-run] Would pre-flight staged binary via: ${BIN_DIR}/wprs.new restart --dry-run --pid-file ${PID_FILE} --config ${INSTALL_DIR}/wprs.toml --root ${INSTALL_DIR} --listen ${LISTEN_ADDR}"
    log "[dry-run] Would atomically update ${BIN_DIR}/wprs and static assets in ${INSTALL_DIR}/ (preserving wprs.toml, wp-content/uploads, languages, cache)"
    log "[dry-run] Would reload/restart wprs (systemctl reload/restart wprs or wprs restart) and verify http://${LISTEN_ADDR}/__wprs/health"
    log "[dry-run] Would roll back to ${BIN_DIR}/wprs.prev automatically if health check fails"
    exit 0
fi

# Step 2: Upload tarball + SHA-256 to a fresh remote temp directory.
REMOTE_TMP="$(ssh "${SSH_OPTS[@]}" "${REMOTE}" 'mktemp -d /tmp/wprs-deploy.XXXXXX')"
[[ -n "${REMOTE_TMP}" ]] || die "Failed to create temporary directory on ${REMOTE}"

log "Uploading ${TARBALL_NAME} and ${CHECKSUM_NAME} to ${REMOTE}:${REMOTE_TMP}/ ..."
scp "${SCP_OPTS[@]}" "${TARBALL}" "${CHECKSUM}" "${REMOTE}:${REMOTE_TMP}/"

# Step 3: Verify checksum, pre-flight candidate binary, atomically swap binary + static assets,
# reload/restart, and verify /__wprs/health with automatic rollback.
log "Running atomic zero-downtime deployment on ${REMOTE}..."
ssh "${SSH_OPTS[@]}" "${REMOTE}" \
    "REMOTE_TMP=$(printf '%q' "${REMOTE_TMP}") \
     TARBALL_NAME=$(printf '%q' "${TARBALL_NAME}") \
     CHECKSUM_NAME=$(printf '%q' "${CHECKSUM_NAME}") \
     INSTALL_DIR=$(printf '%q' "${INSTALL_DIR}") \
     BIN_DIR=$(printf '%q' "${BIN_DIR}") \
     LISTEN_ADDR=$(printf '%q' "${LISTEN_ADDR}") \
     PID_FILE=$(printf '%q' "${PID_FILE}") \
     SUDO_PREFIX=$(printf '%q' "${SUDO_PREFIX}") \
     bash -s" <<'REMOTE_EOF'
set -euo pipefail

cleanup_remote() {
    rm -rf "${REMOTE_TMP}"
}
trap cleanup_remote EXIT

run_root() {
    if [[ -n "${SUDO_PREFIX}" ]]; then
        ${SUDO_PREFIX} "$@"
    else
        "$@"
    fi
}

cd "${REMOTE_TMP}"
echo "[remote] Verifying SHA-256 checksum..."
if command -v sha256sum >/dev/null 2>&1; then
    sha256sum -c "${CHECKSUM_NAME}"
elif command -v shasum >/dev/null 2>&1; then
    shasum -a 256 -c "${CHECKSUM_NAME}"
else
    echo "[remote] ERROR: neither sha256sum nor shasum found on server" >&2
    exit 1
fi

mkdir -p "${REMOTE_TMP}/unpacked"
tar -xzf "${TARBALL_NAME}" -C "${REMOTE_TMP}/unpacked"
BUNDLE_DIR="$(find "${REMOTE_TMP}/unpacked" -mindepth 1 -maxdepth 1 -type d | head -n 1)"
if [[ -z "${BUNDLE_DIR}" || ! -f "${BUNDLE_DIR}/bin/wprs" ]]; then
    echo "[remote] ERROR: bundle is missing bin/wprs" >&2
    exit 1
fi

run_root mkdir -p "${BIN_DIR}" "${INSTALL_DIR}/wp-content/uploads" \
                  "${INSTALL_DIR}/wp-content/languages" "${INSTALL_DIR}/wp-content/cache"

# Stage new binary beside the live one.
run_root install -m 0755 "${BUNDLE_DIR}/bin/wprs" "${BIN_DIR}/wprs.new"

CONFIG_PATH="${INSTALL_DIR}/wprs.toml"
if [[ ! -f "${CONFIG_PATH}" ]]; then
    echo "[remote] No ${CONFIG_PATH} found — first-time server!"
    echo "[remote] Run the bundled installer to finish initial setup:"
    echo "         sudo ${BUNDLE_DIR}/deploy/install.sh --tarball ${REMOTE_TMP}/${TARBALL_NAME} --domain <your-domain>"
    # Keep binary + assets installed so operator only needs config + DB install.
    run_root mv -f "${BIN_DIR}/wprs.new" "${BIN_DIR}/wprs"
    for subdir in wp-admin wp-includes; do
        if [[ -d "${BUNDLE_DIR}/assets/${subdir}" ]]; then
            run_root rm -rf "${INSTALL_DIR}/${subdir}.new"
            run_root cp -R "${BUNDLE_DIR}/assets/${subdir}" "${INSTALL_DIR}/${subdir}.new"
            run_root rm -rf "${INSTALL_DIR}/${subdir}"
            run_root mv "${INSTALL_DIR}/${subdir}.new" "${INSTALL_DIR}/${subdir}"
        fi
    done
    for sub in themes plugins; do
        if [[ -d "${BUNDLE_DIR}/assets/wp-content/${sub}" ]]; then
            run_root mkdir -p "${INSTALL_DIR}/wp-content/${sub}"
            run_root cp -R "${BUNDLE_DIR}/assets/wp-content/${sub}/." "${INSTALL_DIR}/wp-content/${sub}/"
        fi
    done
    echo "[remote] Installed binary and static assets. Create ${CONFIG_PATH} and run 'wprs install' to boot."
    exit 0
fi

# Pre-flight the candidate binary on an ephemeral staging port against the real
# config and database BEFORE replacing the running production binary.
echo "[remote] Pre-flighting candidate binary on staging port..."
if ! run_root "${BIN_DIR}/wprs.new" restart \
    --dry-run \
    --binary "${BIN_DIR}/wprs.new" \
    --pid-file "${PID_FILE}" \
    --config "${CONFIG_PATH}" \
    --root "${INSTALL_DIR}" \
    --listen "${LISTEN_ADDR}"; then
    run_root rm -f "${BIN_DIR}/wprs.new"
    echo "[remote] ERROR: Staging health check failed; production server was not touched." >&2
    exit 1
fi

# Atomically swap static runtime assets (never touch wprs.toml, uploads, languages, cache).
echo "[remote] Swapping static assets in ${INSTALL_DIR}/ (preserving wprs.toml and uploads)..."
for subdir in wp-admin wp-includes; do
    if [[ -d "${BUNDLE_DIR}/assets/${subdir}" ]]; then
        run_root rm -rf "${INSTALL_DIR}/${subdir}.new" "${INSTALL_DIR}/${subdir}.old"
        run_root cp -R "${BUNDLE_DIR}/assets/${subdir}" "${INSTALL_DIR}/${subdir}.new"
        if [[ -d "${INSTALL_DIR}/${subdir}" ]]; then
            run_root mv "${INSTALL_DIR}/${subdir}" "${INSTALL_DIR}/${subdir}.old"
        fi
        run_root mv "${INSTALL_DIR}/${subdir}.new" "${INSTALL_DIR}/${subdir}"
        run_root rm -rf "${INSTALL_DIR}/${subdir}.old"
    fi
done

for sub in themes plugins; do
    if [[ -d "${BUNDLE_DIR}/assets/wp-content/${sub}" ]]; then
        run_root mkdir -p "${INSTALL_DIR}/wp-content/${sub}"
        run_root cp -R "${BUNDLE_DIR}/assets/wp-content/${sub}/." "${INSTALL_DIR}/wp-content/${sub}/"
    fi
done

# Back up live binary for instant rollback, then atomically replace.
HAS_PREV=0
if [[ -f "${BIN_DIR}/wprs" ]]; then
    run_root cp -p "${BIN_DIR}/wprs" "${BIN_DIR}/wprs.prev"
    HAS_PREV=1
fi
run_root mv -f "${BIN_DIR}/wprs.new" "${BIN_DIR}/wprs"

restart_service() {
    if command -v systemctl >/dev/null 2>&1 && systemctl list-unit-files wprs.service --no-legend 2>/dev/null | grep -q '^wprs\.service'; then
        if systemctl is-active --quiet wprs; then
            echo "[remote] Reloading systemd service wprs..."
            run_root systemctl reload wprs || run_root systemctl restart wprs
            if ! systemctl is-active --quiet wprs; then
                run_root systemctl restart wprs
            fi
        else
            echo "[remote] Starting systemd service wprs..."
            run_root systemctl start wprs
        fi
    else
        echo "[remote] Triggering graceful wprs restart..."
        run_root "${BIN_DIR}/wprs" restart \
            --pid-file "${PID_FILE}" \
            --config "${CONFIG_PATH}" \
            --root "${INSTALL_DIR}" \
            --listen "${LISTEN_ADDR}"
    fi
}

check_health() {
    local i
    for i in $(seq 1 30); do
        if curl -fsS "http://${LISTEN_ADDR}/__wprs/health" >/dev/null 2>&1; then
            return 0
        fi
        sleep 0.5
    done
    return 1
}

restart_service

echo "[remote] Verifying http://${LISTEN_ADDR}/__wprs/health ..."
if check_health; then
    echo "[remote] Health check OK:"
    curl -fsS "http://${LISTEN_ADDR}/__wprs/health"
    echo ""
    run_root rm -f "${BIN_DIR}/wprs.prev"
else
    echo "[remote] ERROR: Health check failed after deploy!" >&2
    if [[ "${HAS_PREV}" -eq 1 && -f "${BIN_DIR}/wprs.prev" ]]; then
        echo "[remote] Rolling back to previous binary..." >&2
        run_root mv -f "${BIN_DIR}/wprs.prev" "${BIN_DIR}/wprs"
        restart_service || true
    fi
    exit 1
fi
REMOTE_EOF

log "Deployment to ${REMOTE} succeeded!"
if [[ -n "${DOMAIN}" ]]; then
    log "Live site: https://${DOMAIN}/"
fi
