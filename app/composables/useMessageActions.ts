import type { Message } from '~/types/backend';

/**
 * What can be done to one message, with a failure told to the user: for the buttons above a
 * message and for the menu of its row in the list.
 */
export function useMessageActions() {
  const { t } = useI18n();
  const toast = useToast();
  const failed = useFailureToast();
  const history = useHistory();

  async function attempt(title: string, work: () => Promise<unknown>) {
    try {
      await work();
    } catch (error) {
      failed(title, error);
    }
  }

  return {
    toggleStar: (message: Message) =>
      attempt(t('messages.changeFailed'), () => history.setStarred(message, !message.starred)),
    toggleRead: (message: Message) =>
      attempt(t('messages.changeFailed'), () => history.setRead([message.id], !message.read)),
    /** Puts the text of the message on the clipboard. */
    copy: (message: Message) =>
      attempt(t('messages.copyFailed'), async () => {
        await backend('copy_text', { text: message.body });
        toast.add({ title: t('messages.copied'), icon: 'i-lucide-copy-check' });
      }),
    remove: (message: Message) => attempt(t('messages.deleteFailed'), () => history.remove(message))
  };
}
