import { component$, useSignal, useVisibleTask$ } from '@builder.io/qwik';

const OPTIONS = [
  { id: 'auto', label: 'Auto', hint: 'The stronger model wins, here or there' },
  { id: 'device', label: 'This computer', hint: 'Never the server' },
  { id: 'server', label: 'Your server', hint: 'Whenever it answers and its window holds the work' },
];

/**
 * Settings > Routing, "Your server": who does one kind of offline work
 * when the person's own server is connected. One row for chat
 * (`chatServerPref`) and one for project work (`projectServerPref`); the
 * router reads the store mirror.
 */
export const ServerPrefRow = component$<{ storageKey: 'chatServerPref' | 'projectServerPref'; title: string }>(({ storageKey, title }) => {
  const pref = useSignal('auto');

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    pref.value = localStorage.getItem(storageKey) || 'auto';
  });

  return (
    <div class="mt-3" data-testid={`server-pref-${storageKey}`}>
      <div class="text-sm font-semibold text-[var(--text-primary)] mb-1.5">{title}</div>
      <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
        {OPTIONS.map((opt) => (
          <button
            key={opt.id}
            type="button"
            data-testid={`server-pref-${storageKey}-${opt.id}`}
            onClick$={async () => {
              pref.value = opt.id;
              localStorage.setItem(storageKey, opt.id);
              try {
                const { Store } = await import('@tauri-apps/plugin-store');
                const store = await Store.load('settings.json');
                await store.set(storageKey, opt.id);
                await store.save();
              } catch {
                /* the store mirror is best-effort */
              }
            }}
            class={`text-left rounded-xl p-3 border transition-colors ${
              pref.value === opt.id
                ? 'bg-[var(--bg-button-primary)] text-[var(--text-button-primary)] border-[var(--border-subtle)]'
                : 'bg-[var(--bg-main)] text-[var(--text-primary)] border-[var(--border-subtle)] hover:opacity-90'
            }`}
            aria-pressed={pref.value === opt.id}
          >
            <div class="font-semibold text-sm">{opt.label}</div>
            <div class={`text-xs mt-1 ${pref.value === opt.id ? '' : 'text-[var(--text-secondary)]'}`}>{opt.hint}</div>
          </button>
        ))}
      </div>
    </div>
  );
});
