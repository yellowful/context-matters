# Context Matters

Context Matters 是 macOS 上的 Codex context 監看工具。它以唯讀方式解析本機 rollout，將同一 thread 的多份檔案合併，並顯示最新有效的 context 佔用估算。

## 已完成

- Tauri 2、React 19、TypeScript、Vite、Tailwind CSS 4 與 Lucide React 應用程式骨架
- 自動偵測 `CODEX_HOME` 或 `~/.codex`，也可從設定另選資料目錄
- 新舊 `session_meta` 相容、主對話／子代理分類、跨 rollout 合併
- 最新有效 `token_count`、未知／部分損壞狀態與超過窗口的顯示規則
- SQLite 摘要快取、來源與固定追蹤偏好
- 名稱、專案、路徑與完整 ID 搜尋
- 檔案 watcher（300ms debounce、2 秒最大等待）與手動重新掃描
- 主視窗、選單列、快速面板、關閉後常駐、明暗／系統外觀
- 去識別 fixtures、Rust 與前端測試、本機未簽章 DMG

## 開發

需求：macOS、Node.js 24+、npm 11+、Rust 1.92+。

```bash
npm install
npm run tauri -- dev
```

驗證：

```bash
npm run typecheck
npm test
npm run build
cargo fmt --manifest-path src-tauri/Cargo.toml -- --check
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml
```

## 本機安裝包

Apple Silicon 的未簽章測試 DMG 位於 `src-tauri/target/release/bundle/dmg/Context Matters_0.1.0_aarch64.dmg`。此建置只供本機驗證；對外發佈前仍需 Developer ID 簽章、公證與乾淨環境測試。

## 尚未完成

- watcher 目前會在事件合併後重掃摘要，尚未落實逐檔 byte offset 與低頻補掃
- 快速面板目前由系統置中，尚未依 tray 與多螢幕邊界定位
- P5 的跨 rollout 歷史圖表、明確 compaction 視圖、門檻提醒與開機啟動
- 1,000 threads／5,000 rollouts 的正式效能與長時間資源量測

