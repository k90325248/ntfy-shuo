import type { Autostart } from '~/types/backend';

/** Whether the app starts when the user logs in (docs/requirements.md §3.2, §9). */
export function useAutostart() {
  /** Unknown until the app has been asked. */
  const autostart = useState<Autostart | null>('autostart', () => null);

  async function refresh() {
    try {
      autostart.value = await backend<Autostart>('autostart');
    } catch {
      autostart.value = { enabled: false, available: false };
    }
  }

  async function set(enabled: boolean) {
    autostart.value = await backend<Autostart>('autostart_set', { enabled });
  }

  return { autostart, refresh, set };
}
