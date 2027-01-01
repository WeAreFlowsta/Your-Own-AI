/**
 * Delete all memory: the dialog the Memory page's menu opens (the event
 * `DELETE_ALL_MEMORY_EVENT`). The dialog says what goes and what stays, place by place, and
 * asks for the word DELETE, because this cannot be undone. Nothing here
 * happens unless the person opens it.
 */
import { component$, useSignal, useVisibleTask$, $ } from '@builder.io/qwik';
import LiquidMetalButton from '../LiquidMetalButton';

interface Preview {
  items: number;
  subjects: number;
  notUsed: number;
}

/** Sent by the Memory page's menu: open the dialog. */
export const DELETE_ALL_MEMORY_EVENT = 'yoai-delete-all-memory';

const count = (n: number, one: string, many: string) => `${n} ${n === 1 ? one : many}`;

export const DeleteAllMemory = component$(() => {
  const open = useSignal(false);
  const preview = useSignal<Preview | null>(null);
  const withConversations = useSignal(false);
  const typed = useSignal('');
  const busy = useSignal('');
  const said = useSignal('');
  /** Work in copies of projects that goes with the conversations. */
  const going = useSignal('');

  const show = $(async () => {
    typed.value = '';
    said.value = '';
    withConversations.value = false;
    open.value = true;
    const { invoke } = await import('@tauri-apps/api/core');
    going.value = '';
    preview.value = await invoke<Preview>('memory_delete_all_preview').catch(() => null);
    const [{ getLocalCustomAis }, { conversationsOf, copiesGoingToo }] = await Promise.all([import('../../utils/localAiStorage'), import('../../utils/projectCopy')]);
    const keys = (await getLocalCustomAis().catch(() => [])).map((a) => a.agentPubKey).filter((k): k is string => !!k);
    going.value = await copiesGoingToo(await conversationsOf(keys));
  });

  const backUp = $(async () => {
    busy.value = 'backup';
    said.value = '';
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const r = await invoke<{ records?: number; skipped?: string }>('vault_backup_now');
      said.value = r.skipped ? `No backup was made: ${r.skipped}.` : 'Backed up to your Vault.';
    } catch (e) {
      said.value = `The backup could not be made just now. ${String(e)}`;
    }
    busy.value = '';
  });

  const go = $(async () => {
    if (typed.value.trim() !== 'DELETE' || busy.value) return;
    busy.value = 'delete';
    said.value = '';
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('memory_delete_all');
      if (withConversations.value) {
        // Every conversation of every AI, one by one, as deleting one does it.
        const [{ getLocalCustomAis }, { getConversationsCached, deleteConversation }] = await Promise.all([import('../../utils/localAiStorage'), import('../../utils/holochainTranscripts')]);
        const ais = await getLocalCustomAis().catch(() => []);
        const { copiesDeleted } = await import('../../utils/projectCopy');
        let done = 0;
        for (const ai of ais) {
          if (!ai.agentPubKey) continue;
          for (const c of await getConversationsCached(ai.agentPubKey)) {
            await deleteConversation((c as { agent_key?: string }).agent_key || ai.agentPubKey, c.hash).then(() => copiesDeleted(c.hash), () => undefined);
            done++;
            said.value = `Deleting conversations: ${done} so far.`;
          }
        }
      }
      open.value = false;
      window.dispatchEvent(new CustomEvent('yoai-memory-changed'));
    } catch (e) {
      said.value = `It could not be deleted just now. Nothing more was removed. ${String(e)}`;
    }
    busy.value = '';
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const ask = () => void show();
    window.addEventListener(DELETE_ALL_MEMORY_EVENT, ask);
    cleanup(() => window.removeEventListener(DELETE_ALL_MEMORY_EVENT, ask));
  });

  const p = preview.value;
  const choice = (on: boolean) =>
    `w-full text-left rounded-xl border px-4 py-3 ${on ? 'border-[var(--bg-button-primary)] bg-[var(--bg-dropdown)]' : 'border-[var(--border-subtle)] hover:border-[var(--border-input)]'}`;
  const small = 'mt-1 text-sm text-[var(--text-secondary)]';

  return (
    <>
      {open.value && (
        <div class="fixed inset-0 z-[70]" data-testid="delete-all-dialog">
          <div class="absolute inset-0 bg-black/60" onClick$={() => !busy.value && (open.value = false)} />
          <div class="absolute left-1/2 top-1/2 -translate-x-1/2 -translate-y-1/2 w-[560px] max-w-[92vw] max-h-[86vh] overflow-y-auto rounded-xl bg-[var(--bg-header-footer)] p-6 md:p-7 shadow-2xl">
            <h2 class="text-lg font-semibold text-[var(--text-primary)] font-varela">Delete all memory?</h2>
            <p class={small}>This cannot be undone here. Choose what goes.</p>

            <div class="mt-4 flex flex-col gap-2">
              <button type="button" class={choice(!withConversations.value)} data-testid="delete-all-memory-only" aria-pressed={!withConversations.value} onClick$={() => (withConversations.value = false)}>
                <div class="font-medium text-[var(--text-primary)]">Memory only</div>
                <div class={small} data-testid="delete-all-counts">
                  {p ? `All ${count(p.items, 'kept item', 'kept items')}, all ${count(p.subjects, 'subject', 'subjects')}, and the "Not used" list.` : 'Everything memory has kept, and the "Not used" list.'} Your conversations and
                  your rules stay, and your AIs can still search your conversations.
                </div>
              </button>
              <button type="button" class={choice(withConversations.value)} data-testid="delete-all-with-conversations" aria-pressed={withConversations.value} onClick$={() => (withConversations.value = true)}>
                <div class="font-medium text-[var(--text-primary)]">Memory and every conversation</div>
                <div class={small}>Everything above, and every conversation with every AI. Your rules and your AIs stay.</div>
              </button>
            </div>

            <ul class="mt-4 list-disc pl-5 space-y-1 text-sm text-[var(--text-secondary)]">
              <li>On this computer: deleted now.</li>
              <li>On your other devices: deleted when they next connect.</li>
              <li>In Vault backups made before today: still there. Restoring one of those would bring it back.</li>
              <li>What was already sent to an online AI cannot be taken back.</li>
            </ul>

            {withConversations.value && going.value && (
              <p class="mt-4 text-sm text-[var(--text-primary)]" data-testid="delete-all-copies">{going.value.trim()}</p>
            )}

            <label class="mt-5 block text-sm text-[var(--text-primary)]" for="delete-all-word">
              Type DELETE to go on
            </label>
            <input
              id="delete-all-word"
              type="text"
              autocomplete="off"
              class="mt-1 w-full px-3 py-2 rounded-lg bg-[var(--bg-input)] border border-[var(--border-input)] text-[var(--text-primary)] text-sm"
              data-testid="delete-all-word"
              value={typed.value}
              onInput$={(_, el) => (typed.value = el.value)}
            />
            {said.value && (
              <p class={small} data-testid="delete-all-said">
                {said.value}
              </p>
            )}

            <div class="mt-5 flex flex-wrap items-center justify-between gap-2">
              <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="delete-all-backup" disabled={!!busy.value} onClick$={backUp}>
                {busy.value === 'backup' ? 'Backing up...' : 'Back up to the Vault first'}
              </LiquidMetalButton>
              <div class="flex items-center gap-2">
                <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="delete-all-cancel" disabled={!!busy.value} onClick$={() => (open.value = false)}>
                  Cancel
                </LiquidMetalButton>
                <LiquidMetalButton variant="danger" class="px-4 py-2 text-sm" testId="delete-all-go" disabled={typed.value.trim() !== 'DELETE' || !!busy.value} onClick$={go}>
                  {busy.value === 'delete' ? 'Deleting...' : 'Delete all memory'}
                </LiquidMetalButton>
              </div>
            </div>
          </div>
        </div>
      )}
    </>
  );
});
