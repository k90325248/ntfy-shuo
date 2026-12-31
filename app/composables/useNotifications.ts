import type { NotificationPermission } from '~/types/backend';

/** Whether the system shows the app's notifications, and what the user can do about it. */
export function useNotifications() {
  /** Unknown until the app has been asked. */
  const permission = useState<NotificationPermission | null>('notification-permission', () => null);

  async function refresh() {
    try {
      permission.value = await backend<NotificationPermission>('notification_permission');
    } catch {
      permission.value = 'unavailable';
    }
  }

  /** Has macOS ask the user. It asks once only: after a "no", the system's settings are the way. */
  async function allow() {
    permission.value = await backend<NotificationPermission>('notification_allow');
  }

  /** Shows a notification that is about nothing. macOS asks for permission first, if it has not yet. */
  async function sendTest() {
    try {
      await backend('notification_test');
    } finally {
      await refresh();
    }
  }

  async function openSystemSettings() {
    await backend('notification_settings_open');
  }

  return { permission, refresh, allow, sendTest, openSystemSettings };
}
