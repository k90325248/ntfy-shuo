# Ntfy Shuo

[ntfy](https://ntfy.sh) 的桌面客戶端，支援 macOS 和 Windows：一直連著你的伺服器，每則訊息跳一則通知，並把訊息留在可以搜尋的歷史裡。

[English](README.md) · [文件網站](https://k90325248.github.io/ntfy-shuo/)

> **狀態：預覽版。** 1.0 之前的版本已經可以使用，但還沒做完，用法之後可能會改。

Ntfy Shuo 與 ntfy 官方無關。

## 功能

- **伺服器**：可以同時連多台，[ntfy.sh](https://ntfy.sh) 或自己架設的都行。登入方式有帳號密碼、access token，也可以不登入。每台伺服器一條連線，斷線會自己重連，並補上中間漏掉的訊息。
- **通知**：帶訊息的圖片和按鈕（開連結、送 HTTP 請求、複製文字）。發送端更新、清除或刪除訊息時，通知跟著變。
- **歷史**：已讀和未讀、星號、全文搜尋、依優先級和時間篩選、Markdown、附件。訊息預設保留 30 天，可以調整。
- **常駐**：選單列（macOS）或系統匣（Windows）的圖示顯示連線狀態和未讀。關掉視窗不會結束 App，也可以設定登入時自動啟動。
- **更新**：App 會自己檢查有沒有新版本並提醒。你按下之後才會安裝。
- 繁體中文和英文，跟著系統語言。

還沒有的：通知規則（勿擾時段、門檻、提示音）、發送訊息、macOS 桌面小工具。這些排在接下來的版本。

## 系統需求

| | 系統 | 實測過的環境 |
| --- | --- | --- |
| macOS | 14 以上，Apple Silicon | 人工測試只有 macOS 27；macOS 15 和 26 只有自動檢查 |
| Windows | 10 或 11，x64 | 人工測試 Windows 11 |

自動檢查是在一台沒看過這個 App 的機器上安裝，確認系統讓它啟動。那裡沒有人看畫面。

## 安裝

從 [Releases](https://github.com/k90325248/ntfy-shuo/releases/latest) 下載最新版本。

Ntfy Shuo 沒有向 Apple 或 Microsoft 購買簽章，所以第一次開啟時系統會先詢問。只會問這一次，之後更新不會再問。

### macOS

1. 打開 `.dmg`，把 Ntfy Shuo 拖進「應用程式」。
2. 打開 Ntfy Shuo。macOS 會說無法驗證這個 App，不讓它開啟。
3. 打開**系統設定 › 隱私權與安全性**，往下捲到**安全性**，在 Ntfy Shuo 那一行按**強制打開**，再用密碼或 Touch ID 確認。
4. App 詢問時，允許它顯示通知。

### Windows

1. 執行 `-setup.exe`。出現 Microsoft Defender SmartScreen 時，按**其他資訊**，再按**仍要執行**。
2. 安裝不需要系統管理員權限，只裝給你自己的帳號。
3. Windows 可能會把 App 的圖示收在系統匣的隱藏圖示裡。把它拖到時鐘旁邊，就會一直看得到。

第一次啟動時，App 會帶你加入伺服器、訂閱主題、設定通知和登入時自動啟動。

## 更新

App 在啟動時和每 6 小時檢查一次有沒有新版本。有的話會跳一則通知，標題列也會出現按鈕；到**設定 › 關於**按**下載並安裝**，裝好後 App 會自己重新啟動。每一個更新檔在安裝前都會先核對簽章。

## 安全與隱私

- **不收集使用資料。** App 只連你加入的伺服器、GitHub（檢查更新、讀取版本紀錄），以及收到的訊息裡圖片和附件的位址。沒有別的。
- **登入資訊。** 密碼會馬上換成 access token，不會存下來。token 在 Windows 存在認證管理員（Credential Manager），在 macOS 存在一個加密檔，金鑰和那台 Mac 綁在一起。這個檔案防的是副本外洩，例如備份；擋不住以你的身分執行的惡意程式。
- **訊息**存在你的電腦上，沒有加密，靠系統帳號和磁碟加密保護。
- **通知上的按鈕。** 訊息可以帶一個按鈕，按下後對任何位址送出 HTTP 請求，包含你的內部網路。在任何人都能發訊息的主題上，陌生人可以準備好這樣的按鈕等你按。請只訂閱你信任發送者的主題，或用存取控制保護自己的主題。
- **外部圖片。** 載入圖片時，圖片所在的伺服器會看到你的 IP。可以在設定 › 一般關掉。
- **`http://` 的伺服器**所有內容都不加密，包含登入資訊。加入這種伺服器時 App 會警告。
- **沒有付費簽章。** macOS 版用這個專案自己的憑證簽章，macOS 不信任它，但它讓 App 在每個版本之間保持同一個身分。Windows 安裝檔沒有簽章。兩者都是 GitHub Actions 從這個 repo 建置的。

發現安全問題的話，請用 [GitHub 的安全性通報](https://github.com/k90325248/ntfy-shuo/security/advisories/new)私下回報。

## 移除

先到設定 › 一般關掉**登入時自動啟動**；想撤銷 App 的 access token 的話，也在設定裡把伺服器移除。然後：

- **macOS**：從選單列的圖示結束 App，把它丟進垃圾桶，再刪掉 `~/Library/Application Support/com.k90325248.ntfy-shuo`。
- **Windows**：從**設定 › 應用程式**解除安裝。歷史在 `%LOCALAPPDATA%\com.k90325248.ntfy-shuo`。

## 自己建置

需要 Node 24、pnpm、Rust（stable），macOS 還需要 Xcode 的命令列工具。

```bash
pnpm install
pnpm tauri dev      # 執行
pnpm tauri build    # 建置
pnpm run lint && pnpm test
pnpm run ntfy:start && pnpm run test:core   # 用 Docker 裡真的 ntfy 伺服器測核心
```

開發版的資料和安裝版分開放，在 macOS 上發不出通知，也不會自己更新。

## 文件

安裝和使用的說明在[文件網站](https://k90325248.github.io/ntfy-shuo/)，有繁體中文和英文。下面是開發用的文件。

- [需求](docs/requirements.md)和 [0.1 的計畫](docs/plan-0.1.md)
- 設計：[核心](docs/core.md)、[視窗和殼](docs/app.md)、[通知](docs/notifications.md)
- [發布](docs/release.md)和[文件網站](docs/site.md)
- [驗證版紀錄](docs/verification.md)：0.1 之前，確認不買簽章做不做得到

## 授權

[MIT](LICENSE)
