# Contributing

Issues and pull requests are welcome. This file is the setup and the exact
commands; the [README](README.md) says what RatioGolden does.

## Setup

| Path | What it is |
|------|------------|
| `src/main.rs` | the whole program: saliency, golden targets, score, overlay drawing, ffmpeg pipes |
| `tests/e2e.rs` | end-to-end tests on synthetic video and images made with ffmpeg |
| `skill/ratio-golden/SKILL.md` | the Claude Code skill (videos, images, PDFs, office documents) |

Needs a Rust toolchain (edition 2024, Rust 1.85 or newer) and `ffmpeg` + `ffprobe` on PATH (also for the tests).
There are no crate dependencies.

## Before you open a pull request

These are what CI runs (`.github/workflows/`):

```sh
cargo clippy --all-targets -- -D warnings
cargo test
```

## Conventions

- **GitHub Actions are pinned to a full commit SHA** with the version in a
  comment; Dependabot proposes updates.

## Issues and pull requests

Open an issue first for anything beyond a typo, saying what you want and why.
Work on a branch named `<issue number>-short-name`, and start the pull request
description with `Closes #<number>`. Wait for CI to be green; the maintainer
merges with a rebase (linear history).
