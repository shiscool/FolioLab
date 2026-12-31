# Contributing to FolioLab

[简体中文](CONTRIBUTING.md) · **English**

We welcome reports, translations, docs and code in English or Chinese. Search [existing issues](https://github.com/shiscool/FolioLab/issues) before [opening a report](https://github.com/shiscool/FolioLab/issues/new/choose). [Report vulnerabilities privately](https://github.com/shiscool/FolioLab/security/advisories/new). Read the [code of conduct](CODE_OF_CONDUCT.md).

## Getting started

1. Open an issue first for major features, database changes or interaction redesigns. Small fixes can go straight to a PR.
2. Fork and clone your copy. Start a branch from current `main`, for example `git switch -c fix/reader-search`. Keep one purpose per PR.
3. On Windows x64 install [Rustup](https://rustup.rs/), stable MSVC Rust, Visual Studio Desktop development with C++ and the Windows SDK.

## Before submitting

From the repository root in PowerShell, run

```powershell
.\check.ps1
```

The script checks Rust, installs Clippy and reuses `runtime/windows-x64/pdfium.dll` without verifying an existing copy. If missing, it downloads the CI version of PDFium and verifies SHA-256. It points the app at a temporary library and restores the environment on exit. No live AI key is needed. Exit code 0 means all four checks passed.

With Clippy and PDFium ready, rerun individual steps as needed.

```powershell
cargo +stable clippy --locked --all-targets
cargo +stable clippy --manifest-path server/Cargo.toml --locked --all-targets
cargo +stable test --locked -- --test-threads=2
cargo +stable test --manifest-path server/Cargo.toml --locked
```

## Opening a pull request

- Follow the [UI rules (Chinese)](.agents/rules/egui-ui-alignment.md). Reuse centered controls and shared window styling. Check both languages, light and dark themes, narrow windows and keyboard navigation. Attach redacted screenshots.
- For schema changes, try upgrading a copy of a library. Explain compatibility, backup and recovery. Add regression coverage for fixes where possible.
- Keep credentials, user libraries, private PDFs, chat logs and build outputs out of commits. Reserve version, update source and release workflow changes for agreed release work.
- Push your branch and open a PR against `shiscool/FolioLab:main`. Include the purpose, checks performed and gaps. Mark irrelevant checks N/A for docs. GitHub runs tests and Clippy. First-time contributors may need maintainer approval to run CI. Push revisions to the same branch.
