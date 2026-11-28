# Changelog

All notable changes to **Context Matters** will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-11-28

### Added

- **多 Agent 來源支援**：
  - 支援以唯讀方式監看 **Codex**（`CODEX_HOME` 或 `~/.codex`）與 **Antigravity**（`ANTIGRAVITY_HOME` 或 `~/.gemini/antigravity`）本機對話紀錄
  - 支援於設定中透過原生目錄選擇器自訂資料目錄
  - 支援於設定中切換顯示的 Agent；僅啟用單一 Agent 時自動隱藏分頁列並停止未啟用來源的背景監聽與通知
- **Context 解析與分析**：
  - Codex 新舊 `session_meta` 相容、主對話／子代理分類與跨 rollout 合併
  - Antigravity 本機對話 transcript 與模型 context window 對應解析
  - Context 組成拆解（系統與工具、對話內容、工具輸出）與 compaction 次數統計
- **Compact 風險預警**：
  - 依近期對話計算平均每輪消耗（burn rate）與預估剩餘輪數
  - 支援依各 Agent 分別設定警戒門檻（Codex 80% / 85% / 90%、Antigravity 70% / 75% / 80%）
  - macOS 原生 Compact 風險通知（可於設定中開關）
- **原生 macOS 介面與操作體驗**：
  - GPUI + `gpui-component` 原生主視窗、macOS 選單列（tray icon）與快速面板
  - 明暗／跟隨系統外觀主題切換
  - 名稱、專案、模型、路徑與完整 ID 搜尋（支援 `Cmd+K` 快速聚焦、`Esc` 關閉設定）
  - 單鍵複製對話 ID、固定追蹤對話、檔案 watcher 與手動重新掃描
  - 於設定面板底部低調顯示應用程式版本號
- **打包與發布**：
  - 提供 macOS `.app` 與 `.zip` 打包腳本（`scripts/bundle-macos.sh`）
  - 提供 SemVer 版本發布腳本（`scripts/release.sh`）與 MIT 授權條款
