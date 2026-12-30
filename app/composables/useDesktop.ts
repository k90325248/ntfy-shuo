import { invoke, isTauri } from '@tauri-apps/api/core';
import { getCurrentWindow } from '@tauri-apps/api/window';

export type DesktopPlatform = 'macos' | 'windows' | 'browser';

/** The window the page runs in: which system draws it and how it is shown. */
export function useDesktop() {
  /** False in a plain browser, where the pages run during interface development. */
  const native = useState('desktop-native', () => false);
  const platform = useState<DesktopPlatform>('desktop-platform', () => 'browser');
  const maximized = useState('desktop-maximized', () => false);
  const fullscreen = useState('desktop-fullscreen', () => false);

  async function action(name: 'minimize' | 'toggleMaximize' | 'close') {
    if (!native.value) return;
    const window = getCurrentWindow();
    await window[name]();
    if (name === 'toggleMaximize') maximized.value = await window.isMaximized();
  }

  return { native, platform, maximized, fullscreen, action };
}

/** Fills in `useDesktop`'s state and keeps it current. Called once, by the layout. */
export function useDesktopSetup() {
  const desktop = useDesktop();
  let unlisten: (() => void) | undefined;
  let disposed = false;

  onMounted(async () => {
    desktop.native.value = isTauri();
    if (!desktop.native.value) return;
    desktop.platform.value = await invoke<DesktopPlatform>('desktop_platform');
    const window = getCurrentWindow();
    async function sync() {
      const [maximized, fullscreen] = await Promise.all([window.isMaximized(), window.isFullscreen()]);
      if (disposed) return;
      desktop.maximized.value = maximized;
      desktop.fullscreen.value = fullscreen;
    }
    const stop = await window.onResized(() => void sync());
    if (disposed) return stop();
    unlisten = stop;
    await sync();
  });
  onBeforeUnmount(() => {
    disposed = true;
    unlisten?.();
  });
}
