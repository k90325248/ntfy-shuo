---
seo:
  title: A desktop client for ntfy
  description: Ntfy Shuo is a desktop client for ntfy on macOS and Windows. It stays connected to your servers, shows a notification for each message, and keeps a history you can search.
---

::u-page-hero
#title
ntfy on your desktop

#description
Ntfy Shuo is a desktop client for [ntfy](https://ntfy.sh) on macOS and Windows. It stays connected to your servers, shows a notification for each message, and keeps the messages in a history you can search.

#links
  :::u-button
  ---
  size: xl
  to: /en/getting-started/installation
  trailing-icon: i-lucide-arrow-right
  ---
  Install
  :::

  :::u-button
  ---
  size: xl
  color: neutral
  variant: subtle
  to: /en/getting-started/introduction
  ---
  What it does
  :::
::

::u-page-section
#title
What it does

#description
Ntfy Shuo is a preview: versions before 1.0 can be used, are not finished, and may still change how things work. It is not affiliated with ntfy.

#default
  :::div{class="grid gap-6 md:grid-cols-2 lg:grid-cols-3"}
    ::::u-page-card
    ---
    icon: i-lucide-server
    title: Several servers
    to: /en/usage/servers
    ---
    ntfy.sh or your own, signed in with a password, with an access token, or not at all. A lost connection comes back by itself and brings what was missed.
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-bell-ring
    title: System notifications
    to: /en/usage/notifications
    ---
    Every message shows as a notification, with its image and its buttons. When the sender updates, clears or deletes a message, the notification follows.
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-history
    title: A history you can search
    to: /en/usage/messages
    ---
    Read and unread, stars, full-text search, filters by priority and time, Markdown and attachments. Messages are kept for 30 days unless you choose otherwise.
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-app-window
    title: Stays running
    to: /en/usage/background
    ---
    An icon in the menu bar or the system tray shows the connection and what is unread. Closing the window does not quit the app, and it can start when you log in.
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-refresh-cw
    title: Updates itself, when you say so
    to: /en/getting-started/updating
    ---
    The app looks for newer versions and tells you. Nothing is downloaded or installed until you ask.
    ::::

    ::::u-page-card
    ---
    icon: i-lucide-shield-check
    title: Nothing collected
    to: /en/security/privacy
    ---
    The app connects to your servers, to GitHub for updates, and to the images and files your messages point to. Nothing else.
    ::::
  :::
::
