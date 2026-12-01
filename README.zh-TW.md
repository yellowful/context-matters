[English](README.md) | 繁體中文

# Context Matters

Context Matters 是 macOS 上的本機 AI Agent Context Window 監看工具，目前支援 **Codex** 與 **Antigravity**。它以唯讀方式解析本機對話紀錄，顯示各對話最新的 context 佔用估算、組成結構、消耗速率與 Compact 風險提醒。

## 技術架構

- **GPUI** + **`gpui-component`**（純 Rust、Metal GPU 加速原生 macOS 介面）
- **tray-icon**（macOS 選單列圖示、固定對話即時百分比與警戒標示、右鍵選單與快速面板）
- **rusqlite**（SQLite 摘要快取與偏好設定持久化）
- **notify**（檔案監聽，300ms debounce、2 秒最大等待）

## 已完成

- **多 Agent 來源支援**：
  - 自動偵測 **Codex**（`CODEX_HOME` 或 `~/.codex`）與 **Antigravity**（`ANTIGRAVITY_HOME` 或 `~/.gemini/antigravity`），也可於設定中透過原生目錄選擇器另選資料目錄
  - 可於設定中自由開啟／隱藏要監控的 Agent；僅啟用單一 Agent 時自動隱藏分頁列，並停止已停用來源的背景監聽與通知
- **Context 解析與分析**：
  - Codex：新舊 `session_meta` 相容、主對話／子代理分類、跨 rollout 合併
  - Antigravity：解析本機對話 transcript 與模型 context window 對應（詳見 [Antigravity Context Window](docs/antigravity-context-window.zh-TW.md)）
  - 最新有效 token 估算、未知／部分損壞狀態、超過窗口顯示規則
  - Context 組成拆解（系統與工具、對話內容、工具輸出）與 compaction 次數統計
- **Compact 風險預警**：
  - 依近期對話計算平均每輪消耗（burn rate）與預估剩餘輪數
  - 支援依各 Agent 分別調整警戒門檻（Codex 80% / 85% / 90%、Antigravity 70% / 75% / 80%）
  - macOS 原生 Compact 風險通知（可於設定中開關）
- **介面與體驗**：
  - 主視窗、macOS 選單列、快速面板、明暗／跟隨系統外觀
  - 名稱、專案、模型、路徑與完整 ID 搜尋（支援 `Cmd+K` 快速聚焦、`Esc` 關閉設定）
  - 單鍵複製對話 ID、固定追蹤對話
  - 於對話詳情匯出對話為 **Markdown（`.md`）** 或 **JSON（`.json`）**，並可勾選是否將工具呼叫與輸出納入 `<details>` 折疊區塊
  - 檔案 watcher（300ms debounce、2 秒最大等待）與手動重新掃描
- **打包與測試**：
  - 提供 macOS `.app` 打包腳本（`scripts/bundle-macos.sh`）
  - 去識別 fixtures 與 Rust 單元測試

## 開發

需求：macOS、Rust 1.92+。

```bash
cargo run
```

驗證：

```bash
cargo fmt -- --check
cargo clippy --all-targets -- -D warnings
cargo test
```

打包 macOS `.app`：

```bash
./scripts/bundle-macos.sh
```

## 版本管理與發布

本專案採用 [Semantic Versioning](https://semver.org/)，以 `Cargo.toml` 的 `version` 作為唯一版本來源（GUI 與 macOS `.app` 打包皆自動同步）。完整版本紀錄請見 [CHANGELOG.zh-TW.md](CHANGELOG.zh-TW.md)。

發布新版本：

```bash
# 先更新 CHANGELOG.md（與 CHANGELOG.zh-TW.md）並提交變更，再執行：
./scripts/release.sh 0.1.0 --bundle
```

## 授權條款

本專案採用 [MIT License](LICENSE) 開源授權。

## 尚未完成

- watcher 目前會在事件合併後重掃摘要，尚未落實逐檔 byte offset 與低頻補掃
- 快速面板目前由系統置中，尚未依 tray 與多螢幕邊界定位
- 跨 rollout 歷史圖表與開機自動啟動
- 1,000 threads／5,000 rollouts 的正式效能與長時間資源量測
