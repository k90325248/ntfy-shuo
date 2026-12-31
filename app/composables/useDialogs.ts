/** The name of the bus the request to give way travels on. */
const DIALOGS_DISMISSED = 'dialogs-dismissed';

/**
 * Has every open dialog give way, as if it had been cancelled. For when the app takes the user
 * somewhere else without being asked from the window: a press on a notification, or the menu of
 * the app's icon. What was asked for would otherwise appear behind the dialog.
 */
export function dismissDialogs() {
  useEventBus<undefined>(DIALOGS_DISMISSED).emit();
}

/**
 * Has `close` called when the dialogs are to give way, for as long as the dialog that asks is
 * there. A dialog that is in the middle of something leaves the call unanswered: what it started
 * is not dropped, and what comes of it is still shown.
 */
export function onDialogsDismissed(close: () => void) {
  useEventBus<undefined>(DIALOGS_DISMISSED).on(close);
}
