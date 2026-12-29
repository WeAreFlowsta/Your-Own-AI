import { $, component$, Slot, useSignal, useVisibleTask$, type Signal } from '@builder.io/qwik';
import { LuChevronDown } from '@qwikest/icons/lucide';
import { JOBS, JOB_KEYS, carriedOver, changedJobs, choiceOf, chosenLine, recommendedLine, writesFor, type JobDef, type JobId } from '../utils/routingJobs';

type Model = { id: string; display_name: string };

/** One setting, where the page reads it and where the router does. */
async function keep(writes: Record<string, string>) {
  for (const [key, value] of Object.entries(writes)) {
    if (value) localStorage.setItem(key, value);
    else localStorage.removeItem(key);
  }
  try {
    const { Store } = await import('@tauri-apps/plugin-store');
    const store = await Store.load('settings.json');
    for (const [key, value] of Object.entries(writes)) await store.set(key, value);
    await store.save();
  } catch {
    /* the store mirror is best-effort */
  }
}

/**
 * Settings > Routing, "Where each job runs": one list of jobs, chat and
 * project work, each on Recommended, an online model, this computer or
 * the person's server. Closed until asked for: most people never open it.
 * The Health questions row is the page's own picker, passed in.
 */
export const RoutingJobs = component$<{
  entitled: boolean;
  projects: boolean;
  server: boolean;
  hasLocal: boolean;
  dial: string;
  recommended: Record<string, string>;
  chatModels: Signal<Model[]>;
  searchModels: Signal<Model[]>;
  toolModels: Signal<Model[]>;
}>((p) => {
  const open = useSignal(false);
  const menu = useSignal<JobId | null>(null);
  const choices = useSignal<Record<string, string>>({});

  const read = $(() => {
    const next: Record<string, string> = {};
    for (const j of JOBS) {
      next[j.id] = choiceOf(j.placeKey ? localStorage.getItem(j.placeKey) : null, j.onlineKey ? localStorage.getItem(j.onlineKey) : null);
    }
    choices.value = next;
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async () => {
    // The two switches from before this list, carried into it once.
    const carried = carriedOver({
      thrifty: localStorage.getItem('routingProjectThrifty'),
      helpers: localStorage.getItem('routingProjectDeviceSubagents'),
      lead: localStorage.getItem('routingPlaceLead'),
      reading: localStorage.getItem('routingPlaceReading'),
      hands: localStorage.getItem('routingPlaceHands'),
    });
    if (Object.keys(carried).length) await keep(carried);
    await read();
  }, { strategy: 'document-ready' });

  const choose = $(async (job: JobDef, choice: string) => {
    menu.value = null;
    const writes = writesFor(job, choice);
    // With no plan there is one chat row: it speaks for hard questions too.
    if (!p.entitled && job.id === 'everyday') {
      const hard = JOBS.find((j) => j.id === 'hard')!;
      Object.assign(writes, writesFor(hard, choice));
    }
    await keep(writes);
    await read();
  });

  const reset = $(async () => {
    await keep(Object.fromEntries(JOB_KEYS.map((k) => [k, ''])));
    await read();
  });

  const nameOf = (id: string): string => {
    const bare = id.replace(/^online:/, '');
    const all = [...p.chatModels.value, ...p.toolModels.value, ...p.searchModels.value];
    return all.find((m) => m.id === id || m.id.replace(/^online:/, '') === bare)?.display_name ?? bare;
  };
  const rec = (slot: string): string => {
    const id = p.recommended[slot];
    return id ? nameOf(id) : 'the recommended model';
  };
  const labelOf = (job: JobDef, choice: string): string => {
    if (!choice) return job.id === 'plan' ? 'Same as leading the work' : 'Recommended';
    if (choice === 'device') return 'This computer';
    if (choice === 'server') return 'Your server';
    if (choice === 'lead') return "The lead's model";
    return nameOf(choice);
  };

  // With no plan: chat is one row, and the live web has no row.
  const shown = JOBS.filter((j) => {
    if (j.group === 'projects' && !p.projects) return false;
    if (!p.entitled && (j.id === 'hard' || j.id === 'fresh' || j.id === 'plan')) return false;
    return true;
  });
  const changed = changedJobs(choices.value, shown.map((j) => j.id));
  const lineVals = { entitled: p.entitled, dial: p.dial, rec, server: p.server };

  const row = (job: JobDef) => {
    const choice = choices.value[job.id] ?? '';
    const label = !p.entitled && job.id === 'everyday' ? 'Chat questions' : job.label;
    const hint = !p.entitled && job.id === 'everyday' ? 'Everything you ask in a conversation' : job.hint;
    const models = !p.entitled ? [] : job.models === 'chat' ? p.chatModels.value : job.models === 'search' ? p.searchModels.value : job.models === 'tools' ? p.toolModels.value : [];
    const item = (value: string, text: string, sub?: string) => (
      <button
        key={value || 'recommended'}
        type="button"
        data-testid={`job-${job.id}-pick-${value ? value.replace(/^online:/, '') : 'recommended'}`}
        onClick$={() => choose(job, value)}
        class={`block w-full text-left px-3 py-2 text-sm hover:bg-[var(--bg-card)] transition-colors ${
          choice === value ? 'text-[var(--text-primary)] font-medium' : 'text-[var(--text-secondary)]'
        }`}
      >
        {text}
        {sub && <span class="block text-xs font-normal text-[var(--text-muted)]">{sub}</span>}
      </button>
    );
    const group = (text: string) => (
      <div class="px-3 pt-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-[var(--text-muted)] border-t border-[var(--border-subtle)] mt-1">{text}</div>
    );
    const ownHardware = !!job.placeKey && (p.hasLocal || p.server);
    return (
      <div key={job.id} data-testid={`job-${job.id}`} class="flex flex-col sm:flex-row sm:items-start gap-2 sm:gap-6 py-3.5 border-t border-[var(--border-subtle)]">
        <div class="flex-1 min-w-0">
          <div class="text-sm font-semibold text-[var(--text-primary)]">{label}</div>
          <div class="text-xs text-[var(--text-secondary)] mt-0.5">{hint}</div>
        </div>
        <div class="relative shrink-0 sm:w-[21rem]">
          <button
            type="button"
            data-testid={`job-${job.id}-choice`}
            onClick$={() => { menu.value = menu.value === job.id ? null : job.id; }}
            class="flex items-center justify-between gap-2 w-full min-h-[44px] px-3.5 py-2 rounded-xl text-sm bg-[var(--bg-main)] text-[var(--text-primary)] border border-[var(--border-subtle)] hover:opacity-90 focus:outline-none"
          >
            <span class="truncate">{labelOf(job, choice)}</span>
            <LuChevronDown class="w-4 h-4 text-[var(--text-muted)] flex-shrink-0" />
          </button>
          <div class="text-xs text-[var(--text-muted)] mt-1" data-testid={`job-${job.id}-line`}>
            {choice ? chosenLine(job, choice) : recommendedLine(job.id, lineVals)}
          </div>
          {menu.value === job.id && (
            <>
              <div class="fixed inset-0 z-40" onClick$={() => { menu.value = null; }} />
              <div class="absolute right-0 top-[48px] w-full max-h-80 overflow-y-auto z-50 rounded-lg bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] shadow-xl py-1">
                {item('', job.id === 'plan' ? 'Same as leading the work' : 'Recommended', recommendedLine(job.id, lineVals))}
                {job.models !== 'none' && group('Online')}
                {job.models !== 'none' && models.map((m) => item(m.id, m.display_name))}
                {job.models !== 'none' && !p.entitled && (
                  <div class="px-3 py-2 text-sm text-[var(--text-muted)]">
                    Needs a plan. <a href="/online-models" class="text-[var(--text-link)] hover:underline">See online models</a>
                  </div>
                )}
                {job.helper && p.entitled && group('Online')}
                {job.helper && p.entitled && item('lead', "The lead's model")}
                {ownHardware && group('Your own hardware, free')}
                {ownHardware && p.hasLocal && item('device', 'This computer')}
                {ownHardware && p.server && item('server', 'Your server')}
              </div>
            </>
          )}
        </div>
      </div>
    );
  };

  const chat = shown.filter((j) => j.group === 'chat');
  const projects = shown.filter((j) => j.group === 'projects');
  const groupTitle = (text: string) => <div class="text-[11px] font-semibold uppercase tracking-wider text-[var(--text-muted)] mt-4 mb-1">{text}</div>;

  return (
    <div data-testid="routing-jobs">
      <h3 class="text-lg font-semibold text-[var(--text-primary)]">Where each job runs</h3>
      {!open.value ? (
        <div class="flex items-center justify-between gap-4 mt-1">
          <p class="text-sm text-[var(--text-secondary)]" data-testid="routing-jobs-summary">
            {changed === 0 ? 'Every job is on Recommended.' : changed === 1 ? '1 job is set by you. The rest are on Recommended.' : `${changed} jobs are set by you. The rest are on Recommended.`}
          </p>
          <button
            type="button"
            data-testid="routing-jobs-open"
            onClick$={() => { open.value = true; }}
            class="shrink-0 min-h-[44px] px-4 py-2 rounded-full text-sm border border-[var(--border-subtle)] bg-[var(--bg-main)] text-[var(--text-primary)] hover:opacity-90"
          >
            Choose for each job
          </button>
        </div>
      ) : (
        <>
          <p class="text-sm text-[var(--text-secondary)] mt-1">
            {p.entitled
              ? 'Recommended picks the best place for the job and follows new models as they arrive. Any job can go to an online model, this computer or your server.'
              : p.server
                ? 'Everything runs on your own hardware, chat and project work, with no plan needed. Any job can go to this computer or your server.'
                : 'Everything runs on this computer, chat and project work, with no plan needed.'}
          </p>
          {groupTitle('Chat')}
          {chat.map(row)}
          <Slot name="health" />
          {projects.length > 0 && groupTitle('Projects')}
          {projects.map(row)}
          <div class="flex justify-end pt-4 border-t border-[var(--border-subtle)]">
            <button
              type="button"
              data-testid="routing-jobs-reset"
              disabled={changed === 0}
              onClick$={reset}
              class="min-h-[44px] px-4 py-2 rounded-full text-sm border border-[var(--border-subtle)] bg-[var(--bg-main)] text-[var(--text-primary)] hover:opacity-90 disabled:opacity-50"
            >
              Put every job back on Recommended
            </button>
          </div>
          <p class="text-xs text-[var(--text-muted)] mt-3">
            This list is for AIs set to Auto. An AI set to Offline Only skips any online choice here and uses your own hardware. An AI you gave one model always uses that model.
          </p>
          <Slot />
        </>
      )}
    </div>
  );
});
