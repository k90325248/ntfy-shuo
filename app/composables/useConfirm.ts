import { LazyConfirmModal } from '#components';

export interface Confirmation {
  title: string;
  description?: string;
  /** What the button that goes ahead says. */
  confirm: string;
  /** Whether going ahead destroys something. */
  destructive?: boolean;
}

let modal: ReturnType<typeof createModal> | undefined;

function createModal() {
  return useOverlay().create(LazyConfirmModal);
}

/** Asks the user before something that cannot be taken back. Resolves to whether they went ahead. */
export function useConfirm() {
  modal ??= createModal();
  const asked = modal;
  return async (confirmation: Confirmation): Promise<boolean> => (await asked.open(confirmation)) === true;
}
