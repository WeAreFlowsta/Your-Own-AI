/**
 * The Map: what memory has kept, by subject. Circles sized by how much each
 * subject holds, lines between subjects that come up together, a ring that
 * says who can use it. About you is always there, from the first day. The
 * same content is one press away as a list, and pressing a subject shows
 * what it holds.
 */
import { useMoreMemoryControls } from '../../utils/memoryMore';
import { component$, useSignal, useVisibleTask$, $, noSerialize, type NoSerialize, type QRL } from '@builder.io/qwik';
import { useNavigate } from '@builder.io/qwik-city';
import LiquidMetalButton from '../LiquidMetalButton';
import { PLACE_OPENS_PAST, ago, audienceWords, countWords, findFolderNotes, givenGroups, groupWords, linkWords, loadFolderMap, loadGroupConversations, loadMap, noteSubjects, NOTE, renameSubject, subjectWords, type FolderMapData, type FolderNote, type MapConversation, type MapGroup, type MapSubject, type MemoryMapData } from '../../utils/memoryMap';
import type { MapHandle } from '../../utils/memoryMapDraw';
import type { KeptItem } from '../../utils/memoryKeep';
import { dayOf } from '../../utils/memoryKeep';
import { broughtInFrom } from '../../utils/toolImports';
import { NoteRow } from './NoteRow';
import type { RuleInProject } from '../../utils/projectInstructions';

interface Ai {
  id: string;
  name: string;
  founding: string;
}

const LIVE = ['current', 'open', 'done'];
/** About you, as it stands before memory has been read. */
const ABOUT_YOU_FIRST: MapSubject = { id: 'sub-about-you', ids: ['sub-about-you'], name: 'About you', nameAccepted: true, kind: 'about_you', project: null, items: 0, open: 0, audience: 'all', lastKept: 0, lastCameUp: null, title: null, first: null, last: null };
const PANEL_ITEMS = 6;
/** A group's circle is named by the group's id behind this. */
const GROUP = 'group:';
const GROUP_CONVERSATIONS = 30;

/** A folder of documents or a skill an AI was given: what it is and who has it. */
const GivenAbout = component$<{ group: MapGroup }>((props) => {
  const nav = useNavigate();
  const g = props.group;
  const who = g.who ?? [];
  return (
    <>
      <h3 class="text-lg font-varela text-[var(--text-primary)]" data-testid="map-given-name">{g.name}</h3>
      <p class="text-sm text-[var(--text-secondary)]" data-testid="map-given-words">
        {g.kind === 'folder' ? `A folder of documents. ${groupWords(g)} read from it.` : 'A skill: instructions an AI reads when the work calls for it.'}
      </p>
      {g.detail && <p class="text-sm text-[var(--text-secondary)] break-words" data-testid="map-given-detail">{g.detail}</p>}
      <p class="text-sm text-[var(--text-secondary)]" data-testid="map-given-who">
        {g.audience === 'all' ? 'All your AIs have it.' : who.length > 0 ? `Only ${who.join(', ')} ${who.length === 1 ? 'has' : 'have'} it.` : 'None of your AIs has it.'}
      </p>
      {g.kind === 'skill' && (
        <button type="button" data-testid="map-given-open" onClick$={async () => { await nav('/add-ons/skills/'); }} class="self-start bg-transparent border-none p-0 text-sm text-[var(--text-secondary)] underline underline-offset-2 cursor-pointer hover:text-[var(--text-primary)]">
          Open Skills
        </button>
      )}
    </>
  );
});

/** The conversations a pressed group stands for: each opens in the record. */
const GroupConversations = component$<{ name: string; words: string; one?: boolean; list: MapConversation[] | null; all: boolean; onAll$: QRL<() => void> }>((props) => {
  const nav = useNavigate();
  const trouble = useSignal('');
  const open = $(async (c: MapConversation) => {
    trouble.value = '';
    try {
      const { getLocalCustomAis } = await import('../../utils/localAiStorage');
      const ai = (await getLocalCustomAis().catch(() => [])).find((a) => a.agentPubKey === c.agentKey);
      sessionStorage.setItem('memory-ai-id', ai?.id ?? '');
      sessionStorage.setItem('memory-agent-key', c.agentKey);
      sessionStorage.setItem('record-conversation', c.hash);
      sessionStorage.removeItem('record-seq');
      await nav('/memory/');
    } catch (e) {
      trouble.value = `The record could not be opened just now. ${String(e)}`;
    }
  });
  const list = props.list ?? [];
  const shown = props.all ? list : list.slice(0, GROUP_CONVERSATIONS);
  return (
    <>
      <h3 class="text-lg font-varela text-[var(--text-primary)]" data-testid="map-group-name">{props.name}</h3>
      <p class="text-sm text-[var(--text-secondary)]" data-testid="map-group-words">{props.one ? 'A conversation. Your AIs can find what was said in it.' : `${props.words}. Your AIs can find what was said in them.`}</p>
      <div class="flex flex-col" data-testid="map-group-conversations">
        {props.list === null && <p class="text-sm text-[var(--text-secondary)]">Reading...</p>}
        {shown.map((c) => (
          <button
            key={c.hash}
            type="button"
            data-testid="map-group-conversation"
            data-hash={c.hash}
            onClick$={() => open(c)}
            class="w-full bg-transparent border-none border-b border-[var(--border-subtle)] px-0 py-2 text-left cursor-pointer hover:text-[var(--text-primary)]"
          >
            <span class="block text-sm text-[var(--text-primary)] break-words">{c.title?.trim() || 'A conversation'}</span>
            <span class="block text-xs text-[var(--text-secondary)]">{dayOf(c.startedAt / 1000)}{c.aiName ? ` · ${c.aiName}` : ''}</span>
          </button>
        ))}
      </div>
      {!props.all && list.length > shown.length && (
        <button type="button" data-testid="map-group-all" onClick$={props.onAll$} class="self-start bg-transparent border-none p-0 text-sm text-[var(--text-secondary)] underline underline-offset-2 cursor-pointer hover:text-[var(--text-primary)]">
          Show all {list.length.toLocaleString('en-US')}
        </button>
      )}
      {trouble.value && <p class="text-sm text-[var(--text-secondary)]">{trouble.value}</p>}
    </>
  );
});

/** `aiId`: the AI whose view is shown (its id on this device), chosen with
 *  the faces above the Map; absent or "you" for all the person's AIs. */
export const MemoryMapBoard = component$<{ aiId?: string; project?: { id: string; name: string } | null; onProject$?: QRL<(id: string) => void> }>((props) => {
  const data = useSignal<MemoryMapData | null>(null);
  const failed = useSignal('');
  const ais = useSignal<Ai[]>([]);
  const viewAi = useSignal('');
  const viewProject = useSignal('');
  /** The subjects gathered under "Earlier" are the ones shown. */
  const viewEarlier = useSignal(false);
  /** A place conversations came from, opened into its own map. */
  const viewPlace = useSignal<{ id: string; name: string } | null>(null);
  /** A project opened from its circle, with the name its circle had: a
   *  project known only by its conversations has no other name here. */
  const entered = useSignal<{ id: string; name: string } | null>(null);
  /** The folders of documents and the skills the view's AIs were given. */
  const given = useSignal<MapGroup[]>([]);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const founding = track(() => viewAi.value);
    const known = track(() => ais.value);
    const view = founding ? (known.find((a) => a.founding === founding)?.id ?? null) : null;
    if (founding && !view) return;
    const [{ corpusFolders }, { listSkills }, { getLocalCustomAis }] = await Promise.all([import('../../utils/corpus'), import('../../utils/skills'), import('../../utils/localAiStorage')]);
    const [folders, skills, all] = await Promise.all([corpusFolders().catch(() => []), listSkills(), getLocalCustomAis().catch(() => [])]);
    const active = all.filter((a) => a.status === 'active').map((a) => ({ id: a.id, name: a.name, skills: Array.isArray(a.skills) ? a.skills : [] }));
    given.value = givenGroups(folders, skills, active, view);
  });
  /** A folder of documents opened into its own map: the folder, the note
   *  at its center (none: its most-linked notes), and what was read. */
  const viewFolder = useSignal<MapGroup | null>(null);
  const folderCenter = useSignal<string | null>(null);
  const folderMap = useSignal<FolderMapData | null>(null);
  const noteQuery = useSignal('');
  const noteFound = useSignal<FolderNote[]>([]);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const folder = track(() => viewFolder.value);
    const center = track(() => folderCenter.value);
    if (!folder) return void (folderMap.value = null);
    try {
      const map = await loadFolderMap(folder.id.slice('folder:'.length), center);
      if (viewFolder.value?.id === folder.id && folderCenter.value === center) folderMap.value = map;
    } catch (e) {
      failed.value = String(e);
    }
  });
  /** The conversations of the group that is pressed. */
  const groupConvs = useSignal<MapConversation[] | null>(null);
  const groupAll = useSignal(false);
  /** Documents the AI in view was given (every document, for all the AIs). */
  const documents = useSignal(0);
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const founding = track(() => viewAi.value);
    const known = track(() => ais.value);
    const id = founding ? known.find((a) => a.founding === founding)?.id : undefined;
    if (founding && !id) return;
    const { corpusDocuments } = await import('../../utils/corpus');
    documents.value = (await corpusDocuments(id).catch(() => [])).length;
  });
  const mode = useSignal<'map' | 'list'>('map');
  const selected = useSignal<string | null>(null);
  const held = useSignal<KeptItem[]>([]);
  // The search box (one of the further controls): the words typed, and
  // every kept item, read when the first word is typed.
  const moreControls = useMoreMemoryControls();
  const query = useSignal('');
  const everything = useSignal<KeptItem[] | null>(null);
  // "Who can use this" for a whole subject (one of the further controls):
  // the choice is given to every item in it.
  const subjectSharing = useSignal(false);
  const subjectBusy = useSignal(false);
  const shareSubject = $(async (audience: Record<string, unknown>) => {
    if (subjectBusy.value) return;
    subjectBusy.value = true;
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      for (const i of held.value) {
        if (i.item.source?.kind === 'document') continue;
        await invoke('memory_item_change', { id: i.id, edit: { do: 'audience', audience } });
      }
      subjectSharing.value = false;
      window.dispatchEvent(new CustomEvent('yoai-memory-changed'));
    } catch {
      /* what was changed stays changed; the tags show where it stands */
    }
    subjectBusy.value = false;
  });
  const allShown = useSignal(false);
  const naming = useSignal(false);
  const nameDraft = useSignal('');
  const stage = useSignal<HTMLDivElement>();
  const handle = useSignal<NoSerialize<MapHandle>>();

  /** When the person deleted all memory, if they did (ms). */
  const deletedAll = useSignal<number | null>(null);
  const asked = useSignal(0);
  // The records open a little after the app does: a read that cannot be
  // made yet is made again, quietly, and only a lasting failure is said.
  const load = $(async () => {
    const mine = ++asked.value;
    for (let attempt = 0; attempt < 20; attempt++) {
      try {
        const map = await loadMap({ ai: viewAi.value, project: viewProject.value, earlier: viewEarlier.value && !viewProject.value, place: viewProject.value ? null : (viewPlace.value?.id ?? null) });
        if (mine !== asked.value) return;
        data.value = map;
        failed.value = '';
        const { invoke } = await import('@tauri-apps/api/core');
        deletedAll.value = await invoke<number | null>('memory_deleted_all_at').catch(() => null);
        return;
      } catch (e) {
        if (mine !== asked.value) return;
        if (attempt === 19) failed.value = String(e);
        await new Promise((r) => setTimeout(r, 2000));
      }
    }
  });

  // The AIs to choose from, the first load, and a new load whenever memory changes.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    // Listening from the first moment: a change made while the first read is under way is not missed.
    const again = () => void load();
    window.addEventListener('yoai-memory-changed', again);
    cleanup(() => window.removeEventListener('yoai-memory-changed', again));
    // Conversations that arrive while the Map is open are drawn on it: an
    // import added to an AI, and memory finishing a read of conversations
    // (a field report, 2026-12-23: an imported export was not on the Map;
    // e2e/specs/models/import-on-map found the open page never drew it).
    let offs: (() => void)[] = [];
    let gone = false;
    cleanup(() => {
      gone = true;
      offs.forEach((off) => off());
    });
    void import('@tauri-apps/api/event').then(async ({ listen }) => {
      const heard = await Promise.all([
        listen('import-adopt-done', again),
        listen<{ finished?: boolean }>('transcript-search-progress', (e) => {
          if (e.payload?.finished) again();
        }),
      ]);
      if (gone) heard.forEach((off) => off());
      else offs = heard;
    });
    const [{ getLocalCustomAis }, { foundingOf }] = await Promise.all([import('../../utils/localAiStorage'), import('../../utils/lookalikes')]);
    const list = await getLocalCustomAis().catch(() => []);
    ais.value = list.filter((a) => a.status !== 'archived' && foundingOf(a)).map((a) => ({ id: a.id, name: a.name, founding: foundingOf(a) }));
    viewAi.value = ais.value.find((a) => a.id === props.aiId)?.founding ?? '';
    viewProject.value = props.project?.id ?? '';
    await load();
  });

  // The face chosen above the Map changes whose view is shown.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const id = track(() => props.aiId);
    const founding = ais.value.find((a) => a.id === id)?.founding ?? '';
    if (founding === viewAi.value) return;
    viewAi.value = founding;
    void load();
  });

  // A project chosen from its own menu, or cleared, changes the view too.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const id = track(() => props.project?.id ?? '');
    if (id === viewProject.value) return;
    viewProject.value = id;
    void load();
  });

  // The drawing, mounted once.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    const el = stage.value;
    if (!el) return;
    const { mountMap } = await import('../../utils/memoryMapDraw');
    const h = await mountMap(el, { select: (id) => (selected.value = id) });
    handle.value = noSerialize(h);
    // For pressing a circle without a pointer (the drawing is one canvas).
    (window as unknown as { __yoaiMap?: unknown }).__yoaiMap = { placed: () => h.placed(), zoom: () => h.zoom(), select: (id: string | null) => (selected.value = id), draw: (d: Parameters<typeof h.setData>[0]) => h.setData(d) };
    cleanup(() => {
      delete (window as unknown as { __yoaiMap?: unknown }).__yoaiMap;
      h.destroy();
    });
  });

  // What is drawn follows the data and the chosen project.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ track }) => {
    const [read, h] = [track(() => data.value), track(() => handle.value)];
    if (!h) return;
    // Inside a folder: its notes and the links among them, the folder's name
    // in the middle until a note is chosen.
    const [folder, notes] = [track(() => viewFolder.value), track(() => folderMap.value)];
    if (folder) {
      if (!notes) return;
      const drawn = noteSubjects(notes);
      const middle = notes.notes.find((n) => n.center);
      h.setData({ subjects: drawn.subjects, links: drawn.links, projects: [], groups: [], centerProject: middle ? null : { id: folder.id, name: folder.name }, center: middle ? NOTE + middle.id : null });
      return;
    }
    // About you is on the map from the first moment, before anything is read.
    const d = read ?? { subjects: [ABOUT_YOU_FIRST], links: [], projects: [], unplaced: 0 };
    const center = d.projects.find((p) => p.id === viewProject.value) ?? (props.project && props.project.id === viewProject.value ? props.project : undefined) ?? (entered.value && entered.value.id === viewProject.value ? entered.value : undefined) ?? (!viewProject.value && viewPlace.value ? { id: `place:${viewPlace.value.id}`, name: viewPlace.value.name } : undefined);
    // What the AIs were given is on the top of the map, not inside a project or "Earlier".
    const extra = track(() => given.value);
    const groups = [...(d.groups ?? []), ...(viewProject.value || viewEarlier.value || viewPlace.value ? [] : extra)];
    h.setData({ subjects: d.subjects, links: d.links, projects: d.projects, groups, centerProject: center ? { id: center.id, name: center.name } : null });
    if (selected.value && !d.subjects.some((s) => s.id === selected.value) && !groups.some((g) => GROUP + g.id === selected.value)) selected.value = null;
  });

  // A circle that opens: a project opens into that project, "Earlier" into
  // the subjects it gathers, and a group of conversations lists them. At
  // the top a project's own subject opens the project too.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const id = track(() => selected.value);
    const d = data.value;
    groupAll.value = false;
    // Inside a folder, a pressed note becomes the center.
    if (id && viewFolder.value) {
      if (id.startsWith(NOTE)) folderCenter.value = id.slice(NOTE.length);
      selected.value = null;
      return;
    }
    if (!id || !d) return void (groupConvs.value = null);
    const group = [...(d.groups ?? []), ...given.value].find((g) => GROUP + g.id === id);
    const project = group?.kind === 'project' ? group.project : !viewProject.value ? d.subjects.find((s) => s.id === id && s.kind === 'project')?.project : null;
    if (project) {
      entered.value = { id: project, name: group?.name ?? d.subjects.find((s) => s.id === id)?.name ?? 'A project' };
      selected.value = null;
      viewProject.value = project;
      viewEarlier.value = false;
      viewPlace.value = null;
      props.onProject$?.(project);
      return void load();
    }
    if (group?.kind === 'folder' && (group.documents ?? 0) > 0) {
      selected.value = null;
      folderCenter.value = null;
      noteQuery.value = '';
      noteFound.value = [];
      viewFolder.value = group;
      return;
    }
    if (group?.kind === 'earlier') {
      selected.value = null;
      viewEarlier.value = true;
      return void load();
    }
    // A place with more conversations than stand beside it opens into its
    // own map: the most recent one by one, the older by month.
    if (group?.kind === 'conversations' && !group.project && !viewProject.value && !viewPlace.value && group.conversations > PLACE_OPENS_PAST) {
      selected.value = null;
      viewPlace.value = { id: group.id.slice('conversations:'.length), name: group.name };
      return void load();
    }
    if (group?.kind !== 'conversations' && group?.kind !== 'conversation' && group?.kind !== 'month') return void (groupConvs.value = null);
    groupConvs.value = null;
    const list = await loadGroupConversations({ ai: viewAi.value, project: viewProject.value }, group.id).catch(() => [] as MapConversation[]);
    if (selected.value === id) groupConvs.value = list;
  });

  // What the pressed subject holds.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const id = track(() => selected.value);
    const d = track(() => data.value);
    const h = track(() => handle.value);
    h?.select(id, true);
    allShown.value = false;
    naming.value = false;
    const subject = d?.subjects.find((s) => s.id === id);
    if (!subject) return void (held.value = []);
    const { invoke } = await import('@tauri-apps/api/core');
    const all = await invoke<KeptItem[]>('memory_items').catch(() => [] as KeptItem[]);
    held.value = all
      .filter((i) => LIVE.includes(i.item.state) && subject.ids.includes(String((i.item as { subject?: string | null }).subject ?? '')))
      .sort((a, b) => b.asOf - a.asOf);
  });

  const setMode = $((m: 'map' | 'list') => {
    mode.value = m;
    if (m === 'map')
      setTimeout(() => {
        handle.value?.resize();
        handle.value?.fit(300);
      }, 30);
  });

  const saveName = $(async () => {
    const id = selected.value;
    const name = nameDraft.value.trim();
    if (!id || !name) return;
    try {
      await renameSubject(id, name);
      naming.value = false;
      await load();
    } catch (e) {
      failed.value = String(e);
    }
  });

  const d = data.value;
  const inFolder = viewFolder.value && folderMap.value ? { folder: viewFolder.value, map: folderMap.value } : null;
  const subjects = inFolder ? noteSubjects(inFolder.map).subjects : (d?.subjects ?? []);
  const groups = inFolder ? [] : [...(d?.groups ?? []), ...(viewProject.value || viewEarlier.value || viewPlace.value ? [] : given.value)];
  const centerNote = inFolder?.map.notes.find((n) => n.center) ?? null;
  const subject = subjects.find((s) => s.id === selected.value) ?? null;
  const pressedGroup = groups.find((g) => GROUP + g.id === selected.value) ?? null;
  const items = subjects.reduce((n, s) => n + s.items, 0) + groups.reduce((n, g) => n + g.kept, 0);
  const conversations = subjects.reduce((n, s) => n + (s.conversations ?? 0), 0) + groups.reduce((n, g) => n + g.conversations, 0);
  const subjectCount = subjects.length + groups.reduce((n, g) => n + g.subjects, 0);
  const aiName = ais.value.find((a) => a.founding === viewAi.value)?.name;
  // The projects to choose from: those with something kept, and the one opened from its own menu.
  const known = [...(d?.projects ?? []).map((p) => ({ id: p.id, name: p.name })), ...groups.filter((g) => g.kind === 'project' && g.project).map((g) => ({ id: g.project as string, name: g.name }))].filter((p, i, all) => all.findIndex((x) => x.id === p.id) === i);
  const withGiven = props.project && !known.some((p) => p.id === props.project!.id) ? [...known, { id: props.project.id, name: props.project.name }] : known;
  const projects = entered.value && !withGiven.some((p) => p.id === entered.value!.id) ? [...withGiven, { id: entered.value.id, name: entered.value.name }] : withGiven;
  const projectName = projects.find((p) => p.id === viewProject.value)?.name;
  const who = aiName ? `What ${aiName} can use` : 'What your AIs can use';
  const docs = documents.value;
  const sentence = `${who}${projectName ? ` in ${projectName}` : ''}: ${countWords(subjectCount, 'subject', 'subjects')}, ${countWords(items, 'item', 'items')}${conversations > 0 ? `, ${countWords(conversations, 'conversation', 'conversations')}` : ''}${docs > 0 ? `, ${countWords(docs, 'document', 'documents')}` : ''}.`;
  const together = subject && d ? d.links.filter((l) => l.a === subject.id || l.b === subject.id).map((l) => subjects.find((s) => s.id === (l.a === subject.id ? l.b : l.a))?.name).filter(Boolean) : [];

  const pill = (on: boolean) =>
    `px-3 py-1 rounded-full text-xs font-medium transition-colors ${on ? 'bg-[var(--bg-button-primary)] text-[var(--text-button-primary)]' : 'text-[var(--text-secondary)] hover:text-[var(--text-primary)]'}`;
  const group = 'inline-flex flex-wrap gap-0.5 p-0.5 rounded-full border border-[var(--border-subtle)]';
  const tag = 'text-xs px-2.5 py-0.5 rounded-full bg-[var(--bg-main)] text-[var(--text-secondary)]';
  const zoomButton = 'w-8 h-8 rounded-[10px] border border-[var(--border-subtle)] bg-[var(--bg-dropdown)] text-[var(--text-primary)] leading-none';

  return (
    <section data-testid="memory-map" data-subjects={subjects.length}>
      {/* Whose view is chosen with the faces above. The row of projects stays hidden until there is one. */}
      {(projects.length > 0 || viewEarlier.value || viewFolder.value || viewPlace.value) && (
        <div class="flex flex-col gap-2 mb-3">
          {(
            <div class="flex flex-wrap items-center gap-2">
              <span class="text-xs text-[var(--text-secondary)]">Show</span>
              <div class={group}>
                <button type="button" class={pill(!viewProject.value && !viewEarlier.value && !viewFolder.value && !viewPlace.value)} data-testid="map-view-project" data-project="" onClick$={() => ((viewProject.value = ''), (viewEarlier.value = false), (viewPlace.value = null), (viewFolder.value = null), (folderCenter.value = null), props.onProject$?.(''), load())}>
                  Everywhere
                </button>
                {viewFolder.value && (
                  <button type="button" class={pill(true)} data-testid="map-view-folder" onClick$={() => (folderCenter.value = null)}>
                    {viewFolder.value.name}
                  </button>
                )}
                {viewEarlier.value && !viewProject.value && !viewFolder.value && (
                  <button type="button" class={pill(true)} data-testid="map-view-earlier">
                    Earlier
                  </button>
                )}
                {viewPlace.value && !viewProject.value && !viewFolder.value && (
                  <button type="button" class={pill(true)} data-testid="map-view-place" data-place={viewPlace.value.id}>
                    {viewPlace.value.name}
                  </button>
                )}
                {projects.map((p) => (
                  <button key={p.id} type="button" class={pill(viewProject.value === p.id)} data-testid="map-view-project" data-project={p.id} onClick$={() => ((viewProject.value = p.id), (viewEarlier.value = false), (viewPlace.value = null), (viewFolder.value = null), props.onProject$?.(p.id), load())}>
                    {p.name}
                  </button>
                ))}
              </div>
            </div>
          )}
        </div>
      )}

      <div class="flex flex-wrap items-start justify-between gap-3 mb-3">
        <p class="text-sm text-[var(--text-secondary)] max-w-2xl">
          Everything your AIs can draw on: what memory has kept, your conversations, your documents and skills.{' '}
          <span class="font-semibold text-[var(--text-primary)]" data-testid="map-sentence">
            {inFolder
              ? `In ${inFolder.folder.name}: ${countWords(inFolder.map.total, 'note', 'notes')}, ${inFolder.map.linked.toLocaleString('en-US')} linked with another${inFolder.map.total > inFolder.map.notes.length ? `. Showing ${inFolder.map.notes.length}` : ''}.`
              : d
                ? sentence
                : ''}
          </span>
        </p>
        {moreControls.value && (
          <input
            type="search"
            class="min-w-0 flex-1 basis-48 max-w-xs px-3 py-1.5 rounded-lg bg-[var(--bg-input)] border border-[var(--border-input)] text-sm text-[var(--text-primary)]"
            placeholder="Search what is kept"
            aria-label="Search what is kept"
            data-testid="map-search"
            value={query.value}
            onInput$={async (_, el) => {
              query.value = el.value;
              if (everything.value === null && el.value.trim().length >= 2) {
                try {
                  const { invoke } = await import('@tauri-apps/api/core');
                  everything.value = await invoke<KeptItem[]>('memory_items');
                } catch {
                  everything.value = [];
                }
              }
            }}
          />
        )}
        <div class={group}>
          <button type="button" class={pill(mode.value === 'map')} data-testid="map-mode-map" onClick$={() => setMode('map')}>
            Map
          </button>
          <button type="button" class={pill(mode.value === 'list')} data-testid="map-mode-list" onClick$={() => setMode('list')}>
            List
          </button>
        </div>
      </div>

      {moreControls.value && query.value.trim().length >= 2 && (() => {
        const found = foundItems(everything.value ?? [], query.value);
        return (
          <div class="mb-3 rounded-2xl border border-[var(--border-subtle)] overflow-hidden" data-testid="map-search-results">
            {found.length === 0 ? (
              <p class="px-4 py-3 text-sm text-[var(--text-secondary)]" data-testid="map-search-none">
                {everything.value === null ? 'Searching...' : 'Nothing kept matches those words.'}
              </p>
            ) : (
              found.map((i) => {
                const id = (i.item as { subject?: string | null }).subject || 'sub-about-you';
                const name = subjects.find((s) => s.id === id)?.name ?? 'About you';
                return (
                  <button
                    key={i.id}
                    type="button"
                    data-testid="map-search-result"
                    data-id={i.id}
                    class="w-full flex flex-wrap justify-between gap-x-4 gap-y-1 px-4 py-3 text-left border-b border-[var(--border-subtle)] last:border-b-0 hover:bg-[var(--bg-card)]"
                    onClick$={() => {
                      selected.value = id;
                      query.value = '';
                    }}
                  >
                    <span class="min-w-0 text-sm text-[var(--text-primary)] break-words">{i.text}</span>
                    <span class="text-sm text-[var(--text-secondary)]">{name}</span>
                  </button>
                );
              })
            )}
          </div>
        );
      })()}
      {failed.value && (
        <p class="text-sm text-[var(--text-secondary)] mb-3" data-testid="map-not-read" title={failed.value}>
          The map could not be read yet. Your records are still opening; it will show when they are ready.
        </p>
      )}

      <div class="grid gap-4 md:grid-cols-[minmax(0,1fr)_280px]">
        <div class={mode.value === 'map' ? 'min-w-0' : 'hidden'}>
          <div class="relative rounded-2xl border border-[var(--border-subtle)] overflow-hidden bg-[var(--bg-main)]" style={{ height: 'min(64vh, 560px)', minHeight: '360px' }}>
            <div ref={stage} class="absolute inset-0" data-testid="memory-map-stage" />
            {d && !viewFolder.value && subjects.length <= 3 && (
              <div class="absolute inset-x-0 bottom-4 px-4 text-center text-sm text-[var(--text-secondary)] pointer-events-none" data-testid="map-grow-line">
                {deletedAll.value && items === 0
                  ? `Memory is empty. You deleted all memory on ${dayOf(deletedAll.value)}. Your conversations and rules are still here.`
                  : 'Your map grows as memory learns more.'}
              </div>
            )}
            <div class="absolute right-3 top-3 flex flex-col gap-1.5">
              <button type="button" class={zoomButton} aria-label="Zoom in" data-testid="map-zoom-in" onClick$={() => handle.value?.zoomBy(1.4)}>
                +
              </button>
              <button type="button" class={zoomButton} aria-label="Zoom out" data-testid="map-zoom-out" onClick$={() => handle.value?.zoomBy(1 / 1.4)}>
                &minus;
              </button>
              <button type="button" class={`${zoomButton} text-[11px] font-semibold`} aria-label="Fit the whole map" data-testid="map-zoom-fit" onClick$={() => handle.value?.fit(500)}>
                Fit
              </button>
            </div>
          </div>
        </div>

        {mode.value === 'list' && (
          <div class="min-w-0 rounded-2xl border border-[var(--border-subtle)] overflow-hidden self-start" data-testid="map-list">
            {subjects.map((s) => (
              <button
                key={s.id}
                type="button"
                data-testid="map-subject-row"
                data-id={s.id}
                onClick$={() => (selected.value = s.id)}
                class={`w-full flex flex-wrap justify-between gap-x-4 gap-y-1 px-4 py-3 text-left border-b border-[var(--border-subtle)] last:border-b-0 hover:bg-[var(--bg-card)] ${selected.value === s.id ? 'bg-[var(--bg-card)]' : ''}`}
              >
                <span class="font-medium text-[var(--text-primary)]">{s.name}</span>
                <span class="text-sm text-[var(--text-secondary)]">
                  {subjectWords(s)}
                  {s.id.startsWith(NOTE) ? '' : ` · ${audienceWords(s.audience)}`}
                  {s.lastCameUp ? ` · last came up ${ago(s.lastCameUp)}` : ''}
                </span>
              </button>
            ))}
            {groups.map((g) => (
              <button
                key={g.id}
                type="button"
                data-testid="map-group-row"
                data-id={g.id}
                data-kind={g.kind}
                onClick$={() => (selected.value = GROUP + g.id)}
                class={`w-full flex flex-wrap justify-between gap-x-4 gap-y-1 px-4 py-3 text-left border-b border-[var(--border-subtle)] last:border-b-0 hover:bg-[var(--bg-card)] ${selected.value === GROUP + g.id ? 'bg-[var(--bg-card)]' : ''}`}
              >
                <span class="font-medium text-[var(--text-primary)]">{g.name}</span>
                <span class="text-sm text-[var(--text-secondary)]">{groupWords(g)}</span>
              </button>
            ))}
          </div>
        )}

        <aside class="min-w-0 self-start rounded-2xl bg-[var(--bg-card)] p-4 flex flex-col gap-3" data-testid="map-panel" data-subject={subject?.id ?? ''}>
          {inFolder ? (
            <>
              <GivenAbout group={inFolder.folder} />
              <p class="text-sm text-[var(--text-secondary)]" data-testid="map-folder-how">
                {inFolder.map.linked === 0 ? 'These documents do not link to each other, so there are no lines to draw.' : 'Press a note to see what it links to.'}
              </p>
              {centerNote && (
                <div data-testid="map-note" data-id={centerNote.id}>
                  <h4 class="text-base font-semibold text-[var(--text-primary)] break-words" data-testid="map-note-name">{centerNote.name}</h4>
                  <p class="text-sm text-[var(--text-secondary)]" data-testid="map-note-links">{linkWords(centerNote.links)}</p>
                </div>
              )}
              <input
                type="search"
                class="min-w-0 px-3 py-1.5 rounded-lg bg-[var(--bg-input)] border border-[var(--border-input)] text-sm text-[var(--text-primary)]"
                placeholder="Find a note"
                aria-label="Find a note"
                data-testid="map-note-search"
                value={noteQuery.value}
                onInput$={async (_, el) => {
                  noteQuery.value = el.value;
                  const folder = viewFolder.value;
                  noteFound.value = folder && el.value.trim().length >= 2 ? await findFolderNotes(folder.id.slice('folder:'.length), el.value).catch(() => []) : [];
                }}
              />
              {noteFound.value.length > 0 && (
                <div class="flex flex-col" data-testid="map-note-found">
                  {noteFound.value.map((n) => (
                    <button
                      key={n.id}
                      type="button"
                      data-testid="map-note-result"
                      data-id={n.id}
                      onClick$={() => {
                        folderCenter.value = n.id;
                        noteQuery.value = '';
                        noteFound.value = [];
                      }}
                      class="w-full bg-transparent border-none px-0 py-1.5 text-left text-sm text-[var(--text-primary)] cursor-pointer hover:underline break-words"
                    >
                      {n.name}
                    </button>
                  ))}
                </div>
              )}
            </>
          ) : pressedGroup && (pressedGroup.kind === 'folder' || pressedGroup.kind === 'skill') ? (
            <GivenAbout group={pressedGroup} />
          ) : pressedGroup ? (
            <GroupConversations name={pressedGroup.name} words={groupWords(pressedGroup)} one={pressedGroup.kind === 'conversation'} list={groupConvs.value} all={groupAll.value} onAll$={() => (groupAll.value = true)} />
          ) : !subject ? (
            <>
              <h3 class="text-lg font-varela text-[var(--text-primary)]">Your map</h3>
              <p class="text-sm text-[var(--text-secondary)]">Each circle is something your AIs can draw on. Bigger means it holds more. A line joins subjects that come up together.</p>
              <p class="text-sm text-[var(--text-secondary)]">Scroll to zoom, drag to move, press a circle to see what it holds.</p>
              <div class="flex flex-col gap-1.5 text-xs text-[var(--text-secondary)]" data-testid="map-legend">
                <div class="flex items-center gap-2">
                  <span class="w-4 h-4 rounded-full border-[1.5px] border-solid border-[var(--text-secondary)]" />
                  For all your AIs
                </div>
                <div class="flex items-center gap-2">
                  <span class="w-4 h-4 rounded-full border-[1.5px] border-dashed border-[var(--text-secondary)]" />
                  Only for one AI
                </div>
                <div class="flex items-center gap-2">
                  <span class="w-4 h-4 rounded-full border-[1.5px] border-dotted border-[var(--text-secondary)]" />
                  For one project
                </div>
                <div class="flex items-center gap-2">
                  <span class="w-4 h-4 rounded-full border-[3px] border-double border-[var(--text-secondary)]" />
                  Opens: a project, or conversations
                </div>
                <div class="flex items-center gap-2">
                  <span class="w-3.5 h-3.5 mx-[1px] rounded-[4px] bg-[var(--text-secondary)]" />
                  A folder of documents
                </div>
                <div class="flex items-center gap-2">
                  <span class="w-3 h-3 mx-[2px] rotate-45 bg-[var(--text-secondary)]" />
                  A skill
                </div>
              </div>
              {(d?.unplaced ?? 0) > 0 && <p class="text-xs text-[var(--text-muted)]">{countWords(d!.unplaced, 'kept item is', 'kept items are')} not in a subject yet.</p>}
            </>
          ) : (
            <>
              {naming.value ? (
                <div class="flex flex-col gap-2">
                  <input
                    type="text"
                    class="w-full px-3 py-2 rounded-lg bg-[var(--bg-input)] border border-[var(--border-input)] text-[var(--text-primary)] text-sm"
                    data-testid="map-name-input"
                    value={nameDraft.value}
                    maxLength={80}
                    onInput$={(_, el) => (nameDraft.value = el.value)}
                    onKeyDown$={(e) => e.key === 'Enter' && saveName()}
                  />
                  <div class="flex justify-end gap-2">
                    <LiquidMetalButton variant="secondary" class="px-3 py-1.5 text-sm" onClick$={() => (naming.value = false)}>
                      Cancel
                    </LiquidMetalButton>
                    <LiquidMetalButton class="px-3 py-1.5 text-sm" testId="map-name-save" onClick$={saveName}>
                      Save
                    </LiquidMetalButton>
                  </div>
                </div>
              ) : (
                <div>
                  <h3 class="text-lg font-varela text-[var(--text-primary)] break-words" data-testid="map-panel-name">
                    {subject.name}
                  </h3>
                  {subject.kind !== 'about_you' && (
                    <p class="text-xs text-[var(--text-muted)]">
                      {subject.nameAccepted ? '' : subject.kind === 'conversation' ? 'Named from the conversation and its dates. ' : ''}
                      <button
                        type="button"
                        class="text-[var(--text-link)] hover:underline"
                        data-testid="map-rename"
                        onClick$={() => {
                          nameDraft.value = subject.name;
                          naming.value = true;
                        }}
                      >
                        {subject.nameAccepted ? 'Rename' : 'Name it'}
                      </button>
                    </p>
                  )}
                </div>
              )}
              <div class="flex flex-wrap gap-1.5">
                <span class={tag} data-testid="map-panel-count">
                  {countWords(subject.items, 'item', 'items')}
                </span>
                {subject.open > 0 && <span class={tag}>{subject.open} open</span>}
                <span class={tag}>{audienceWords(subject.audience)}</span>
              </div>
              {moreControls.value && held.value.length > 0 && (
                subjectSharing.value ? (
                  <div class="flex flex-col items-start gap-1" data-testid="subject-audience-list">
                    <span class="text-xs text-[var(--text-secondary)]">Who can use everything kept here</span>
                    <button type="button" class="text-xs text-[var(--text-link)] hover:underline disabled:opacity-50" data-testid="subject-audience-to" data-ai="" disabled={subjectBusy.value} onClick$={() => shareSubject({ kind: 'all' })}>
                      All your AIs
                    </button>
                    {ais.value.map((a) => (
                      <button key={a.founding} type="button" class="text-xs text-[var(--text-link)] hover:underline disabled:opacity-50" data-testid="subject-audience-to" data-ai={a.founding} disabled={subjectBusy.value} onClick$={() => shareSubject({ kind: 'ai', ai: a.founding })}>
                        Only {a.name}
                      </button>
                    ))}
                    <button type="button" class="text-xs text-[var(--text-link)] hover:underline disabled:opacity-50" data-testid="subject-audience-to" data-ai="local_ais" disabled={subjectBusy.value} onClick$={() => shareSubject({ kind: 'local_ais' })}>
                      Only AIs on your devices
                    </button>
                    <button type="button" class="text-xs text-[var(--text-muted)] hover:underline" onClick$={() => (subjectSharing.value = false)}>
                      Cancel
                    </button>
                  </div>
                ) : (
                  <button type="button" class="self-start text-xs text-[var(--text-link)] hover:underline" data-testid="subject-audience" onClick$={() => (subjectSharing.value = true)}>
                    Who can use this
                  </button>
                )
              )}
              <p class="text-sm text-[var(--text-secondary)]">
                {subject.lastCameUp ? `Last came up ${ago(subject.lastCameUp)}.` : 'Has not come up in an answer on this computer yet.'}
                {together.length > 0 ? ` Comes up together with ${together.join(', ')}.` : ''}
              </p>
              {subject.kind === 'about_you' && <AboutYouAdd />}
              <SubjectItems subject={subject} subjects={subjects} ais={ais.value} held={held.value} all={allShown.value} onAll$={() => (allShown.value = true)} />
            </>
          )}
        </aside>
      </div>
    </section>
  );
});

/** Something the person writes about themselves: kept as theirs, for all
 *  their AIs, and listed in Recently with Undo. */
const AboutYouAdd = component$(() => {
  const adding = useSignal(false);
  const words = useSignal('');
  const keeping = useSignal(false);
  const said = useSignal('');

  const keep = $(async () => {
    const text = words.value.trim();
    if (!text || keeping.value) return;
    keeping.value = true;
    said.value = '';
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const kept = await invoke<{ already: boolean }>('memory_keep_words', { text });
      said.value = kept.already ? 'That is already kept.' : '';
      words.value = '';
      adding.value = kept.already;
      window.dispatchEvent(new CustomEvent('yoai-memory-changed'));
    } catch (e) {
      said.value = `That could not be kept just now. ${String(e)}`;
    }
    keeping.value = false;
  });

  if (!adding.value) {
    return (
      <button type="button" class="self-start text-sm text-[var(--text-link)] hover:underline" data-testid="about-add" onClick$={() => (adding.value = true)}>
        Add something about you
      </button>
    );
  }
  return (
    <div class="flex flex-col gap-2">
      <textarea
        class="w-full px-3 py-2 rounded-lg bg-[var(--bg-input)] border border-[var(--border-input)] text-[var(--text-primary)] text-sm"
        rows={2}
        placeholder="In your own words, for example: I am vegetarian"
        data-testid="about-add-text"
        value={words.value}
        onInput$={(_, el) => (words.value = el.value)}
      />
      {said.value && <p class="text-xs text-[var(--text-secondary)]">{said.value}</p>}
      <div class="flex justify-end gap-2">
        <LiquidMetalButton variant="secondary" class="px-3 py-1.5 text-sm" onClick$={() => (adding.value = false)}>
          Cancel
        </LiquidMetalButton>
        <LiquidMetalButton class="px-3 py-1.5 text-sm" testId="about-add-save" disabled={keeping.value || !words.value.trim()} onClick$={keep}>
          Keep
        </LiquidMetalButton>
      </div>
    </div>
  );
});

/** Kept items that hold every word typed, the newest first: what stands
 *  now (current or open), never what was forgotten or replaced. */
export function foundItems(items: KeptItem[], typed: string, limit = 30): KeptItem[] {
  const words = typed.toLowerCase().split(/\s+/).filter((w) => w.length > 0);
  if (words.length === 0) return [];
  return items
    .filter((i) => i.item.state === 'current' || i.item.state === 'open')
    .filter((i) => {
      const text = i.text.toLowerCase();
      return words.every((w) => text.includes(w));
    })
    .sort((a, b) => b.asOf - a.asOf)
    .slice(0, limit);
}

/** An AI wrote this item (it was settled in a conversation, a reply
 *  quoted it, an AI's tool kept it, or it came over from what AIs had
 *  learned before): the person can say it is right. What the person kept
 *  themselves needs no such word. */
function writtenByAnAi(i: KeptItem): boolean {
  const why = String((i.item.source as { why?: string } | null | undefined)?.why ?? '');
  return why === 'settled' || why === 'asked' || why === 'tool' || why.startsWith('migrated');
}

/** What a subject holds, newest first. Each item can be corrected, moved
 *  to another subject, or forgotten; every one of these is in Recently
 *  with Undo. */
const SubjectItems = component$<{ subject: MapSubject; subjects: MapSubject[]; ais: Ai[]; held: KeptItem[]; all: boolean; onAll$: () => void }>((props) => {
  const editing = useSignal('');
  const moving = useSignal('');
  /** The item whose "who can use this" choices are open. */
  const sharing = useSignal('');
  /** The item Forget was pressed on: it says what forgetting does, once more. */
  const forgetting = useSignal('');
  /** The item "This replaces" was pressed on: it lists what it could replace. */
  const replacing = useSignal('');
  const draft = useSignal('');
  const busy = useSignal('');
  const problem = useSignal('');
  /** Items made a rule for their project on this visit. */
  // Each with its place in the project's file; null when it is kept in Memory.
  const ruled = useSignal<Record<string, RuleInProject | null>>({});
  const nav = useNavigate();
  const more = useMoreMemoryControls();

  // The exchange an item was kept from, in that conversation's record.
  const seeSource = $(async (id: string, startedAt: number, seq: number) => {
    problem.value = '';
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      const place = await invoke<{ hash: string; agentKey: string } | null>('memory_conversation_at', { startedAt });
      if (!place) {
        problem.value = 'That conversation is not on this computer any more.';
        return;
      }
      const { getLocalCustomAis } = await import('../../utils/localAiStorage');
      const ai = (await getLocalCustomAis().catch(() => [])).find((a) => a.agentPubKey === place.agentKey);
      sessionStorage.setItem('memory-ai-id', ai?.id ?? '');
      sessionStorage.setItem('memory-agent-key', place.agentKey);
      sessionStorage.setItem('record-conversation', place.hash);
      sessionStorage.setItem('record-seq', String(seq));
      await nav('/memory/');
    } catch (e) {
      problem.value = `The record could not be opened just now. ${String(e)}`;
    }
    void id;
  });

  // The item's words become a rule of its project; the item stays as it is.
  const makeRule = $(async (id: string, text: string, project: string) => {
    busy.value = id;
    problem.value = '';
    try {
      const { addProjectRule } = await import('../../utils/projectInstructions');
      const put = await addProjectRule({ id: project }, text);
      if (!put) {
        const { saveMemoryRow, newRow, projectScope } = await import('../../utils/memoryRows');
        await saveMemoryRow(newRow(projectScope(project), 'rule', text, { pinned: true }));
      }
      ruled.value = { ...ruled.value, [id]: put };
    } catch (e) {
      problem.value = `The rule could not be saved just now. ${String(e)}`;
    }
    busy.value = '';
  });

  const unruleIt = $(async (id: string) => {
    const was = ruled.value[id];
    if (!was) return;
    const { undoProjectRule } = await import('../../utils/projectInstructions');
    if (!(await undoProjectRule(was).catch(() => false))) {
      problem.value = 'The file has changed since, so it was left as it is.';
      return;
    }
    const { [id]: _gone, ...rest } = ruled.value;
    ruled.value = rest;
  });
  const openRule = $(async (id: string) => {
    const was = ruled.value[id];
    if (!was) return;
    const { choosePageProject } = await import('../../utils/projectInstructions');
    choosePageProject(was.folder);
    await nav('/project-instructions/');
  });

  const change = $(async (id: string, edit: Record<string, unknown>) => {
    busy.value = id;
    problem.value = '';
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('memory_item_change', { id, edit });
      editing.value = '';
      moving.value = '';
      sharing.value = '';
      forgetting.value = '';
      replacing.value = '';
      window.dispatchEvent(new CustomEvent('yoai-memory-changed'));
    } catch (e) {
      problem.value = `That could not be saved just now. ${String(e)}`;
    }
    busy.value = '';
  });

  // "This replaces": the earlier item stays as history and is no longer used.
  const replaces = $(async (newer: string, older: string) => {
    busy.value = newer;
    problem.value = '';
    try {
      const { invoke } = await import('@tauri-apps/api/core');
      await invoke('memory_replaces', { newer, older });
      replacing.value = '';
      window.dispatchEvent(new CustomEvent('yoai-memory-changed'));
    } catch (e) {
      problem.value = `That could not be saved just now. ${String(e)}`;
    }
    busy.value = '';
  });

  const shown = props.all ? props.held : props.held.slice(0, PANEL_ITEMS);
  if (props.subject.items === 0) {
    return (
      <p class="text-sm text-[var(--text-secondary)]" data-testid="map-panel-empty">
        {props.subject.kind === 'about_you' ? 'Nothing is kept about you yet. Say "remember that" in any chat, or select words in a chat and press Remember.' : 'Nothing is kept here now.'}
      </p>
    );
  }
  const others = props.subjects.filter((s) => s.id !== props.subject.id);
  const act = 'text-xs text-[var(--text-link)] hover:underline disabled:opacity-50';
  return (
    <div class="flex flex-col gap-2" data-testid="map-panel-items">
      {problem.value && <p class="text-xs text-[var(--text-secondary)]">{problem.value}</p>}
      {shown.map((i) => i.item.source?.kind === 'document' ? (
        <NoteRow key={i.id} item={i as never} />
      ) : (
        <div key={i.id} class="rounded-lg bg-[var(--bg-main)] px-3 py-2" data-testid="map-panel-item" data-id={i.id}>
          {editing.value === i.id ? (
            <div class="flex flex-col gap-2">
              <textarea
                class="w-full px-2 py-1.5 rounded-md bg-[var(--bg-input)] border border-[var(--border-input)] text-[var(--text-primary)] text-sm"
                rows={3}
                data-testid="item-correct-text"
                value={draft.value}
                onInput$={(_, el) => (draft.value = el.value)}
              />
              <div class="flex justify-end gap-2">
                <LiquidMetalButton variant="secondary" class="px-3 py-1 text-xs" onClick$={() => (editing.value = '')}>
                  Cancel
                </LiquidMetalButton>
                <LiquidMetalButton class="px-3 py-1 text-xs" testId="item-correct-save" disabled={busy.value === i.id || !draft.value.trim()} onClick$={() => change(i.id, { do: 'correct', text: draft.value.trim() })}>
                  Save
                </LiquidMetalButton>
              </div>
            </div>
          ) : (
            <>
              <div class="text-sm text-[var(--text-primary)] break-words">{i.text}</div>
              <div class="text-xs text-[var(--text-muted)]" data-testid="item-meta">
                {dayOf(i.asOf)}
                {i.item.state === 'open' ? ' · open' : ''}
                {writtenByAnAi(i) ? (i.item.confirmed ? ' · confirmed by you' : ' · written by an AI, not confirmed') : ''}
                {broughtInFrom((i.item.source as { why?: string } | null | undefined)?.why) ? ` · from ${broughtInFrom((i.item.source as { why?: string } | null | undefined)?.why)}` : ''}
                {i.item.audience?.kind === 'ai' ? ` · only for ${props.ais.find((a) => a.founding === (i.item.audience as { ai: string }).ai)?.name ?? 'one AI'}` : ''}
                {i.item.audience?.kind === 'project' ? ' · for one project' : ''}
                {i.item.audience?.kind === 'local_ais' ? ' · only for AIs on your devices' : ''}
              </div>
              {sharing.value === i.id ? (
                <div class="mt-1.5 flex flex-col items-start gap-1" data-testid="item-audience-list">
                  <span class="text-xs text-[var(--text-secondary)]">Who can use this</span>
                  <button type="button" class={act} data-testid="item-audience-to" data-ai="" disabled={busy.value === i.id} onClick$={() => change(i.id, { do: 'audience', audience: { kind: 'all' } })}>
                    All your AIs
                  </button>
                  {props.ais.map((a) => (
                    <button key={a.founding} type="button" class={act} data-testid="item-audience-to" data-ai={a.founding} disabled={busy.value === i.id} onClick$={() => change(i.id, { do: 'audience', audience: { kind: 'ai', ai: a.founding } })}>
                      Only {a.name}
                    </button>
                  ))}
                  <button type="button" class={act} data-testid="item-audience-to" data-ai="local_ais" disabled={busy.value === i.id} onClick$={() => change(i.id, { do: 'audience', audience: { kind: 'local_ais' } })}>
                    Only AIs on your devices
                  </button>
                  <button type="button" class="text-xs text-[var(--text-muted)] hover:underline" onClick$={() => (sharing.value = '')}>
                    Cancel
                  </button>
                </div>
              ) : forgetting.value === i.id ? (
                <div class="mt-1.5 flex flex-col items-start gap-1.5" data-testid="item-forget-ask">
                  <span class="text-xs text-[var(--text-secondary)]">
                    Forget this? Your AIs will no longer use this item or the exchange it came from. The conversation stays in your conversations. You can undo this from Recent.
                  </span>
                  <div class="flex gap-3">
                    <button type="button" class={act} data-testid="item-forget-yes" disabled={busy.value === i.id} onClick$={() => change(i.id, { do: 'forget' })}>
                      Forget it
                    </button>
                    <button type="button" class="text-xs text-[var(--text-muted)] hover:underline" onClick$={() => (forgetting.value = '')}>
                      Cancel
                    </button>
                  </div>
                </div>
              ) : replacing.value === i.id ? (
                <div class="mt-1.5 flex flex-col items-start gap-1" data-testid="item-replaces-list">
                  <span class="text-xs text-[var(--text-secondary)]">Which one does this replace? The other stays as history and is no longer used. You can undo this from Recent.</span>
                  {props.held.filter((o) => o.id !== i.id && o.item.source?.kind !== 'document' && (o.item.state === 'current' || o.item.state === 'open')).map((o) => (
                    <button key={o.id} type="button" class={`${act} text-left`} data-testid="item-replaces-this" data-id={o.id} disabled={busy.value === i.id} onClick$={() => replaces(i.id, o.id)}>
                      {o.text}
                    </button>
                  ))}
                  <button type="button" class="text-xs text-[var(--text-muted)] hover:underline" onClick$={() => (replacing.value = '')}>
                    Cancel
                  </button>
                </div>
              ) : moving.value === i.id ? (
                <div class="mt-1.5 flex flex-col items-start gap-1" data-testid="item-move-list">
                  <span class="text-xs text-[var(--text-secondary)]">Move to</span>
                  {others.map((s) => (
                    <button key={s.id} type="button" class={act} data-testid="item-move-to" data-subject={s.id} disabled={busy.value === i.id} onClick$={() => change(i.id, { do: 'move', subject: s.id })}>
                      {s.name}
                    </button>
                  ))}
                  <button type="button" class="text-xs text-[var(--text-muted)] hover:underline" onClick$={() => (moving.value = '')}>
                    Cancel
                  </button>
                </div>
              ) : (
                <div class="mt-1.5 flex flex-wrap gap-x-3 gap-y-1">
                  {writtenByAnAi(i) && !i.item.confirmed && (
                    <button type="button" class={act} data-testid="item-confirm" disabled={busy.value === i.id} onClick$={() => change(i.id, { do: 'confirm' })}>
                      That's right
                    </button>
                  )}
                  <button
                    type="button"
                    class={act}
                    data-testid="item-correct"
                    onClick$={() => {
                      draft.value = i.text;
                      editing.value = i.id;
                    }}
                  >
                    Correct
                  </button>
                  {more.value && others.length > 0 && (
                    <button type="button" class={act} data-testid="item-move" onClick$={() => (moving.value = i.id)}>
                      Move
                    </button>
                  )}
                  {more.value && props.held.length > 1 && (
                    <button type="button" class={act} data-testid="item-replaces" onClick$={() => (replacing.value = i.id)}>
                      This replaces
                    </button>
                  )}
                  {more.value && (
                    <button type="button" class={act} data-testid="item-audience" onClick$={() => (sharing.value = i.id)}>
                      Who can use this
                    </button>
                  )}
                  {more.value && (() => {
                    const gone = (i.item as { source_gone?: { with?: string } | null }).source_gone;
                    if (gone)
                      return (
                        <span class="text-xs text-[var(--text-muted)]" data-testid="item-source-gone">
                          The conversation this came from was deleted{gone.with ? ` with ${gone.with}` : ''}.
                        </span>
                      );
                    const ptr = (i.item.source as { ptr?: { c: number; s: number } | null } | null | undefined)?.ptr;
                    if (!ptr || !(ptr.c > 0)) return null;
                    return (
                      <button type="button" class={act} data-testid="item-source" onClick$={() => seeSource(i.id, ptr.c, ptr.s)}>
                        See where this came from
                      </button>
                    );
                  })()}
                  <button type="button" class={act} data-testid="item-forget" onClick$={() => (forgetting.value = i.id)}>
                    Forget
                  </button>
                  {more.value && (() => {
                    const project = i.item.audience?.kind === 'project' ? i.item.audience.project : props.subject.project;
                    if (!project) return null;
                    return i.id in ruled.value ? (
                      <span class="flex items-center gap-3 text-xs text-[var(--text-muted)]" data-testid="item-ruled">
                        {!ruled.value[i.id] ? 'Kept as a rule for this project.' : ruled.value[i.id]!.rule.added ? "Added to this project's instructions." : "This project's instructions say that already."}
                        {ruled.value[i.id] && (
                          <>
                            {ruled.value[i.id]!.rule.added && (
                              <button type="button" class={act} data-testid="item-rule-undo" onClick$={() => unruleIt(i.id)}>
                                Undo
                              </button>
                            )}
                            <button type="button" class={act} data-testid="item-rule-open" onClick$={() => openRule(i.id)}>
                              Open
                            </button>
                          </>
                        )}
                      </span>
                    ) : (
                      <button type="button" class={act} data-testid="item-make-rule" disabled={busy.value === i.id} onClick$={() => makeRule(i.id, i.text, project)}>
                        Make it a rule for this project
                      </button>
                    );
                  })()}
                </div>
              )}
            </>
          )}
        </div>
      ))}
      {!props.all && props.held.length > shown.length && (
        <button type="button" class="self-start text-xs text-[var(--text-link)] hover:underline" data-testid="map-panel-all" onClick$={props.onAll$}>
          Show all {props.held.length}
        </button>
      )}
    </div>
  );
});
