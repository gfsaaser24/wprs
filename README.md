<p align="center"><img src="docs/logo.png" width="440" alt="WPRS Logo"></p>

> **This is a fork.** This repository, [gfsaaser24/wprs](https://github.com/gfsaaser24/wprs), is a fork of [cullenwebber/wprs](https://github.com/cullenwebber/wprs), the original WPRS project. Credit for WPRS goes to its authors, and to the WordPress contributors whose work it ports. Their copyright notices and the GPL licence are kept as they are; this fork's own changes are in its commit history. Everything below builds, installs and deploys from this fork's own source.

## About

WPRS (`wprs`) is a native Rust rewrite of WordPress 7.1.4. One binary, no PHP or PHP-FPM.

- **WordPress core**: `wp-admin`, Block Editor, Site Editor, Media Library, multisite, cron, feeds, sitemaps, WXR, and bundled themes (TT25, TT24, TT23, TT21).
- **APIs & CLI**: all 257 REST routes, Application Passwords, 77 XML-RPC methods, and built-in WP-CLI (`wprs wp`).
- **Storage**: MySQL, MariaDB, PostgreSQL/Neon, or embedded SQLite; media uploads to local disk, S3/R2, or Vercel Blob.
- **Built-in speed & plugins**: in-memory DB and HTTP caches (auto-invalidated on writes), Brotli/Gzip, `wprs-sdk`, WPRS-CF (ACF-compatible fields), and WPRS Security (custom login URL, XML-RPC block, brute-force lockouts).

## Benchmarks

Apple M1 Pro (10 cores, 16 GiB RAM), 10,000 posts, 50,000 comments, MySQL 8.0, Twenty Twenty-Five, 10 workers each (PHP 8.3.20 with OPcache + JIT). At 128 concurrent requests, `wprs` sustains 1,700+ dynamic pages/sec or 120k+ cached pages/sec.

- **Uncached**: fresh MySQL queries and rendering on every request.
- **In-memory DB cache**: cached query results, fresh rendering on every request.
- **In-memory HTTP cache**: pre-rendered Brotli responses in RAM, invalidated automatically on writes.

![Dynamic rendering throughput: wprs vs PHP 8.3](docs/perf/charts/throughput-dynamic-vs-php.png)

![wprs in-memory HTTP cache throughput](docs/perf/charts/throughput-fullstack.png)

![Front page throughput and 99th-percentile latency at 128 concurrent requests](docs/perf/charts/scaling-and-latency.png)

<details>
<summary>Full 12-route benchmark numbers</summary>

| Route | SQL (uncached -> DB cache) | PHP 8.3 (10 concurrent, 1-req median) | `wprs` uncached (10 concurrent, 1-req median) | `wprs` in-memory DB cache (10 concurrent, 1-req median) | `wprs` in-memory HTTP cache |
| --- | ---: | ---: | ---: | ---: | ---: |
| Front page (`/`) | 15 -> 0 | 190.5/s (60.9 ms) | 798.4/s (9.5 ms) | 1,743/s (3.3 ms) | 155,943/s |
| Single post | 30 -> 0 | 182.8/s (67.3 ms) | 694.8/s (13.4 ms) | 1,661/s (3.1 ms) | 156,593/s |
| Category archive | 21 -> 0 | 196.8/s (52.2 ms) | 894.8/s (9.0 ms) | 1,591/s (3.5 ms) | 159,535/s |
| Search (`/?s=alpha`) | 21 -> 0 | 98.5/s (71.8 ms) | 173.9/s (39.4 ms) | 1,528/s (3.8 ms) | n/a |
| RSS 2.0 feed | 12 -> 0 | 320.7/s (26.4 ms) | 483.6/s (16.9 ms) | 2,830/s (2.7 ms) | 163,834/s |
| 404 page | 12 -> 0 | 242.3/s (40.1 ms) | 1,342/s (7.0 ms) | 2,232/s (2.2 ms) | n/a |
| REST `/wp/v2/posts` | 8 -> 0 | 322.2/s (34.1 ms) | 1,569/s (7.4 ms) | 5,720/s (1.1 ms) | 158,732/s |
| Login | 4 -> 0 | 694.8/s (9.0 ms) | 10,613/s (0.40 ms) | 44,055/s (0.10 ms) | n/a |
| Admin posts (`edit.php`) | 36 -> 0 | 40.2/s (188.5 ms) | 157.4/s (41.8 ms) | 803.3/s (7.5 ms) | n/a |
| Block editor (`post.php`) | 65 -> 0 | 44.6/s (109.2 ms) | 328.3/s (40.4 ms) | 2,365/s (2.9 ms) | n/a |
| Admin AJAX | 10 -> 0 | 893.9/s (7.3 ms) | 7,177/s (0.60 ms) | 68,227/s (0.07 ms) | n/a |
| Static JS (`jquery.min.js`) | 0 -> 0 | 34.4/s (0.53 ms) | 82,516/s (0.04 ms) | 133,461/s | 150,130/s |

- **Memory and startup**: 64.3 MiB peak RSS vs 686.1 MiB for 10 PHP workers (10.7x less RAM), 53 ms cold start.
- **WP-CLI (single-request median)**: `option get` 8.4 ms vs 205 ms (23.4x faster); `post list` 15.8 ms vs 220 ms (15.0x faster).
- **Mixed reads + live writes (32 readers, REST updates every 80 ms)**: 66,053 req/s, 0.25 ms median, 4.62 ms p99, 0 errors, 0 stale reads.

</details>

## Get started

Requires stable Rust (uses embedded SQLite by default, no database server needed):

```bash
git clone https://github.com/gfsaaser24/wprs.git
cd wprs
cargo build --release --no-default-features --locked -p wprs --bin wprs

cp deploy/wprs.toml.sqlite.example wprs.toml
./target/release/wprs install --config wprs.toml --url http://127.0.0.1:8080 \
  --title "My Site" --admin-user admin --admin-email you@example.test
./target/release/wprs serve --config wprs.toml --listen 127.0.0.1:8080
```

Visit `http://127.0.0.1:8080/` or `/wp-admin/`.

## Cloudflare

Runs 100% on Cloudflare using Containers, embedded SQLite replicated to R2 via Litestream, and edge caching:

```bash
cd deploy/cloudflare && npm install
npx wrangler r2 bucket create wprs-site
# Set secrets: R2_BUCKET, CLOUDFLARE_ACCOUNT_ID, R2_ACCESS_KEY_ID, R2_SECRET_ACCESS_KEY
npm run deploy
```

The container image compiles `wprs` from this repository's source. See [Deployment](docs/DEPLOY.md) for GitHub Actions deploys (no local Docker) and region pinning.

## Vercel

Click below to auto-provision Neon Postgres and Vercel Blob with zero manual environment variables. Vercel builds the root `Dockerfile`, which compiles `wprs` from this repository's source.

[![Deploy with Vercel](https://vercel.com/button)](https://vercel.com/new/clone?repository-url=https%3A%2F%2Fgithub.com%2Fgfsaaser24%2Fwprs&stores=%5B%7B%22type%22%3A%22blob%22%2C%22access%22%3A%22public%22%7D%2C%7B%22type%22%3A%22integration%22%2C%22integrationSlug%22%3A%22neon%22%2C%22productSlug%22%3A%22neon%22%2C%22protocol%22%3A%22storage%22%7D%5D)

## Linux VPS

Builds `wprs` from a checkout of this repository, then installs it with `systemd` and automatic HTTPS via Caddy (swap `--sqlite` for `--install-mariadb` or `--postgres-url`):

```bash
git clone https://github.com/gfsaaser24/wprs.git
cd wprs
./deploy/dist.sh --slim    # build the release bundle from this checkout (needs stable Rust)
sudo ./deploy/install.sh --domain example.com --email you@example.com --sqlite --enable-caddy
```

Run from a checkout, `install.sh` installs what that checkout builds. The build needs about 4 GB of memory and 10 minutes on 4 cores. See [Deployment](docs/DEPLOY.md) for smaller servers, installing a bundle built elsewhere (`--tarball`), or a GitHub Release (`--version`).

## Trade-offs

- **No PHP runtime**: existing PHP plugins and PHP-based classic themes do not execute. Plugins and classic themes are written as compiled Rust crates using `wprs-sdk`.
- **Block themes work directly**: standard WordPress block themes (`theme.json` + HTML templates/parts) load without writing Rust.
- **Standalone server binary**: `wprs` runs as a persistent HTTP server (VPS, Docker, Cloudflare Containers, Vercel Container Runtime), not on PHP-only shared hosting.

## Configuration

Settings live in [wprs.toml](deploy/wprs.toml.prod.example) instead of `wp-config.php`. For production, enable caching, compression, and admin script bundling:

```toml
[cache]
shared = true
page_cache = true

[server]
compression = true
bundle_admin_scripts = true
```

## Docs

- [Themes & plugins](docs/EXTENSIONS.md): unified `wp-content/` layout for block themes, classic Rust themes, and plugins.
- [Deployment](docs/DEPLOY.md): Cloudflare Containers, Vercel, VPS installs, SSH deploys, Caddy, Nginx, multisite, backups, and `systemd`.
- [Contributing](CONTRIBUTING.md) and [Security](SECURITY.md).

## License

GPLv2-or-later. See [LICENSE](LICENSE).

This fork, [gfsaaser24/wprs](https://github.com/gfsaaser24/wprs), is based on [cullenwebber/wprs](https://github.com/cullenwebber/wprs) and is distributed under the same licence, with upstream's copyright and licence notices unchanged.

WPRS (`wprs`) is an independent open-source project and is not affiliated with, endorsed by, or sponsored by the WordPress Foundation or Automattic. WordPress is a registered trademark of the WordPress Foundation.
