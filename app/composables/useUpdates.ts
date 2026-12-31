import type { BackendEvent, UpdateStatus } from '~/types/backend';

/**
 * What the app knows about a newer version of itself (docs/requirements.md §9). The app looks by
 * itself, at its start and every six hours; installing is the user's to ask for.
 */
export function useUpdates() {
  /** Unknown until the app has been asked. */
  const status = useState<UpdateStatus | null>('updates', () => null);

  async function refresh() {
    try {
      status.value = await backend<UpdateStatus>('update_status');
    } catch {
      // In a plain browser there is no app to ask.
    }
  }

  /** Looks now. A look that fails says so in the status, not by throwing. */
  async function check() {
    status.value = await backend<UpdateStatus>('update_check');
  }

  /** Downloads and installs the newer version. The app starts again when it is done. */
  async function install() {
    await backend('update_install');
  }

  function handle(event: BackendEvent) {
    if (event.type === 'update') status.value = event.status;
  }

  return { status, refresh, check, install, handle };
}
