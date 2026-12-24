# AGENTS.md

Doctave: a Rust CLI that generates documentation sites from Markdown. Single crate (not a workspace). CLI subcommands: `init`, `build`, `serve`.

This is a fork of https://github.com/Doctave/doctave under `omussell/doctave` (`origin`). Upstream is abandoned; this fork holds the most recent changes (~4 years old, v0.4.2). No `upstream` remote is configured — treat this repo as the source of truth; don't push to or sync with upstream. Links/badges in README and docs still point at the original project.

## Commands

```
cargo build
cargo run -- --version
cargo test                                    # unit + integration tests
cargo test --test build_cmd <test_name>      # single integration test
```

## Architecture

- `src/main.rs`: CLI wiring (clap 4 — builder API: `Command`/`Arg`, explicit `ArgAction`). `src/lib.rs`: core types (`Document`, `Directory`, Handlebars engine).
- Markdown parsing/HTML rendering is **in-repo**: `src/markdown.rs`, built on the `markdown` crate (markdown-rs). It parses to an mdast, renders safe HTML, then post-processes for Doctave features (heading anchors, callouts, mermaid/math, emoji, href/src URL rewriting). Markdown behavior changes are made here — there is no external `doctave-markdown` dependency.
- `templates/` and `src/assets/` (incl. vendored minified js/css and `prism-grammars/`) are embedded at compile time via `include_str!`/`include_dir!` in `src/lib.rs`. Edits there require a rebuild to take effect. These files are git-tracked despite `.gitignore` patterns — don't delete them.
- This repo's own documentation site lives in `docs/` + root `doctave.yaml`; running `doctave serve`/`build` here builds the project's docs (cli.doctave.com), not a sample site.

## Testing

- Integration tests in `tests/*.rs` use the `integration_test!` macro with `TestArea` (`tests/support.rs`): each test gets an isolated dir under `_test_area/` (gitignored) and shells out to the built `target/debug/doctave` binary.
- Unit tests live in `src` files and must not touch the filesystem (project convention).
- `serve_cmd.rs` tests hit hardcoded `localhost:4001` — fail if that port is occupied.
- No CI workflow remains (`.github/` was removed) — run `cargo test --no-fail-fast` locally; keep code cross-platform (use `Path`/`PathBuf`, avoid platform-specific path handling).

## Releases

- No automated release workflow (`.github/` was removed). To release: keep the `Cargo.toml` version and `CHANGELOG.md` (Keep a Changelog format) in sync, build binaries per platform (`cargo build --release`), and publish via a manual GitHub release.