---
seo:
  title: ntfy 的桌面客戶端
  description: Ntfy Shuo 是 ntfy 的桌面客戶端，支援 macOS 和 Windows。一直連著你的伺服器，每則訊息跳一則通知，並把訊息留在可以搜尋的歷史裡。
---

::u-page-hero
#title
把 ntfy 放上桌面

#description
Ntfy Shuo 是 [ntfy](https://ntfy.sh) 的桌面客戶端，支援 macOS 和 Windows。它一直連著你的伺服器，每則訊息跳一則通知，並把訊息留在可以搜尋的歷史裡。

#links
  :::u-button
  ---
  size: xl
  to: /zh-tw/getting-started/installation
  trailing-icon: i-lucide-arrow-right
  ---
  安裝
  :::

  :::u-button
  ---
  size: xl
  color: neutral
  variant: subtle
  to: /zh-tw/getting-started/introduction
  ---
  有哪些功能
  :::
::

::u-page-section
#title
功能

#description
Ntfy Shuo 目前是預覽版：1.0 之前的版本已經可以使用，但還沒做完，用法之後可能會改。它與 ntfy 官方無關。

#default
  :::div{class="grid gap-6 md:grid-cols-2 lg:grid-cols-3"}
    ::::u-page-card
    ---
    icon: i-lucide-server
    title: 同時連多台伺服器
    to: /zh-tw/usage/servers
    ---
    ntfy.sh 或自己架設的都行。可以用帳號密碼或 access token 登入，也可以不登入。斷線會自己重連，並補上中間漏掉的訊息。
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-bell-ring
    title: 系統通知
    to: /zh-tw/usage/notifications
    ---
    每則訊息跳一則通知，帶訊息的圖片和按鈕。發送端更新、清除或刪除訊息時，通知跟著變。
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-history
    title: 可以搜尋的歷史
    to: /zh-tw/usage/messages
    ---
    已讀和未讀、星號、全文搜尋、依優先級和時間篩選、Markdown、附件。訊息預設保留 30 天，可以調整。
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-app-window
    title: 常駐
    to: /zh-tw/usage/background
    ---
    選單列或系統匣的圖示顯示連線狀態和未讀。關掉視窗不會結束 App，也可以設定登入時自動啟動。
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-refresh-cw
    title: 你同意才更新
    to: /zh-tw/getting-started/updating
    ---
    App 會自己檢查有沒有新版本並提醒。你按下之前，不會下載也不會安裝。
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-shield-check
    title: 不收集資料
    to: /zh-tw/security/privacy
    ---
    App 只連你的伺服器、GitHub（檢查更新），以及訊息裡圖片和附件的位址。沒有別的。
    ::::
  :::
::
