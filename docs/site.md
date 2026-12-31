# 文件網站

> 狀態：2026-12-31。網站和 CI 寫好了，本機建置、檢查都通過，也在瀏覽器裡看過；還沒有推上去，CI 和部署都還沒跑過。第一次部署前要先改 GitHub 的兩個設定（見[發布](#發布)）。

給使用者看的說明放在文件網站：安裝、使用、安全與隱私、常見問題、版本紀錄，繁體中文和英文各一份。網址是 `https://k90325248.github.io/ntfy-shuo/`。README 留簡短的版本，設計文件還是放在 `docs/`。

網站用 [Docus](https://docus.dev)（Nuxt UI 加 Nuxt Content）。它是這個 repo 裡的第二個 Nuxt 專案，放在 `site/`，和 App 共用根目錄的套件，跟著同一個版本一起發布。

## 指令

| 指令 | 做什麼 |
| --- | --- |
| `pnpm docs:dev` | 在 `http://localhost:3220` 邊改邊看 |
| `pnpm docs:generate` | 產生靜態檔，放在 `site/.output/public` |
| `pnpm docs:check` | 檢查產生出來的網站：站內連結指到的小節存在，沒有兩個網址顯示同一頁 |
| `pnpm docs:typecheck` | 檢查網站自己的 TypeScript 和 Vue 檔的型別 |
| `pnpm docs:preview` | 在 `http://localhost:3221/ntfy-shuo/` 看產生出來的網站，和 GitHub Pages 一樣放在子路徑底下 |

要看發布之後的樣子，照 CI 的設定建置再預覽：

```bash
NUXT_APP_BASE_URL=/ntfy-shuo/ NITRO_PRESET=github_pages pnpm docs:generate
pnpm docs:preview
```

## 結構

| 位置 | 內容 |
| --- | --- |
| `site/nuxt.config.ts` | 語言、網址，以及和 Docus 預設不同的設定 |
| `site/app/app.config.ts` | 標題、GitHub 連結、顏色 |
| `site/app/app.css` | 品牌色，和 App 的是同一組 |
| `site/app/components/` | 蓋掉 Docus 的元件：標誌、頁尾的文字，以及拿掉「複製頁面」選單 |
| `site/app/plugins/base-path.ts` | 把子路徑補進頁面的 `og:url` 和各語言的對應網址 |
| `site/modules/root-page.ts` | 寫出網站根目錄的那一頁：依瀏覽器的語言轉到中文或英文 |
| `site/modules/release-notes.ts` | 把 `release-notes/` 填進版本紀錄頁 |
| `site/content/<語言>/` | 頁面，一個語言一個資料夾（`en`、`zh-tw`） |
| `site/public/icon.svg` | 標誌，和 `design/app-icon.svg` 相同 |

## 寫頁面

- **兩個語言的頁面要一樣多**，檔名也一樣。少一頁，語言切換就沒有地方可去；`pnpm test` 會檢查。App 的行為改了，兩個語言一起改。
- 檔名前面的數字只決定順序，不會出現在網址裡：`2.usage/1.servers.md` 的網址是 `/zh-tw/usage/servers`。分類的名稱和圖示寫在資料夾裡的 `.navigation.yml`。
- **頁面要放在分類的資料夾裡**，不要直接放在語言資料夾底下（首頁 `index.md` 除外）。有多個語言時，Docus 把「語言後面只有一段」的網址都顯示成首頁。`pnpm docs:check` 會抓到這種情況。
- **站內連結要寫完整的路徑，連語言一起寫**，例如 `/zh-tw/usage/servers#登入方式`。Docus 不會替連結加上語言。連到不存在的頁面，建置會失敗；連到不存在的小節，由 `pnpm docs:check` 檢查。
- 介面上的名稱照 App 的翻譯檔（`i18n/locales/`）寫，用粗體。
- 提示框用 `::note`、`::tip`、`::warning`。

## 版本紀錄頁

`4.help/2.releases.md` 的標題和開頭是手寫的，標記那一行（`<!-- release-notes: … -->`）以下的內容，每次建置或啟動網站時從 `release-notes/` 重新寫入。同一份說明也用在 GitHub release 和 App 的「設定 › 關於」（[release.md](release.md#版本說明)），所以不用再寫第三次。

- 要改某一版的說明，改 `release-notes/<版本>/<語言>.md`，不要改頁面裡標記以下的部分。
- 這兩頁放在 repo 裡，「編輯此頁」才有檔案可以開。說明改了而頁面沒有跟著重寫時，`pnpm test` 會失敗：跑一次 `pnpm docs:generate`，把頁面一起提交。
- 某一版少了哪個語言的說明，網站建置會直接失敗。

## 發布

網站描述的是使用者下載得到的那一版，所以跟著版本一起發布。

| 情況 | 做法 |
| --- | --- |
| 每次推送 | CI 的 `docs` 檢查型別、建置、檢查連結。不部署 |
| 發布版本（推 `v` 開頭的標籤） | `release` 成功之後，`publish-docs` 把同一次建置的結果部署到 GitHub Pages |
| 只改了頁面 | 到 GitHub 的 Actions 手動執行 **Docs**（`.github/workflows/docs.yml`），部署所選分支上的網站。App 還沒發布的改動如果也寫進頁面了，先不要這樣做 |

建置的步驟只寫在一個地方（`.github/actions/build-docs`），兩個流程共用。

第一次部署前，要在 GitHub 的 repo 設定裡做兩件事：

1. **Settings › Pages › Build and deployment** 的 Source 選 **GitHub Actions**。
2. **Settings › Environments › github-pages › Deployment branches and tags** 加一條標籤規則 `v*`。這個環境預設只讓預設分支部署，從標籤部署會被擋下，訊息是「not allowed to deploy to github-pages due to environment protection rules」。

第二項沒做的話，版本本身還是會發布，只有網站沒有更新。補上規則後重跑失敗的那個工作，或手動執行 Docs。

## 和 Docus 預設不同的地方

| 項目 | 做法 | 原因 |
| --- | --- | --- |
| 連結預覽圖 | 關掉（`ogImage.enabled`） | Docus 畫的圖沒有中文字型，中文頁面的字會變成一排方框 |
| 「複製頁面」選單 | 拿掉 | 一半的項目需要伺服器；網址以斜線結尾時，連到 Markdown 的連結也是壞的 |
| MCP | 關掉 | 靜態檔沒有伺服器可以回應 |
| `robots.txt` | 不產生 | 它只在網域的根目錄有效，這個網站不在根目錄 |
| `og:url` 和各語言的對應網址 | 外掛補上子路徑 | Docus 算這些網址時沒有算進子路徑 |
| 連到不存在的頁面 | 建置失敗（`failOnError`） | Docus 預設放行 |

## 還沒做的

- 頁面裡沒有截圖。
- 沒有連結預覽圖：要做的話需要帶中文字型的版面。
