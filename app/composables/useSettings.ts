import type { Settings } from '~/types/backend';

/** The settings that are the same for every server and topic. */
export function useSettings() {
  const settings = useState<Settings>('settings', () => ({
    retentionDays: 30,
    externalImages: true,
    disconnectNotice: true
  }));
  const loaded = useState('settings-loaded', () => false);

  async function refresh() {
    try {
      settings.value = await backend<Settings>('settings');
    } catch {
      // The defaults stand until the app can be asked.
    } finally {
      loaded.value = true;
    }
  }

  async function save(change: Partial<Settings>) {
    const next = { ...settings.value, ...change };
    await backend('settings_set', { settings: next });
    settings.value = next;
  }

  return { settings, loaded, refresh, save };
}
