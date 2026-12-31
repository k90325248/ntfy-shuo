import { isTauri } from '@tauri-apps/api/core';
import { Menu, type PredefinedMenuItemOptions } from '@tauri-apps/api/menu';

// A right click shows a menu only where the app has one. The webview's own menu (back, reload) is
// never shown: the page is the app, not a document. The rows of sources and of messages and the
// links in a text bring their menus themselves (UContextMenu); text gets the system's editing
// commands from here, which work on the selection and keep the field's own undo history.
export default defineNuxtPlugin((nuxtApp) => {
  // A plain browser keeps its own menu.
  if (!isTauri()) return;
  const i18n = nuxtApp.$i18n;

  /** The menus that were built, by what is in them and in which language. */
  const menus = new Map<string, Promise<Menu>>();
  function menuFor(commands: PredefinedMenuItemOptions['item'][]) {
    const key = `${i18n.locale.value}:${commands.join()}`;
    let menu = menus.get(key);
    if (!menu) {
      const texts = {
        Cut: i18n.t('edit.cut'),
        Copy: i18n.t('edit.copy'),
        Paste: i18n.t('edit.paste'),
        SelectAll: i18n.t('edit.selectAll')
      } as Record<string, string>;
      menu = Menu.new({ items: commands.map((item) => ({ item, text: texts[item as string] })) });
      menus.set(key, menu);
      void menu.catch(() => menus.delete(key));
    }
    return menu;
  }

  /** The latest right click: a menu that took its time to build is not shown for an older one. */
  let latest = 0;
  async function show(commands: PredefinedMenuItemOptions['item'][], stillWanted: () => boolean) {
    const click = ++latest;
    try {
      const menu = await menuFor(commands);
      if (click === latest && stillWanted()) await menu.popup();
    } catch (error) {
      // The keyboard still does all of it.
      console.warn('the editing menu could not be shown', error);
    }
  }

  const textTypes = ['text', 'search', 'email', 'url', 'tel', 'password', 'number'];

  // Heard last, on the way up: a menu of the app's own has taken the click by then, which shows in
  // the click's default being prevented. Such a menu opens only for a click nobody has prevented, so
  // this must not come before it.
  function onContextMenu(event: MouseEvent) {
    const taken = event.defaultPrevented;
    event.preventDefault();
    latest++;
    const target = event.target;
    if (taken || !(target instanceof HTMLElement)) return;

    // A field to type in: what its state allows. A password does not leave its field.
    if (target instanceof HTMLInputElement || target instanceof HTMLTextAreaElement) {
      if (target.disabled) return;
      if (target instanceof HTMLInputElement && !textTypes.includes(target.type)) return;
      const secret = target instanceof HTMLInputElement && target.type === 'password';
      const commands: PredefinedMenuItemOptions['item'][] = [];
      if (!target.readOnly && !secret) commands.push('Cut');
      if (!secret) commands.push('Copy');
      if (!target.readOnly) commands.push('Paste');
      if (commands.length) commands.push('Separator');
      commands.push('SelectAll');
      target.focus({ preventScroll: true });
      void show(commands, () => target.isConnected && document.activeElement === target);
      return;
    }

    // Text that is selected, when the click is on it: it can be copied.
    const selection = window.getSelection();
    if (selection && !selection.isCollapsed && selection.containsNode(target, true)) {
      void show(['Copy'], () => !window.getSelection()?.isCollapsed);
    }
  }

  document.addEventListener('contextmenu', onContextMenu);

  let disposed = false;
  function dispose() {
    if (disposed) return;
    disposed = true;
    document.removeEventListener('contextmenu', onContextMenu);
    for (const menu of menus.values()) {
      void menu
        .then(async (built) => {
          await Promise.allSettled((await built.items()).map((item) => item.close()));
          await built.close();
        })
        .catch(() => {});
    }
    menus.clear();
  }
  nuxtApp.vueApp.onUnmount(dispose);
  import.meta.hot?.dispose(dispose);
});
