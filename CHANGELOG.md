English | [繁體中文](CHANGELOG.zh-TW.md)

# Changelog

All notable changes to **Context Matters** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.3.0] - 2026-12-08

### Added

- **Project Grouping, Subagent Drill-Down & Plan-Exec Model Display**:
  - Added project grouping, subagent context drill-down, and Plan-Exec model display in the thread list and detail views

### Changed

- **Linear Docs Dark & Light Theme**:
  - Refactored dark and light themes based on Linear Docs dark mode taste (`#08090a` ground, `#141517`/`#1c1c1f` surfaces, 1px `#23252a` hairlines, `#5e6ad2` indigo accent, zero drop shadows)

## [0.2.0] - 2026-12-01

### Added

- **Conversation Export (Markdown & JSON)**:
  - Added **Export Markdown** and **Export JSON** buttons in the Thread Detail action bar using the native macOS save dialog
  - Added an **Include tool calls** checkbox (unchecked by default): when unchecked, Markdown exports contain clean User / Assistant messages; when checked, tool calls and outputs are included inside collapsible `<details>` blocks
  - Added full transcript message extraction for both **Codex** rollouts and **Antigravity** transcripts (with `step_index` rewind deduplication)

## [0.1.1] - 2026-11-30

### Changed

- **Settings Panel Agent & Directory Controls**:
  - Replaced the ambiguous three-state agent toggle buttons with per-agent rows featuring a native `Switch` toggle, an independent **Change Directory** button, and the current data directory path (`~`-shortened) so any agent's directory can be configured without switching tabs
- **Antigravity Metadata & Documentation**:
  - Load Antigravity conversation metadata from SQLite
  - Made English documentation primary with Traditional Chinese links

## [0.1.0] - 2026-11-28

### Added

- **Multi-Agent Source Support**:
  - Read-only monitoring of local conversation logs for **Codex** (`CODEX_HOME` or `~/.codex`) and **Antigravity** (`ANTIGRAVITY_HOME` or `~/.gemini/antigravity`)
  - Custom data directory selection via native directory picker in Settings
  - Toggleable agent visibility in Settings; automatically hides the tab bar when only one agent is enabled and stops background watching and notifications for disabled sources
- **Context Parsing & Analysis**:
  - Codex legacy and modern `session_meta` compatibility, main thread / subagent classification, and cross-rollout merging
  - Antigravity local conversation transcript parsing and model context window mapping
  - Context composition breakdown (system & tools, conversation, tool output) and compaction count tracking
- **Compaction Risk Alerts**:
  - Average per-turn consumption (burn rate) and estimated remaining turns based on recent conversation turns
  - Per-agent configurable alert thresholds (Codex 80% / 85% / 90%, Antigravity 70% / 75% / 80%)
  - Native macOS compaction risk notifications (configurable in Settings)
- **Native macOS UI & Experience**:
  - GPUI + `gpui-component` native main window, macOS menu bar (tray icon), and quick panel
  - Light / Dark / System appearance switching
  - Search by name, project, model, path, and full ID (`Cmd+K` quick focus, `Esc` to close Settings)
  - One-click thread ID copy, pinned thread tracking, filesystem watcher, and manual rescan
  - Subtle application version display at the bottom of the Settings panel
- **Packaging & Releases**:
  - macOS `.app` and `.zip` bundling script (`scripts/bundle-macos.sh`)
  - SemVer release script (`scripts/release.sh`) and MIT License
