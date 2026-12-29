import { component$, useSignal, useVisibleTask$, type QRL, type Signal } from '@builder.io/qwik';

const LEAN = [
  { id: 'speed', label: 'Prefer fastest', hint: 'The quickest model that does the job' },
  { id: 'balanced', label: 'Balanced', hint: 'The best model that still runs well' },
  { id: 'quality', label: 'Prefer strongest', hint: 'The most capable model, even if slower' },
];

const PLACE = [
  { id: 'auto', label: 'Auto', hint: 'The stronger wins' },
  { id: 'device', label: 'This computer', hint: 'Never the server' },
  { id: 'server', label: 'Your server', hint: 'Whenever it answers' },
];

const pressed = 'bg-[var(--bg-button-primary)] text-[var(--text-button-primary)] border-[var(--border-subtle)]';
const idle = 'bg-[var(--bg-main)] text-[var(--text-primary)] border-[var(--border-subtle)] hover:opacity-90';

/**
 * Settings > Routing, "On your own hardware": what Recommended leans
 * toward among the downloaded models, and, with a server of the person's
 * own connected, whether a job that stays on their hardware runs here or
 * there. The one place choice is kept for chat and for project work
 * (`chatServerPref`, `projectServerPref`); a job's own choice in "Where
 * each job runs" wins over it.
 */
export const RoutingOwnHardware = component$<{
  lean: Signal<string>;
  setLean$: QRL<(value: 'speed' | 'balanced' | 'quality') => void>;
  server: boolean;
}>((p) => {
  const place = useSignal('auto');

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    place.value = localStorage.getItem('chatServerPref') || 'auto';
  });

  return (
    <div data-testid="routing-own-hardware">
      <h3 class="text-lg font-semibold text-[var(--text-primary)]">On your own hardware</h3>
      <p class="text-sm text-[var(--text-secondary)] mt-1 mb-3">What Recommended leans toward among the models you have downloaded.</p>
      <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
        {LEAN.map((opt) => (
          <button
            key={opt.id}
            type="button"
            data-testid={`lean-${opt.id}`}
            onClick$={() => p.setLean$(opt.id as 'speed' | 'balanced' | 'quality')}
            class={`text-left rounded-xl p-3 border transition-colors min-h-[44px] ${p.lean.value === opt.id ? pressed : idle}`}
            aria-pressed={p.lean.value === opt.id}
          >
            <div class="font-semibold text-sm">{opt.label}</div>
            <div class={`text-xs mt-1 ${p.lean.value === opt.id ? '' : 'text-[var(--text-secondary)]'}`}>{opt.hint}</div>
          </button>
        ))}
      </div>
      {p.server && (
        <div class="mt-4 pt-4 border-t border-[var(--border-subtle)]" data-testid="routing-your-server">
          <div>
            <div class="text-sm font-semibold text-[var(--text-primary)]">This computer or your server</div>
            <div class="text-xs text-[var(--text-secondary)] mt-0.5">When a job stays on your own hardware. If the server stops answering, work carries on here</div>
          </div>
          <div class="grid grid-cols-1 sm:grid-cols-3 gap-2 mt-3">
            {PLACE.map((opt) => (
              <button
                key={opt.id}
                type="button"
                data-testid={`server-pref-chatServerPref-${opt.id}`}
                onClick$={async () => {
                  place.value = opt.id;
                  localStorage.setItem('chatServerPref', opt.id);
                  localStorage.setItem('projectServerPref', opt.id);
                  try {
                    const { Store } = await import('@tauri-apps/plugin-store');
                    const store = await Store.load('settings.json');
                    await store.set('chatServerPref', opt.id);
                    await store.set('projectServerPref', opt.id);
                    await store.save();
                  } catch {
                    /* the store mirror is best-effort */
                  }
                }}
                class={`text-left rounded-xl p-3 border transition-colors min-h-[44px] ${place.value === opt.id ? pressed : idle}`}
                aria-pressed={place.value === opt.id}
              >
                <div class="font-semibold text-sm">{opt.label}</div>
                <div class={`text-xs mt-1 ${place.value === opt.id ? '' : 'text-[var(--text-secondary)]'}`}>{opt.hint}</div>
              </button>
            ))}
          </div>
        </div>
      )}
    </div>
  );
});
