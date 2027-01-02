# 發布

> 狀態：2027-01-02。0.1.0 和 0.1.1 都是用這個流程發布的：release 建立了，文件網站也部署了。

發布只有一個觸發方式：推一個 `v` 開頭的版本標籤。推分支只會建置和測試，不會發布。

## 步驟

1. 改版本號。四個地方要一致（`package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock`），用腳本一次改完：

   ```bash
   pnpm release:version 0.1.1
   ```

   腳本同時在 `release-notes/0.1.1/` 建好每個語言一個空的說明檔。

2. 寫這一版的說明，**每個語言都要寫**（見下面的[版本說明](#版本說明)）。少一個語言，或檔案是空的，`pnpm test` 和 CI 都不會過。
3. 把說明填進文件網站的版本紀錄頁：

   ```bash
   pnpm docs:generate
   ```

   它會改寫 `site/content/` 裡兩個語言的 `4.help/2.releases.md`，一起提交。沒做的話 `pnpm test` 不會過（[site.md](site.md#版本紀錄頁)）。App 這一版有改到的行為，文件網站的頁面也在這時候一起改。

4. 提交，推上去，合併到 `main`，等 `main` 上的 CI 全部通過。`check-macos` 在其他分支上不跑，所以要看的是 `main` 那一次。
5. 在 `main` 的那個提交上打標籤並推送，標籤是 `v` 加版本號：

   ```bash
   git tag v0.1.1
   git push origin v0.1.1
   ```

6. CI 在標籤上重跑一次全部的工作，都通過後才發布。標籤和版本號不一致時，建置會直接失敗。發布成功之後，CI 接著把文件網站部署到 GitHub Pages。

## 版本說明

App 有幾種語言，版本說明就寫幾種（目前是英文和繁體中文）。使用者在「設定 › 關於」的版本紀錄裡，看到的是介面語言的那一份。

```text
release-notes/
  0.1.0/en.md       這一版有什麼新東西，英文
  0.1.0/zh-TW.md    同一件事，繁體中文
  install/en.md     怎麼安裝和更新，每一版都一樣
  install/zh-TW.md
```

- 檔名是語言代碼，和 `i18n/locales/` 裡的一樣。之後 App 多一種語言，這裡每一版也要多一個檔案，`scripts/release/notes.mjs` 也要加上那個語言的名稱。
- 內容是 Markdown。寫使用者看得到的改變，不寫內部的重構。
- 發布時 `scripts/release/notes.mjs` 把它們組成 GitHub release 的內文：每個語言一段，標題是語言的名稱，「有什麼新東西」的前後加上記號（`<!-- notes:zh-TW -->` 和 `<!-- /notes -->`），後面接安裝說明。GitHub 再在最後附上它自己產生的變更清單。
- App 靠那些記號找出自己語言的那一段（`app/utils/versions.ts` 的 `notesIn`）：沒有那個語言就用英文，沒有記號的 release（0.0.x）整篇顯示。安裝說明和 GitHub 的變更清單在記號外面，App 不顯示。
- **手動修改 release 的內文時要保留記號**，否則 App 會把整篇（每個語言）都顯示出來。
- 想先看組出來的樣子：`node scripts/release/notes.mjs <要寫到哪個檔案>`。

## CI 做了什麼

設定在 `.github/workflows/ci.yml`，腳本在 `scripts/release/`。

| 工作 | 內容 |
| --- | --- |
| `lint`、`core` | 畫面的 lint 和測試；核心對真的 ntfy 伺服器的測試 |
| `build` | 兩個平台各建置一次。macOS 用自簽憑證簽章，產生 DMG 和更新用的 `.app.tar.gz`；Windows 產生 NSIS 安裝檔，它同時也是更新檔。更新檔用更新金鑰簽章 |
| `check-macos` | 只在 `main` 和標籤上跑。在沒看過憑證的 macOS 15 和 26 上安裝 DMG，確認簽章有效、系統讓 App 啟動 |
| `docs` | 文件網站的型別檢查、建置和連結檢查（[site.md](site.md)） |
| `release` | 只在標籤上跑。把兩個平台的檔案集中起來，寫出 `latest.json`，把每個語言的版本說明組成內文，建立 GitHub release |
| `publish-docs` | 只在標籤上跑，排在 `release` 之後。把 `docs` 建好的網站部署到 GitHub Pages |

`latest.json` 是 App 檢查更新時讀的檔案：版本號，以及每個平台的更新檔網址和簽章。

需要的 secrets（只列名稱）：`MACOS_CERTIFICATE_BASE64`、`MACOS_CERTIFICATE_PASSWORD`、`TAURI_SIGNING_PRIVATE_KEY`、`TAURI_SIGNING_PRIVATE_KEY_PASSWORD`。憑證或更新金鑰遺失的話，已安裝的版本就收不到更新了：新的簽章它不認得。

## 預覽版和更新網址

App 檢查更新的網址寫在 `src-tauri/tauri.conf.json`：

```text
https://github.com/k90325248/ntfy-shuo/releases/latest/download/latest.json
```

`releases/latest` 指向最新一個「不是預覽版（pre-release）」的 release。已經安裝的驗證版（0.0.x）用的也是這個網址，而且改不了。所以一個 release 只要在 GitHub 上勾了預覽版，所有已安裝的版本都看不到它。

需求第 7 節說 1.0 之前的版本都是預覽版。做法是**不勾 GitHub 的預覽版**，改在 release 的標題寫「(preview)」，每個語言的安裝說明第一句也寫明（2026-12-30 決定，需求第 10 節）。另一個選項是把 `latest.json` 改放到別處（例如 GitHub Pages），但已安裝的驗證版仍然只會看舊網址，所以沒有採用。

手動建立或修改 release 時也一樣：不要勾「Set as a pre-release」。

## 發布之後要確認的

- Releases 頁面有 DMG、安裝檔、`.app.tar.gz` 和 `latest.json`。
- release 的內文每個語言各有一段。App 的「設定 › 關於」裡，這一版的說明是介面語言的那一段。
- 上面那個網址回傳的版本號是剛發布的版本。
- 文件網站的版本紀錄頁有這一版，兩個語言都有。`publish-docs` 失敗時版本還是發布了，只有網站沒更新，原因和補救在 [site.md](site.md#發布)。
- 兩個平台各拿一台裝著上一版的電腦，確認 App 發現新版本、裝得起來、裝完自己重新啟動，系統沒有再詢問。項目在[驗收清單](checklist-0.1.md)。

## 發布出問題時

- **建置失敗**：修好之後用新的版本號重來。不要移動已經推出去的標籤。
- **發布了有問題的版本**：發下一個修正版。把 release 刪掉或勾成預覽版，可以讓還沒更新的人不再收到它，但已經更新的人不會退回去。
