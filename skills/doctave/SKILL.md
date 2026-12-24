---
name: doctave
description: Run and use the doctave CLI (init, build, serve) to create, build, and preview Markdown documentation sites, and to build/run the doctave tool in this repository. Use when the user mentions doctave, doctave.yaml, doc sites, building docs, or the docs preview/serve server.
---

# Doctave

Doctave is an opinionated static site generator that turns Markdown files into a documentation site. This repository **is** the doctave tool (a maintained fork of Doctave/doctave).

## Running the tool

From this repository:

```bash
cargo build                              # debug binary at target/debug/doctave
cargo run -- --help                      # run without installing
cargo build --release                    # optimized binary at target/release/doctave
cargo test                               # unit + integration tests (93 tests)
```

Note: running `build`/`serve` inside this repo builds doctave's **own** docs site (from `docs/` + root `doctave.yaml`), not a sample site.

## CLI usage

```bash
doctave init [--docs-dir DIR]            # scaffold doctave.yaml + docs/ (README.md, examples.md)
doctave build [--release] [--allow-failed-checks]   # render docs/ into site/
doctave serve [--port PORT | -p PORT]    # dev server with live reload (default http://localhost:4001)
```

- `--no-color` is a global flag (disables colored terminal output).
- `build` checks for broken links and fails unless `--allow-failed-checks` is passed.
- `serve` binds `0.0.0.0:<port>` and watches for changes; the livereload websocket is fixed at `127.0.0.1:35729`.
- Output directory is `site/` at the project root.

## Project layout

```
project/
├── doctave.yaml      # config (see below)
├── docs/             # Markdown source (default docs dir)
│   └── _include/     # reusable fragments/assets referenced by pages
└── site/             # generated output (do not edit)
```

`doctave.yaml` fields (all optional):

```yaml
title: My Project
docs_dir: docs            # alternative docs location
port: 4001                # serve port
colors:
  main: "#6875f5"         # theme color (hex), validated at build time
logo: assets/logo.svg     # shown top-left next to the title
navigation:               # explicit menu order; omit to auto-generate
  - path: docs/installing.md
  - path: docs/features
    children: "*"         # include all pages under the directory
```

## Markdown features

- GitHub-flavored Markdown: tables, task lists, strikethrough.
- Page title: frontmatter `title:`; falls back to the file name, prettified (`my_doc.md` → "My Doc").
- Heading anchors are generated automatically.
- Emoji shortcodes: `:rocket:` renders 🚀.
- Callouts: `{% info [title] %}` ... `{% end %}` — types: `info`, `success`, `warning`, `error`.
- Diagrams: fenced ```` ```mermaid ```` blocks; math: fenced ```` ```math ```` blocks (KaTeX).
- Code blocks get Prism syntax highlighting.

For full details, read `docs/features/*.md` in this repository (markdown, mermaid-js, math-notation, custom-navigation, look-and-feel, checks, assets, custom-head-tag).