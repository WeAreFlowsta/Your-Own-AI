/**
 * Rules: what the person's AIs always follow. A rule is written here in
 * the person's own words, listed with the rest, and given to every AI
 * with every answer. Below: the offers the person declined.
 */
import { component$, useSignal, $ } from '@builder.io/qwik';
import { useNavigate } from '@builder.io/qwik-city';
import LiquidMetalButton from '../LiquidMetalButton';
import MemoryRowsPanel from '../MemoryRowsPanel';
import { DeclinedOffers } from './DeclinedOffers';
import { saveMemoryRow, newRow, personScope, projectScope } from '../../utils/memoryRows';
import { said } from '../../utils/said';
import { choosePageProject } from '../../utils/projectInstructions';
import type { MemoryProject } from '../../utils/memoryProject';

/** `project`: the project Memory is opened on. What its AIs follow is in its
 *  project instructions: one way in, no second list. */
export const RulesBoard = component$<{ project?: MemoryProject | null; ai?: { id: string; name: string } | null }>((props) => {
  const nav = useNavigate();
  const openInstructions = $(async () => {
    if (!props.project) return;
    choosePageProject(props.project.folder);
    await nav('/project-instructions/');
  });

  const draft = useSignal('');
  const refresh = useSignal(0);
  const failed = useSignal('');
  const saving = useSignal(false);

  const add = $(async () => {
    const text = draft.value.trim();
    if (!text || saving.value) return;
    saving.value = true;
    try {
      await saveMemoryRow(newRow(personScope, 'rule', text, { pinned: true }));
      draft.value = '';
      failed.value = '';
      refresh.value++;
    } catch (e) {
      failed.value = said("The rule could not be saved just now.", e);
    }
    saving.value = false;
  });

  return (
    <div class="flex flex-col gap-6" data-testid="rules-board">
      {props.ai && (
        // With an AI's face chosen: the rules that AI follows, first.
        <section class="bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]" data-testid="ai-rules">
          <h3 class="text-lg font-semibold text-[var(--text-primary)]">Rules {props.ai.name} follows</h3>
          <p class="mt-1 text-sm text-[var(--text-secondary)] mb-3">These are for {props.ai.name} only.</p>
          <MemoryRowsPanel aiId={props.ai.id} agentKey={props.ai.id} rulesHeading={`Rules ${props.ai.name} follows`} />
        </section>
      )}
      <section class="bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]">
        <h3 class="text-lg font-semibold text-[var(--text-primary)]">Everywhere</h3>
        <p class="mt-1 text-sm text-[var(--text-secondary)] mb-3">A rule is something your AIs always follow. Write it in your own words.</p>
        <div class="flex flex-wrap items-center gap-2 mb-5">
          <input
            type="text"
            class="flex-1 min-w-[220px] px-3 py-2 rounded-lg bg-[var(--bg-input)] border border-[var(--border-input)] text-[var(--text-primary)] text-sm"
            placeholder="For example: Always ask before sending anything"
            data-testid="rule-add"
            value={draft.value}
            onInput$={(_, el) => (draft.value = el.value)}
            onKeyDown$={(e) => e.key === 'Enter' && add()}
          />
          <LiquidMetalButton class="px-4 py-2 text-sm" testId="rule-add-save" onClick$={add} disabled={saving.value}>
            Add rule
          </LiquidMetalButton>
        </div>
        {failed.value && <p class="text-sm text-[var(--text-secondary)] mb-3">{failed.value}</p>}
        <MemoryRowsPanel scope={personScope} refresh={refresh.value} />
      </section>
      {props.project && (
        <section class="bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]" data-testid="project-rules">
          <div class="flex flex-wrap items-center justify-between gap-4">
            <div class="min-w-0">
              <h3 class="text-lg font-semibold text-[var(--text-primary)]">{props.project.name}</h3>
              <p class="mt-1 text-sm text-[var(--text-secondary)]">What your AIs follow only in this project.</p>
            </div>
            <LiquidMetalButton variant="secondary" class="px-4 py-2 text-sm" testId="project-rules-open" onClick$={openInstructions}>
              Project instructions
            </LiquidMetalButton>
          </div>
        </section>
      )}
      {props.project && (
        // What else Memory keeps about it: not rules, so by itself.
        <section class="bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)] [&:not(:has(div))]:hidden" data-testid="project-facts">
          <h3 class="mb-3 text-lg font-semibold text-[var(--text-primary)]">Also kept about {props.project.name}</h3>
          <MemoryRowsPanel scope={projectScope(props.project.id)} withoutRules />
        </section>
      )}
      <DeclinedOffers />
    </div>
  );
});
