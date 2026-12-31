import type { ReleaseHistory } from '~/types/backend';

/**
 * The versions that have been published (docs/requirements.md §3.9), as GitHub lists them. The app
 * reads the list when the settings ask for it and keeps it for six hours.
 */
export function useReleaseHistory() {
  /** Unknown until the app has been asked. */
  const history = useState<ReleaseHistory | null>('release-history', () => null);
  const loading = useState('release-history-loading', () => false);

  /** Asks the app for the list; with `refresh`, the app asks GitHub anew. */
  async function load(refresh = false) {
    if (loading.value) return;
    loading.value = true;
    try {
      history.value = await backend<ReleaseHistory>('release_history', { refresh });
    } catch (error) {
      // What was read before stays; in a plain browser there is no app to ask.
      history.value = {
        releases: history.value?.releases ?? [],
        fetchedAt: history.value?.fetchedAt ?? null,
        failure: asBackendError(error).detail
      };
    } finally {
      loading.value = false;
    }
  }

  return { history, loading, load };
}
