[English](antigravity-context-window.md) | 繁體中文

# Antigravity Context Window 資訊取得原理

## 結論：是 Gemini 官方提供的嗎？

**不是透過 Gemini 官方 API 查詢的，也不完全是官方直接提供的欄位。**

本專案採用的是「**讀取 Antigravity 本機日誌 + 專案內建模型對照表推算**」的方式：

| 資訊 | 來源 | 是否為官方直接提供 |
| :--- | :--- | :--- |
| 已用 Token (`input_tokens` / `cache_read_tokens` / `output_tokens`) | Antigravity 本機產生的 `transcript.jsonl` | 來自 Antigravity 內部日誌（非公開 API） |
| 模型名稱 (`model`) | Antigravity 本機產生的 `transcript.jsonl` | 來自 Antigravity 內部日誌（非公開 API） |
| **Context Window 上限 (`context_window`)** | 本專案 `context_window_for_model()` 硬編碼映射表 | **否**，由本專案依 `model` 名稱前綴自行推算 |
| 使用率與剩餘量 (`estimated_percent` / `estimated_remaining`) | 本專案依上述兩者計算 | **否**，由本專案計算 |

---

## 整體流程

```mermaid
flowchart TD
    A["定位 Antigravity 根目錄<br/>(ANTIGRAVITY_HOME 或 ~/.gemini/antigravity)"] --> B["掃描與監控 brain/ 目錄<br/>(notify watcher)"]
    B --> C["尋找每個對話的<br/>brain/&lt;conversation_id&gt;/.system_generated/logs/transcript.jsonl"]
    C --> D["逐行解析 JSONL<br/>(忽略未換行的不完整尾行)"]
    D --> E{"entry.type"}
    E -- "USER_INPUT" --> F["擷取首筆標題<br/>(&lt;USER_REQUEST&gt; 內第一行，最多 60 字)"]
    E -- "PLANNER_RESPONSE" --> G["讀取 model 與 token 欄位<br/>used = input_tokens + cache_read_tokens + output_tokens"]
    G --> H["查表推算 context_window<br/>context_window_for_model(model)"]
    H --> I["保留最新一筆候選紀錄<br/>(依 created_at，相同則比檔案 offset)"]
    I --> J["計算使用率與剩餘量<br/>percent = used / window * 100<br/>remaining = window - used"]
    J --> K["決定資料品質 (Quality)<br/>Available / Partial / Unknown"]
```

---

## 詳細實作說明

相關程式碼位於：
- `src/sources/mod.rs`（預設路徑偵測與監控目錄）
- `src/sources/antigravity.rs`（掃描、解析、推算邏輯）

### 1. 資料目錄偵測與檔案位置

1. 透過 `detect_default_root(SourceKind::Antigravity)` 尋找根目錄：
   - 優先讀取環境變數 `ANTIGRAVITY_HOME`
   - 若未設定，則使用 `~/.gemini/antigravity`
   - 驗證該目錄下必須存在 `brain/` 子目錄
2. 執行期間會使用 `notify` 遞迴監控 `brain/` 目錄的檔案變更。
3. 掃描時會遍歷 `brain/` 下所有非隱藏（不以 `.` 開頭）的子目錄，並讀取：
   ```text
   <root>/brain/<conversation_id>/.system_generated/logs/transcript.jsonl
   ```

### 2. 解析 `transcript.jsonl` 與計算已用 Token

`scan_transcript()` 會逐行讀取 JSONL 檔案：
- **安全處理寫入中檔案**：若最後一行沒有換行符號 `\n`，視為尚未寫完而直接忽略，避免誤判損壞。
- **篩選 `PLANNER_RESPONSE` 事件**：
  - 必要欄位：`input_tokens`（若缺少則跳過該筆）
  - 選用欄位：`cache_read_tokens`（預設 `0`）、`output_tokens`（預設 `0`）、`model`
  - 計算方式：
    ```text
    used_tokens = input_tokens + cache_read_tokens + output_tokens
    ```
- **取最新狀態**：每個對話只保留最新的一筆 `UsageCandidate`（優先比較 `created_at` 時間戳，若相同則取檔案中 byte offset 較大者）。

### 3. Context Window 上限推算規則

由於 `transcript.jsonl` 並未記錄模型的 Context Window 上限，本專案在 `context_window_for_model(model: &str)` 中以小寫前綴比對方式推算：

| 模型前綴 / 規則 | 推算的 Context Window |
| :--- | ---: |
| `gemini-*` | `1,000,000` |
| `claude-*`（名稱包含 `1m`） | `1,000,000` |
| `claude-*`（其他） | `200,000` |
| `gpt-4.1*` | `1,047,576` |
| `gpt-4o*` | `128,000` |
| `gpt-5*` | `400,000` |
| `o1*` / `o3*` / `o4*` | `200,000` |
| 其他未知模型 | `None`（無法計算使用率） |

### 4. 資料品質 (`Quality`) 判定

```mermaid
flowchart LR
    A{"解析過程中是否出現<br/>無效 JSON 行？"} -- "是" --> P["Quality::Partial"]
    A -- "否" --> B{"used_tokens 與<br/>context_window 皆有值？"}
    B -- "是" --> AV["Quality::Available"]
    B -- "否" --> U["Quality::Unknown"]
```

---

## 限制與注意事項

1. **非公開格式風險**：`transcript.jsonl` 位於 `.system_generated/logs/`，屬於 Antigravity 內部實作細節，若未來 Antigravity 變更路徑或欄位名稱，解析器需同步更新。
2. **硬編碼上限限制**：若未來推出不同 Context Window 大小的新模型（例如 2M 的 Gemini 或新型號），需手動更新 `src/sources/antigravity.rs` 中的 `context_window_for_model()`。
3. **Token 計算為近似值**：`used_tokens` 直接加總 `input_tokens + cache_read_tokens + output_tokens`，實際模型端的 Context 計算方式可能因快取或系統提示處理而略有差異。
