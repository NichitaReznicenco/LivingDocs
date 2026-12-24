# LivingDocs

[![CI](https://github.com/NichitaReznicenco/LivingDocs/actions/workflows/ci.yml/badge.svg?event=pull_request)](https://github.com/NichitaReznicenco/LivingDocs/actions/workflows/ci.yml)

**A Windows desktop app that keeps client requirements, technical documentation and code in agreement.**

In a long-running project these three layers drift apart, and the gap is usually found too late: at acceptance or by users. LivingDocs syncs the project with a Gemini Notebook (formerly NotebookLM), compares the layers pair by pair and shows every mismatch with the exact file and lines. The same notebook answers questions about the project with verifiable citations.

Master's thesis project, Technical University of Moldova. The app interface and the detailed documentation are in Russian.

[README на русском](README.ru.md)

## Contents

- [Features](#features)
- [How it works](#how-it-works)
- [Tech stack](#tech-stack)
- [Getting started](#getting-started)
- [Automatic sync from Claude Code](#automatic-sync-from-claude-code)
- [Privacy and security](#privacy-and-security)
- [Project structure](#project-structure)
- [Testing](#testing)
- [Documentation](#documentation)
- [Limitations](#limitations)
- [Authors](#authors)

## Features

**Consistency check**
- Compares client documentation, technical documentation and code in pairs.
- Reports each mismatch with the file and line numbers, or the page for a PDF.
- Lets you decide which layer is right; the decision is recorded in the chat and used in later questions.
- Saves reports to `docs/mismatches/` as Markdown and JSON.

**Chat with the project**
- Answers are based only on the project's own sources.
- Each citation shows its package, commit and build time, and opens the source file at the quoted text.
- A project can have any number of chats, with search, renaming and an archive.

**From discussion to changes**
- Turns a chat into a new or updated project document, with a diff to review before anything is written.
- Suggests edits to documents and code through Claude Code. Each edit is accepted or rejected separately.

**Incremental sync**
- Stores a hash of every package and uploads only what has changed.
- Warns when the repository has commits newer than the last sync.
- Can run in the background after each Claude Code turn.

**Project media**
- Generates an infographic, a podcast and a video overview from the same sources.
- Produces a short project summary: what was requested, what is done, what differs and what comes next.

## How it works

```mermaid
flowchart LR
    R["Repository<br/>client docs, technical docs, code"] --> C["Composer<br/>file allowlist, secret removal"]
    C -->|packages| S["Sync"]
    M[("Manifest<br/>package hashes")] <--> S
    S --> P{{"NotebookProvider"}}
    P --> N["Gemini Notebook<br/>via notebooklm-py"]
    P --> F["Fake provider<br/>offline"]
    N -->|"answers with citations"| W["Desktop window"]
    N -->|"infographic, podcast, video"| W
```

1. **Compose.** The composer reads an allowlist of project files, removes lines that look like secrets and groups the rest into packages, such as architecture decisions, specs and tickets, client documentation, and code by module.
2. **Sync.** Each package is one source in the notebook. The manifest is reconciled with the live notebook, so an interrupted sync is completed by the next one.
3. **Ask or analyse.** The app matches the notebook's citations against the packages to find the original file and lines.

The core knows nothing about the desktop shell, and the notebook sits behind the `NotebookProvider` trait. This makes it possible to develop and test the app offline with a fake provider.

## Tech stack

| Area | Technologies |
|---|---|
| Core | Rust (edition 2024), tree-sitter, `pdf-extract`, `lopdf`, `similar`, `serde` |
| Desktop | Tauri 2, WebView2 |
| Interface | React 19, TypeScript, Vite, Shiki |
| Integrations | Gemini Notebook through `notebooklm-py`, Claude Code CLI, Git |
| Testing and CI | `cargo test`, Clippy, rustfmt, Vitest, Testing Library, GitHub Actions |

## Getting started

### Requirements

- Windows 10 or 11
- Rust, stable toolchain with edition 2024 support
- Node.js 24
- Python 3.12, only for a real Gemini Notebook
- [Claude Code](https://code.claude.com/docs), native installation, only for suggested edits and automatic layer marking

### Run the app

```powershell
git clone https://github.com/NichitaReznicenco/LivingDocs.git
cd LivingDocs
npm install
npm run tauri dev
```

The first build of a fresh checkout takes about 10 minutes. The app starts with the fake provider: it works offline and needs no account, so you can try the interface right away.

### Connect a real notebook

```powershell
pip install "notebooklm-py[browser]==0.8.6"
notebooklm login --browser chrome
notebooklm auth check --test
playwright install chromium-headless-shell
```

During login, continue in the browser until `notebooklm.google.com` opens. The last command installs the headless browser that the app uses to restore an expired session.

In the app, choose the **Gemini Notebook (notebooklm-py)** provider. If `notebooklm` is not in `PATH`, enter the path to `notebooklm.exe`. Then allow uploads for the project and start the sync.

## Automatic sync from Claude Code

Build the executable:

```powershell
cargo build -p livingdocs
```

Add a `Stop` hook to `.claude/settings.local.json` in the project you want to sync:

```json
{
  "hooks": {
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "async": true,
            "command": "\"<path to LivingDocs>/target/debug/livingdocs.exe\" sync \"$CLAUDE_PROJECT_DIR\""
          }
        ]
      }
    ]
  }
}
```

Background sync works only with the Gemini Notebook provider, and only one sync runs on the machine at a time. Rebuild the executable after updating the code. To sync from a terminal, use the console version:

```powershell
target\debug\livingdocs-cli.exe sync <project folder>
```

## Privacy and security

- **Explicit consent.** Project files are not sent until uploads are allowed for that project. Gemini Notebook and Claude Code have separate permissions, stored in `.livingdocs.json`.
- **Secret removal.** Lines that look like tokens, passwords, API keys or private keys are removed before upload. The check is pattern-based, so review sensitive projects yourself before allowing uploads.
- **Read-only edit model.** Claude Code works on a temporary copy of the project without secrets and cannot change the original files.
- **Changes need approval.** Documents and suggested edits are written only after you confirm them. The app never commits.

## Project structure

```text
LivingDocs/
├── crates/livingdocs-core/   Rust core: composer, sync, chat, analysis, media
├── src-tauri/                Tauri app: window commands, settings, background sync, CLI
├── src/                      React interface
├── docs/                     Guides, architecture, ADRs, specs, client requirements
├── scripts/                  Ticket and ADR numbering
└── CONTEXT.md                Project glossary
```

Application data is stored in `%APPDATA%\dev.livingdocs.desktop`.

## Testing

```powershell
cargo test --workspace
npm test
```

The other checks that run in CI:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
npx tsc --noEmit
npm run test:scripts
```

The suite has more than 1,000 Rust tests and more than 500 interface tests. They run against the fake provider and recorded CLI responses, so no Google account is needed.

## Documentation

The guides are in Russian:

- [How it works](docs/how-it-works.md)
- [User guide](docs/user-guide.md)
- [Architecture](docs/architecture.md)
- [Development](docs/development.md)
- [Architecture decisions](docs/adr)
- [FAQ](docs/faq.md)
- [Contributing](CONTRIBUTING.md)

## Limitations

- Only Windows is supported.
- Gemini Notebook has no public API for personal accounts. The app relies on the unofficial `notebooklm-py` library, pinned to version 0.8.6, and changes on Google's side can break it.
- Questions, analysis and media generation use the quota of your Google account. Media can take from a few minutes to half an hour.
- PDF files need a text layer. Scanned documents and DOCX files are not read.

## Authors

- [Nichita Reznicenco](https://github.com/NichitaReznicenco)
- [Dmitrii Bartash](https://github.com/DmitriiBartash)
