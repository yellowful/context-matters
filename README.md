# Context Matters

Context Matters 是 macOS 上的 Codex context 監看工具。它以唯讀方式解析本機 rollout，將同一 thread 的多份檔案合併，並顯示最新有效的 context 佔用估算。

## 技術架構

- **GPUI** + **`gpui-component`**（純 Rust、Metal GPU 加速原生 macOS 介面）
- **tray-icon**（macOS 選單列圖示、固定對話即時百分比、右鍵選單與快速面板）
- **rusqlite**（SQLite 摘要快取與偏好設定持久化）
- **notify**（檔案監聽，300ms debounce、2 秒最大等待）

## 已完成

- 自動偵測 `CODEX_HOME` 或 `~/.codex`，也可從設定透過原生目錄選擇器另選資料目錄
- 新舊 `session_meta` 相容、主對話／子代理分類、跨 rollout 合併
- 最新有效 `token_count`、未知／部分損壞狀態與超過窗口的顯示規則
- SQLite 摘要快取、來源與固定追蹤偏好
- 名稱、專案、路徑與完整 ID 搜尋（支援 `Cmd+K` 快速聚焦）
- 檔案 watcher（300ms debounce、2 秒最大等待）與手動重新掃描
- 主視窗、macOS 選單列、快速面板、明暗／系統外觀
- 去識別 fixtures 與 Rust 單元／整合測試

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

## 尚未完成

- watcher 目前會在事件合併後重掃摘要，尚未落實逐檔 byte offset 與低頻補掃
- 快速面板目前由系統置中，尚未依 tray 與多螢幕邊界定位
- P5 的跨 rollout 歷史圖表、明確 compaction 視圖、門檻提醒與開機啟動
- 1,000 threads／5,000 rollouts 的正式效能與長時間資源量測
