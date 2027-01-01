/** "Sign It" in an export's dialog: sign the saved file with the person's
 *  Flowsta identity. It can be ticked while their Vault runs unlocked. */
import { component$, useSignal, useTask$, type QRL } from "@builder.io/qwik";
import { invoke } from "@tauri-apps/api/core";

export const SignItChoice = component$<{ checked: boolean; onChange$: QRL<(sign: boolean) => void> }>(({ checked, onChange$ }) => {
  /** null = still checking. */
  const ready = useSignal<boolean | null>(null);
  // Drawn only inside an open dialog, so this never runs while the pages
  // are built.
  useTask$(() => {
    invoke<{ installed: boolean; unlocked: boolean }>("flowsta_vault_status")
      .then((s) => (ready.value = !!s.unlocked))
      .catch(() => (ready.value = false));
  });
  return (
    <>
      <p class="text-xs font-semibold uppercase tracking-wide text-[var(--text-muted)] mb-1">Sign It</p>
      <div class="mb-6">
        <label class={`flex items-start gap-3 text-sm text-[var(--text-secondary)] ${ready.value ? "cursor-pointer" : "opacity-60"}`}>
          <input type="checkbox" class="mt-0.5" data-testid="export-sign" checked={checked} disabled={!ready.value} onChange$={(_, el) => onChange$(el.checked)} />
          <span>
            Sign with your Flowsta identity. The signature is published to the Sign It network, so anyone can verify this exact file at flowsta.com. Uses 1 signature from your
            plan.
          </span>
        </label>
        {ready.value === false && <p class="text-xs text-[var(--text-muted)] mt-1.5 ml-7">Needs your Flowsta Vault running and unlocked.</p>}
      </div>
    </>
  );
});
