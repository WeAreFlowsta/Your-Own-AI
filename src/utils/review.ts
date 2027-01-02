/** "Review changes": asked for on a finished project reply, kept by message
 *  while the app runs, so going to another page and back loses nothing. The
 *  work is in the core (src-tauri/src/review.rs). */
import { invoke } from "@tauri-apps/api/core";

export interface ReviewPlace {
  file: string;
  line: number | null;
}
export interface ReviewChecked {
  text: string;
  verdict: "followed" | "notFollowed" | "unclear";
  why: string;
  place: ReviewPlace | null;
}
export interface ReviewMistake {
  what: string;
  place: ReviewPlace | null;
}
export interface ReviewWho {
  model: string;
  name: string | null;
}
export interface Review {
  at: number;
  by: ReviewWho;
  same: boolean;
  /** The model that did the work, with its name. */
  did?: ReviewWho | null;
  /** So small a model that it can see no fault where there is one. */
  small?: boolean;
  /** The file the instructions are in. */
  against?: string | null;
  files: number;
  instructions: ReviewChecked[];
  mistakes: ReviewMistake[];
  unread: string[];
}
export interface ReviewStep {
  files: number;
  instructions: number;
  by: ReviewWho;
  done: number;
  of: number;
}
/** As it is kept with the reply in the conversation's records. */
export interface KeptReview {
  review: Review;
  did: string;
}
export type ReviewState =
  | { kind: "running"; since: number; step: ReviewStep | null; did: string }
  /** Folded to one line when it was closed, and when the conversation is opened again. */
  | { kind: "done"; review: Review; did: string; open: boolean }
  /** `before`: what an earlier check found, back when this is closed. */
  | { kind: "trouble"; words: string; before?: ReviewState }
  /** Nothing on this computer can check it; `name` could, online. */
  | { kind: "askOnline"; name: string; before?: ReviewState };

export const REVIEW_EVENT = "yoai-review";
/** Asked for by a button under a reply; the chat page knows the rest. */
export const REVIEW_ASK_EVENT = "yoai-review-ask";
/** What REVIEW_ASK_EVENT carries: the reply, and a yes to an online model for this one check. */
export interface ReviewAsk { id: string; online?: boolean }
/** "Fix these": the words to send as the person's next message. */
export const REVIEW_FIX_EVENT = "yoai-review-fix";

const states = new Map<string, ReviewState>();

export const reviewOf = (id: string): ReviewState | null => states.get(id) ?? null;

function set(id: string, state: ReviewState | null): void {
  if (state) states.set(id, state);
  else states.delete(id);
  window.dispatchEvent(new CustomEvent(REVIEW_EVENT, { detail: id }));
}

export const closeReview = (id: string) => {
  const now = states.get(id);
  set(id, now?.kind === "done" ? { ...now, open: false } : now?.kind === "trouble" || now?.kind === "askOnline" ? (now.before ?? null) : null);
};
export const openReview = (id: string) => {
  const now = states.get(id);
  if (now?.kind === "done") set(id, { ...now, open: true });
};
/** What came back with a reply from the records, shown folded. */
export function seedReview(id: string, kept: KeptReview | undefined): void {
  if (kept && !states.has(id)) states.set(id, { kind: "done", ...kept, open: false });
}
/** Read from the records: another version may have written it. */
export function keptReview(v: unknown): KeptReview | undefined {
  const k = v as KeptReview | null | undefined;
  const ok = !!k?.review?.by?.model && [k.review.instructions, k.review.mistakes, k.review.unread].every(Array.isArray);
  return ok ? { review: k.review, did: typeof k.did === "string" ? k.did : "" } : undefined;
}
export const reviewRunning = () => [...states.values()].some((s) => s.kind === "running");

/** The online model the app would use when nothing here can (router.rs, ASK_ONLINE). */
export const askedOnline = (e: string) => /^ask-online:(.+)$/.exec(e)?.[1] ?? null;

export async function startReview(id: string, ask: { folder: string; ai: string; promptIndex: number; asked: string; did: string; online?: boolean }): Promise<KeptReview | null> {
  if (reviewRunning()) return null;
  const was = states.get(id);
  const before = was?.kind === "trouble" || was?.kind === "askOnline" ? was.before : was?.kind === "done" ? was : undefined;
  const mine = ++runs;
  back = { id, before };
  set(id, { kind: "running", since: Date.now(), step: null, did: ask.did });
  const { listen } = await import("@tauri-apps/api/event");
  const off = await listen<ReviewStep>("review-progress", (e) => {
    const now = states.get(id);
    if (mine === runs && now?.kind === "running") set(id, { ...now, step: e.payload });
  });
  try {
    if (mine !== runs) return null;
    const review = await invoke<Review>("review_changes", {
      folder: ask.folder,
      ai: ask.ai,
      promptIndex: ask.promptIndex,
      asked: ask.asked,
      did: { model: ask.did },
      online: !!ask.online,
    });
    if (mine !== runs) return null;
    set(id, { kind: "done", review, did: ask.did, open: true });
    return { review, did: ask.did };
  } catch (e) {
    const online = askedOnline(String(e));
    if (mine === runs) set(id, String(e) === "stopped" ? (before ?? null) : online ? { kind: "askOnline", name: online, before } : { kind: "trouble", words: String(e), before });
    return null;
  } finally {
    off();
  }
}

/** Counts reviews: one that was stopped changes nothing when it ends. */
let runs = 0;
let back: { id: string; before?: ReviewState } | null = null;

/** Gone at once; what an earlier check found is there again. */
export async function stopReview(): Promise<void> {
  runs++;
  if (back) set(back.id, back.before ?? null);
  await invoke<void>("stop_review").catch(() => {});
}

const many = (n: number, one: string, more = `${one}s`) => `${n} ${n === 1 ? one : more}`;

export function reviewTitle(r: Review): string {
  const all = r.instructions.length;
  if (!all) return r.mistakes.length ? `${many(r.mistakes.length, "mistake")} found` : "No mistakes found";
  const followed = r.instructions.filter((c) => c.verdict === "followed").length;
  const unclear = r.instructions.filter((c) => c.verdict === "unclear").length;
  if (unclear === all) return `${many(all, "instruction")} could not be judged`;
  return `${followed} of ${many(all, "instruction")} followed${unclear ? `, ${unclear} could not be judged` : ""}`;
}

export function reviewBy(r: Review, did: string, nameOf: (model: string) => string): string {
  const by = r.by.name ?? nameOf(r.by.model);
  const against = r.against ? ` against ${r.against}` : "";
  const misses = r.small ? " It is a small model, so it can miss things." : "";
  if (r.same) return `Checked${against} by the same model, ${by}, in a fresh session.${misses}`;
  const worker = r.did?.name ?? (did ? nameOf(did) : "");
  return `Checked${against} by ${by}.${worker ? ` The work was done by ${worker}.` : ""}${misses}`;
}

export function runningLine(s: ReviewStep | null, nameOf: (model: string) => string): string {
  if (!s) return "Reading what changed";
  const by = s.by.name ?? nameOf(s.by.model);
  const against = s.instructions ? ` against ${many(s.instructions, "instruction")}` : "";
  return `${by} is checking ${many(s.files, "changed file")}${against}${s.of > 1 ? `, part ${s.done + 1} of ${s.of}` : ""}`;
}

/** What the wait is like: a model on this computer takes its time. */
export function waitWords(s: ReviewStep | null, did: string): string {
  if (!s) return "Nothing is changed by this.";
  if (!/\.gguf$/i.test(s.by.model)) return "Nothing is changed by this.";
  return `Nothing is changed by this. ${s.by.model === did ? "It runs on this computer, so it can take a few minutes." : "It runs on this computer and may have to load first, so it can take a few minutes."}`;
}

/** Everything was followed and nothing was found: said in one line. */
export const allClear = (r: Review) => toFix(r) === 0 && !r.unread.length && r.instructions.every((c) => c.verdict === "followed");

export const placeWords = (p: ReviewPlace | null) => (p ? `${p.file}${p.line ? ` line ${p.line}` : ""}` : "");

/** What there is to fix: what was not followed, and the mistakes. */
export const toFix = (r: Review) => r.instructions.filter((c) => c.verdict === "notFollowed").length + r.mistakes.length;

/** The person's next message. What a check says is an opinion, so the AI is
 *  asked to look at each before it changes anything. */
export function fixWords(r: Review): string {
  const at = (p: ReviewPlace | null) => (p ? ` (${placeWords(p)})` : "");
  const lines = [
    ...r.instructions.filter((c) => c.verdict === "notFollowed").map((c) => `- This instruction was not followed: "${c.text}" ${c.why}${at(c.place)}`),
    ...r.mistakes.map((m) => `- ${m.what}${at(m.place)}`),
  ];
  return `A check of your changes found this. Look at each one, and fix what is right:\n\n${lines.join("\n")}`;
}

const VERDICT_WORDS = { followed: "Followed", notFollowed: "Not followed", unclear: "Could not tell" } as const;
/** The whole result as text, for the export of a conversation. */
export function reviewLines({ review: r, did }: KeptReview): string[] {
  const at = (p: ReviewPlace | null) => (p ? ` (${placeWords(p)})` : "");
  return [
    `**Review of the changes**: ${reviewTitle(r)}. ${reviewBy(r, did, (m) => m.replace(/^(online|external):|\.gguf$/gi, ""))}`,
    "",
    ...r.instructions.map((c) => `- ${VERDICT_WORDS[c.verdict] ?? "Could not tell"}: ${c.text}${c.why ? ` ${c.why}` : ""}${at(c.place)}`),
    ...r.mistakes.map((m) => `- Mistake: ${m.what}${at(m.place)}`),
    ...(r.unread.length ? [`- Not read: ${r.unread.join(", ")}`] : []),
  ];
}
