[English](CHANGELOG.md) | 繁體中文

# 變更紀錄 (Changelog)

本檔案記錄 **Context Matters** 的所有重要變更。

格式基於 [Keep a Changelog](https://keepachangelog.com/en/1.1.0/)，且本專案遵循 [Semantic Versioning](https://semver.org/spec/v2.0.0.html)。

## [Unreleased]

## [0.3.0] - 2026-12-08

### Added

- **專案分組、Subagent 檢視與 Plan-Exec 模型顯示**：
  - 於對話清單與詳情頁新增專案分組、Subagent 上下文鑽取檢視，以及 Plan-Exec 模型顯示

### Changed

- **Linear Docs 風格深淺色主題**：
  - 依據 Linear Docs 深色風格重構深色與淺色主題（`#08090a` 底色、`#141517`/`#1c1c1f` 表面層級、1px `#23252a` 細線邊框、`#5e6ad2` 靛藍強調色、零陰影扁平層次）

## [0.2.0] - 2026-12-01

### Added

- **對話匯出功能（Markdown 與 JSON）**：
  - 於對話詳情操作列新增 **「匯出 Markdown」** 與 **「匯出 JSON」** 按鈕，透過 macOS 原生儲存對話框下載
  - 新增 **「包含工具呼叫」** 勾選框（預設不勾選）：未勾選時 Markdown 只保留純 User / Assistant 對話；勾選時將工具呼叫與輸出放入 `<details>` 折疊區塊
  - 支援解析 **Codex** rollout 與 **Antigravity** transcript 完整對話訊息（含 `step_index` 重試去重）

## [0.1.1] - 2026-11-30

### Changed

- **設定面板 Agent 與資料目錄介面**：
  - 將原本容易混淆的三色 Agent 切換按鈕與單一目錄按鈕，改為每個 Agent 獨立一列的清單，包含原生 `Switch` 開關、各自的「變更目錄」按鈕，以及目前資料目錄路徑顯示（支援 `~` 簡寫），不需切換主畫面分頁即可設定任一 Agent 目錄
- **Antigravity 中繼資料與文件**：
  - 支援從 SQLite 讀取 Antigravity 對話中繼資料
  - 將英文文件設為主要版本並附上繁體中文連結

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
