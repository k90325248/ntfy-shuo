import { isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { BackendEvent, OpenRequest } from '~/types/backend';

// Passes on what the app says happened (src-tauri/src/backend.rs) to whatever shows it.
export default defineNuxtPlugin(() => {
  if (!isTauri()) return;
  const history = useHistory();
  const router = useRouter();
  const events = useEventBus<BackendEvent>(BACKEND_EVENTS);
  events.on(useSources().handle);
  events.on(history.handle);
  events.on(useGaps().handle);
  events.on(useUpdates().handle);

  /**
   * Shows what a press on a notification, or on the menu of the app's icon, asked for. The app keeps
   * the request until it is fetched: the press may be what started the app, before there was a
   * window to tell.
   */
  async function followOpenRequest() {
    try {
      const request = await backend<OpenRequest | null>('open_request_take');
      if (!request) return;
      // What is asked for is not to appear behind a dialog.
      dismissDialogs();
      if (request.kind === 'settings') return void (await navigateTo('/settings'));
      if (request.kind === 'update') return void (await navigateTo({ path: '/settings', query: { tab: 'about' } }));
      // Already at the messages: no step that back would only return to the same from.
      if (router.currentRoute.value.path !== '/') await navigateTo('/');
      if (request.kind === 'message') await history.open(request.messageId);
      else history.show({ kind: 'subscription', subscriptionId: request.subscriptionId });
    } catch {
      // Without a history to read there is nothing to show.
    }
  }
  events.on((event) => {
    if (event.type === 'openRequested') void followOpenRequest();
  });

  void listen<BackendEvent>('backend-event', ({ payload }) => events.emit(payload)).then(followOpenRequest);
});
