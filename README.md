English | [繁體中文](README.zh-TW.md)

# Context Matters

Context Matters is a local AI Agent Context Window monitor for macOS, currently supporting **Codex** and **Antigravity**. It parses local conversation logs in read-only mode to display each thread's latest context usage estimate, composition breakdown, burn rate, and compaction risk alerts.

## Architecture

- **GPUI** + **`gpui-component`** (pure Rust, Metal GPU-accelerated native macOS UI)
- **tray-icon** (macOS menu bar icon, live percentage & alert indicators for pinned threads, context menu, and quick panel)
- **rusqlite** (SQLite summary cache and preferences persistence)
- **notify** (filesystem watcher with 300ms debounce and 2s max wait)

## Features

- **Multi-Agent Source Support**:
  - Automatically detects **Codex** (`CODEX_HOME` or `~/.codex`) and **Antigravity** (`ANTIGRAVITY_HOME` or `~/.gemini/antigravity`), with native directory picker support in Settings to choose custom data directories
  - Toggle monitored agents on or off in Settings; automatically hides the tab bar when only one agent is enabled, and stops background watching and notifications for disabled sources
- **Context Parsing & Analysis**:
  - Codex: legacy and modern `session_meta` compatibility, main thread / subagent classification, and cross-rollout merging
  - Antigravity: local conversation transcript parsing and model context window mapping (see [Antigravity Context Window](docs/antigravity-context-window.md))
  - Latest valid token estimation, unknown / partial corruption states, and over-window display rules
  - Context composition breakdown (system & tools, conversation, tool output) and compaction count tracking
- **Compaction Risk Alerts**:
  - Calculates average per-turn token consumption (burn rate) and estimated remaining turns from recent activity
  - Per-agent configurable warning thresholds (Codex: 80% / 85% / 90%, Antigravity: 70% / 75% / 80%)
  - Native macOS compaction risk notifications (can be toggled in Settings)
- **UI & Experience**:
  - Main window, macOS menu bar, quick panel, and Light / Dark / System appearance modes
  - Search by name, project, model, path, and full ID (`Cmd+K` to focus search, `Esc` to close Settings)
  - One-click thread ID copy and pinned thread tracking
  - Export conversations from Thread Detail as **Markdown (`.md`)** or **JSON (`.json`)**, with an optional toggle to include tool calls and outputs in collapsible `<details>` blocks
  - Filesystem watcher (300ms debounce, 2s max wait) and manual rescan
- **Packaging & Testing**:
  - macOS `.app` bundling script (`scripts/bundle-macos.sh`)
  - Anonymized test fixtures and Rust unit tests

## Development

Requirements: macOS, Rust 1.92+.

```bash
cargo run
```

Verification:

```bash
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

Bundle macOS `.app`:

```bash
./scripts/bundle-macos.sh
```

## Versioning & Releases

This project follows [Semantic Versioning](https://semver.org/), using `version` in `Cargo.toml` as the single source of truth (automatically synced to the GUI and macOS `.app` bundle). See [CHANGELOG.md](CHANGELOG.md) for full release history.

To cut a new release:

```bash
# Update CHANGELOG.md (and CHANGELOG.zh-TW.md) and commit changes first, then run:
./scripts/release.sh 0.1.0 --bundle
```

## License

Licensed under the [MIT License](LICENSE).

## Roadmap / Known Limitations

- The watcher currently rescans summaries after event coalescing; per-file byte-offset incremental reading and low-frequency reconciliation scans are not yet implemented
- The quick panel is currently centered by the system rather than positioned relative to the tray icon and multi-display bounds
- Cross-rollout history charts and launch-at-login support
- Formal performance and long-running resource benchmarks for 1,000 threads / 5,000 rollouts
