# Review guide

What every reviewer checks on a pull request in this fork: people, and the
automatic Claude review that `.github/workflows/claude-review.yml` runs.

This fork adds a PHP layer to wprs, written in Rust, so that PHP plugins and
themes run on wprs. The first target is the free Elementor plugin with the
Hello Elementor theme.

## The bar

A change is right when wprs with the change does exactly what real PHP and
real WordPress do for the same input: the same page bytes, status and headers,
the same database writes, the same hook order, the same errors and warnings.
Pages render, settings save and the editor works, one to one with the
reference. Two things may differ: Elementor's AI features, which are out of
scope, and a part that is not ported yet, which answers an explicit "not
implemented" as check 1 says. Anything else that differs, "close enough"
included, is a blocking finding.

The reference, as of this guide: PHP 8.3 (`php.ini-production`, OPcache on),
WordPress 7.1.4, Elementor 4.4.2 and Hello Elementor 3.5.1. The reference PHP
loads exactly the extensions the engine claims, no more and no fewer, so that
`extension_loaded()` and `function_exists()` give the same answers on both
sides and WordPress takes the same code paths. The proposed set is WordPress's
required and recommended extensions without Imagick: Core, standard, date,
pcre, json, ctype, filter, hash, random, spl, reflection, mbstring, iconv,
mysqli, curl, dom, libxml, xml, simplexml, xmlreader, zip, zlib, gd, exif,
fileinfo, openssl (a subset), sodium, session, tokenizer and Zend OPcache
(functions only). Changing the set is the owner's decision. A change that
moves any part of the reference says so, and updates this paragraph.

## Severity

- **Blocking:** a change that fails any of the four checks below.
- **Note:** the items under "Also", and any other advice.

## What to check

### 1. Behaviour matches real PHP and real WordPress, one to one

- Compare the change with what PHP and WordPress actually do, not with a
  reading of their code. Where they differ, the reference wins. Evidence is
  output recorded from the reference (check 3).
- Watch the PHP rules that are easy to get wrong: loose comparison and type
  juggling, integer overflow to float, float-to-string output, array key
  normalisation (`"1"` becomes `1`, `"01"` does not), array order, copy on
  assignment, references, byte strings (not characters), `null` handling,
  warnings versus exceptions and their exact messages, and destructor timing.
- What is not ported yet answers an explicit "not implemented" (HTTP 501, or
  the `Unsupported` error). A stub that returns a plausible value is a
  blocking finding.
- A builtin of an extension the reference loads is never reported as missing
  just because it is not ported yet: `function_exists()`,
  `extension_loaded()` and `class_exists()` answer as the reference does, and
  calling an unported builtin fails with the `Unsupported` error naming it. If
  it were reported as missing, WordPress and plugins would quietly take their
  fallback paths (for example `sodium_compat`) and differ from the reference.
- A deliberate difference from the reference is written down, with its
  reason, in the pull request and in the code. Writing it down does not make
  it acceptable: unless "The bar" above allows it, it is still blocking.

### 2. No real PHP engine in the product, and pure Rust

- The owner's rules: no real PHP engine inside the product, and pure Rust.
  On 2026-12-04 the owner settled that this covers regular expressions and
  TLS too: pure Rust from day one, with no C library behind them. No exception
  is pending.
- The PHP layer is every crate or module that lexes, parses, compiles or runs
  PHP, or implements PHP's builtins. It lives in this fork's own
  `crates/wprs-php-*` crates, and a new one is named that way. Upstream's
  `wprs-php` crate is upstream's helper code, not part of the engine.
- Blocking: any dependency, build step or run-time path that links, embeds,
  downloads, starts or calls a real PHP. That covers libphp or php-embed,
  Zend bindings (`php-sys`, `ext-php-rs` and the like), `php`, `php-fpm` or
  `php-cgi` binaries, PHP built to WebAssembly, a remote PHP service, and
  foreign calls into any of these.
- Real PHP may appear only in tests and test tooling, as the reference that
  output is compared with. It is never a dependency of a crate that ships in
  the `wprs` binary.
- Blocking: a new dependency, in any crate that ships in the `wprs` binary,
  on code that compiles or links C, C++ or assembly: a `-sys` crate, a build
  script using `cc`, `cmake` or `bindgen`, a linked system library, or a crate
  that wraps one, such as `pcre2`, `ring`, `aws-lc-rs`, `openssl`,
  `native-tls`, `rusqlite`, `mimalloc` or `stacker`. "New" means new to that
  crate, even when `Cargo.lock` already has it.
- Blocking: a PHP builtin that runs on C through another crate, for example
  `preg_*` through the PCRE2 library in upstream's `wprs-php`, or TLS and
  cryptography for `curl`, `openssl_*` or `sodium_*` through the `ring`
  provider of `rustls` in `wprs-http-client`. Builtins are written in pure
  Rust.
- Upstream wprs already links C or assembly: `pcre2-sys` (in upstream's
  `wprs-php`), `libsqlite3-sys` (bundled SQLite, in `wprs-db`),
  `libmimalloc-sys` (in `wprs`), `ring` (under `rustls`, in `wprs-db`,
  `wprs-http-client`, `wprs-media` and `wprs-mail`) and `psm` (under
  `stacker`, in `wprs`, `wprs-php`, `wprs-blocks` and `wprs-formatting`).
  They came with upstream. A pull request may remove or replace
  them, never add to them. Using an upstream crate for what it already does,
  such as `wprs-db` for the database, is not a finding by itself.
- Engine crates keep `#![forbid(unsafe_code)]`.

### 3. Every engine change has tests against real PHP output

- Each change to the PHP layer comes with tests whose expected values came from
  running the reference, never written by hand from reading the code.
- Recorded outputs say how they were made: the PHP, WordPress and Elementor
  versions, the loaded extensions, and the command or script that produced
  them. That script is committed to the repository and runs against the
  reference as stated.
- Tests cover edge cases, errors and warnings, not only the happy path.
- A changed recorded output needs a reason: it was recorded again against the
  reference. It is never edited to make a test pass.
- Product code never reads recorded outputs at run time, and never treats
  test inputs as special cases.
- No test is skipped, ignored, weakened or deleted to get a green run. A test
  that cannot fail (asserts nothing, or only that the code ran) is blocking.
  So is a test that CI never runs, for example one behind a feature CI leaves
  off, and a test meant to run real PHP that skips or passes when PHP is not
  installed. Tests that compare with recorded outputs need no PHP, and run
  everywhere.
- Every job in `ci.yml` passes: "Format, Clippy & Test"
  (`cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test --workspace --locked`) and "Live SQLite & PostgreSQL 17 E2E".

### 4. Licence and credit kept

- wprs is GPL v2 or later. The notices and credits stay as they are:
  `LICENSE` (the WordPress contributors and b2), the "License" section of
  `README.md` (the licence, and the WordPress trademark notice), the links to
  upstream wprs in `README.md` and `CONTRIBUTING.md`, and the licence files
  shipped with bundled code, fonts and scripts (for example
  `wp-content/themes/*/assets/fonts/*/LICENSE.*` and
  `assets/wp-includes/js/*/license.txt`).
- New code is GPL-2.0-or-later compatible. Code ported from WordPress or a
  plugin names the file and function it comes from, as wprs code already does.
- Code taken or translated from php-src names the php-src file and version it
  comes from, and keeps that file's notice. Check that file's licence is
  GPL-compatible before it lands: php-src's licence has changed over time.
  Writing from PHP's documented and observed behaviour needs no such check.
- A new crate's licence is both GPL-2.0-or-later compatible and on the list in
  `deny.toml`. Being on the list is not enough: `deny.toml` also allows the
  OpenSSL licence, which is not GPL-compatible, so a new crate under it is
  blocking until the owner accepts it by name. When dependencies change,
  someone runs `cargo deny check licenses`: CI does not.
- No code from a source whose licence is unknown or not compatible.

## Also

- Keep the PHP layer in its own crates. Changes to upstream wprs crates stay
  small and are explained, so the fork can keep taking upstream changes.
- Say at the top of the review when a pull request changes this file,
  anything under `.github/`, `LICENSE`, `README.md` or `deny.toml`, adds a
  crate to `Cargo.lock` that builds or links native code, or gives a
  `wprs-php-*` crate a new dependency. Those need the owner's own look. A
  pull request that changes the review workflow is reviewed by its own
  changed copy of it.

## How the automatic review reports

- One summary comment per run: blocking findings first, then notes, then what
  it could not check.
- Inline comments on the exact lines, each saying which of the checks above it
  breaks, why, and whether it is blocking.
- It cannot run PHP, WordPress or the tests, and it does not wait for CI. It
  judges check 1 from the reference outputs recorded in the pull request; a
  behaviour change without them is blocking under check 3.
- It reads the code, the title and the description, never the pull request's
  comments or reviews, which anyone can write. Say in the description what
  it should know.
- It never approves, never requests changes and never pushes. Its comments are
  advice. A person decides what is merged.
- It skips drafts, pull requests from bots, and pull requests from forks of
  this fork. A person applies this whole guide to those.
