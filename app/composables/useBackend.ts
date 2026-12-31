import { invoke, isTauri } from '@tauri-apps/api/core';
import type { BackendError, BackendEvent } from '~/types/backend';

/** The name of the bus the app's events travel on. */
export const BACKEND_EVENTS = 'backend-event';

/** Hears what the app says happened, for as long as the component that asks is there. */
export function useBackendEvents(listener: (event: BackendEvent) => void) {
  useEventBus<BackendEvent>(BACKEND_EVENTS).on(listener);
}

function isBackendError(error: unknown): error is BackendError {
  return typeof error === 'object' && error !== null && 'kind' in error && 'detail' in error;
}

/** Any failure as a `BackendError`, whatever was thrown. */
export function asBackendError(error: unknown): BackendError {
  return isBackendError(error) ? error : { kind: 'unknown', detail: String(error) };
}

/**
 * Calls one of the app's commands (src-tauri/src/commands.rs). It fails with a `BackendError`,
 * in a plain browser too, where there is no app to call.
 */
export async function backend<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  if (!isTauri()) throw { kind: 'noBackend', detail: 'the pages are not running inside the app' } as BackendError;
  try {
    return await invoke<T>(command, args);
  } catch (error) {
    throw asBackendError(error);
  }
}

/** Says what went wrong, in the user's language. */
export function useErrorText() {
  const { t, te } = useI18n();
  return (error: unknown) => {
    const { kind } = asBackendError(error);
    return te(`errors.${kind}`) ? t(`errors.${kind}`) : t('errors.unknown');
  };
}

/** Tells the user that something they asked for failed. */
export function useFailureToast() {
  const toast = useToast();
  const errorText = useErrorText();
  return (title: string, error: unknown) =>
    toast.add({ title, description: errorText(error), color: 'error', icon: 'i-lucide-circle-alert' });
}

/** Opens a web page or a mail address with the system's app for it. */
export function useOpenLink() {
  const { t } = useI18n();
  const failed = useFailureToast();
  return async (link: string) => {
    try {
      await backend('open_link', { link });
    } catch (error) {
      failed(t('errors.linkTitle'), error);
    }
  };
}
