# FolioLab

[简体中文](README.md) · **English**

Organize papers, annotate PDFs and follow AI citations back to the source. Your library lives on your computer. AI and collaboration are optional.

[![Release](https://img.shields.io/github/v/release/shiscool/FolioLab?color=00796b)](https://github.com/shiscool/FolioLab/releases/latest) [![CI](https://github.com/shiscool/FolioLab/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/shiscool/FolioLab/actions/workflows/ci.yml) [![MIT](https://img.shields.io/badge/license-MIT-blue)](LICENSE)

**[Download for Windows x64 · FolioLab.exe](https://github.com/shiscool/FolioLab/releases/latest/download/FolioLab.exe)** · [Release notes and checksums](https://github.com/shiscool/FolioLab/releases/latest) · [Report an issue](https://github.com/shiscool/FolioLab/issues/new/choose)

## Read your first paper

1. Save `FolioLab.exe` in a writable folder and double-click it. No installer is needed. Avoid folders that require administrator privileges for updates.
2. Import a PDF and double-click its entry. Try the [sample paper](tests/fixtures/evidence-study.pdf). Press `Ctrl+F` to find `120 MHz`, then `Enter` or `F3` to move to the next match.
3. Press `Ctrl+B` to bookmark the page. FolioLab can restore your position, zoom, split panes and detached windows when you reopen it.
4. Optionally enter an OpenAI-compatible endpoint, API key and model in Settings. Select text and press `Ctrl+Q` to ask a question. Follow linked page numbers to check the original passage.

## Features

| Task | Tools |
| --- | --- |
| Organize | Drag and drop nested collections, customize columns and track reading status. Fill in metadata individually or in batches by DOI, arXiv ID or title using Semantic Scholar, DBLP, OpenAlex, Crossref and arXiv. |
| Read | Use continuous scrolling, tabs, outlines, full-text search, private bookmarks, highlights, underlines, strikeouts, rectangles and sticky notes. Customize shortcuts and undo or redo edits. |
| Preserve edits | Keep drafts while switching papers, protect manual entries during metadata lookup and review the selection before permanent deletion. |
| Work with AI | Customize prompts, search or clear local history by paper, and review suggested collections. Preview summaries based on selected passages, save Markdown files or append to notes. |
| Personalize | Switch between Chinese and English, light and dark themes, accent colors, animated backgrounds and custom wallpapers. Optionally minimize to the system tray on close. |

> Remote models receive your questions, relevant excerpts and context. Check your permissions before sharing unpublished work. You can disable future history storage in AI settings. [Reader and source verification guide (中文)](docs/reader-and-ai.md)

## Experimental features

- **Translation** supports Google or a custom AI provider, selected text, side-by-side or stacked bilingual views, synchronized scrolling and annotations.
- **Community and group reading** includes public collections, profiles, discussions, LAN sharing and self-hosted groups. See the [server deployment guide (中文)](deploy/SERVER-DEPLOY.md).
- **Citations** include EndNote, RIS, BibTeX and CSV exchange, EndNote temporary citations, GB/T 7714 previews and reference lists in Word or WordCraft.

These features need more real-world testing. Reproducible reports are welcome.

## Build from source

Install Git, stable Rust (MSVC) and Visual Studio C++ Build Tools on Windows x64. In PowerShell, run the following commands. The check script prepares Clippy and PDFium and checks both the desktop app and server.

```powershell
git clone https://github.com/shiscool/FolioLab.git
cd FolioLab
.\check.ps1
cargo +stable build --release --locked
```

Find the executable at `target/release/FolioLab.exe`.

[Contributing](CONTRIBUTING.en.md) · [Code of conduct](CODE_OF_CONDUCT.md) · [Security](SECURITY.md) · [Accessibility](ACCESSIBILITY.md) · [MIT](LICENSE)
