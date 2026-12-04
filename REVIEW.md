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
reference. The only exception is Elementor's AI features, which are out of
scope. "Close enough" is a finding.

The reference, as of this guide: PHP 8.3 (`php.ini-production`, OPcache on),
WordPress 7.1.4, Elementor 4.4.2 and Hello Elementor 3.5.1. A change that moves
the reference says so, and updates this line.

## What to check

### 1. Behaviour matches real PHP and real WordPress, one to one

- Compare the change with what PHP and WordPress actually do, not with a
  reading of their code. Where they differ, the reference wins.
- Watch the PHP rules that are easy to get wrong: loose comparison and type
  juggling, integer overflow to float, float-to-string output, array key
  normalisation (`"1"` becomes `1`, `"01"` does not), array order, copy on
  assignment, references, byte strings (not characters), `null` handling,
  warnings versus exceptions and their exact messages, and destructor timing.
- What is not ported yet answers an explicit "not implemented" (HTTP 501, or
  the `Unsupported` error). A stub that returns a plausible value is a
  blocking finding.
- A deliberate difference from the reference is written down, with its
  reason, in the pull request and in the code.

### 2. No real PHP engine in the product

- The product is pure Rust. The PHP lexer, parser, compiler, interpreter and
  runtime live in this repository's own crates.
- Blocking: any dependency, build step or run-time path that links, embeds,
  downloads, starts or calls a real PHP. That covers libphp or php-embed,
  Zend bindings (`php-sys`, `ext-php-rs` and the like), `php`, `php-fpm` or
  `php-cgi` binaries, PHP built to WebAssembly, a remote PHP service, and
  foreign calls into any of these.
- Real PHP may appear only in tests and test tooling, as the reference that
  output is compared with. It is never a dependency of a crate that ships in
  the `wprs` binary.
- A new native (C or C++) dependency in an engine crate is a finding to raise,
  so the team decides on it. Engine crates keep `#![forbid(unsafe_code)]`.

### 3. Every engine change has tests against real PHP output

- Each change to the PHP layer comes with tests whose expected values came from
  running the reference, never written by hand from reading the code.
- Recorded outputs say how they were made: the PHP, WordPress and Elementor
  versions, and the command or script that produced them.
- Tests cover edge cases, errors and warnings, not only the happy path.
- A changed recorded output needs a reason: it was recorded again against the
  reference. It is never edited to make a test pass.
- No test is skipped, ignored, weakened or deleted to get a green run. A test
  that cannot fail (asserts nothing, or only that the code ran) is a finding.
- CI runs `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings` and
  `cargo test --workspace --locked`. They must pass.

### 4. Licence and credit kept

- wprs is GPL v2 or later. `LICENSE`, the upstream notices and the credit to
  the WordPress contributors and to upstream wprs stay as they are.
- New code is GPL-2.0-or-later compatible. Code ported from WordPress or a
  plugin names the file and function it comes from, as wprs code already does.
- Code taken or translated from php-src names the php-src file and version it
  comes from, and keeps that file's notice. Check that file's licence is
  GPL-compatible before it lands: php-src's licence has changed over time.
  Writing from PHP's documented and observed behaviour needs no such check.
- New crates use a licence that `deny.toml` allows.
- No code from a source whose licence is unknown or not compatible.

## Also

- Keep the PHP layer in its own crates. Changes to upstream wprs crates stay
  small and are explained, so the fork can keep taking upstream changes.
- Say at the top of the review when a pull request changes this file,
  anything under `.github/`, `LICENSE` or `deny.toml`. Those need the owner's
  own look.

## How the automatic review reports

- One summary comment per run: blocking findings first, then other findings,
  then what it could not check.
- Inline comments on the exact lines, each saying which of the checks above it
  breaks and why.
- It never approves, never requests changes and never pushes. Its comments are
  advice. A person decides what is merged.
