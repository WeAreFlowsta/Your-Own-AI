/**
 * The person's document library (src-tauri/src/corpus.rs): owned at the user
 * level, each AI granted access per document. "Add documents" on an AI's
 * Knowledge tab means "add to my library and give this AI access".
 */
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

export interface DocMeta {
  filename: string;
  path?: string;
  author?: string;
  title?: string;
  summary?: string;
  mine: boolean;
}

export interface DocRecord {
  doc_id: string;
  added_at: number;
  byte_size: number;
  chunk_count: number;
  meta: DocMeta;
  ai_ids: string[];
  /** How its link to the file stands (absent = linked, nothing to say). */
  link?: { offline_since?: number | null; online_only?: boolean; reread_at?: number | null; in_folder?: boolean; held_on?: string | null };
}

export interface ImportReport {
  added: DocRecord[];
  failed: { file: string; reason: string }[];
  already: number;
  /** Files read back into records that came from a backup without their text. */
  reread: number;
  cancelled: boolean;
}

export interface CorpusProgress {
  phase: 'reading' | 'embedding' | 'done';
  file: string;
  /** Inside one document: pieces remembered so far, of how many (0 = not yet known). */
  pieces_done?: number;
  pieces_total?: number;
  /** The AI the documents are being given to; empty for a re-read. */
  ai_id?: string;
  done: number;
  total: number;
  added: number;
  failed: number;
}

export interface RecallHit {
  doc_id: string;
  filename: string;
  idx: number;
  text: string;
  score: number;
  mine: boolean;
  /** The date the passage speaks from (seconds): its file's last change. */
  as_of: number;
}

/** Files and folders in; progress on `corpus-progress`; cancel with corpusCancel(). */
export function corpusImport(paths: string[], aiId: string, names: string[] = []): Promise<ImportReport> {
  return invoke<ImportReport>('corpus_import', { paths, aiId, names });
}

export interface RereadReport {
  restored: number;
  unmatched: number;
  remaining: number;
  failed: { file: string; reason: string }[];
  cancelled: boolean;
}

/** Look for every waiting record's file where it was last seen and read the ones that are there. */
export function corpusRelink(): Promise<RereadReport> {
  return invoke<RereadReport>('corpus_relink');
}

/** Read restored records' files again from the files or folders given (DocumentsNeedingFiles). */
export function corpusReread(paths: string[]): Promise<RereadReport> {
  return invoke<RereadReport>('corpus_reread', { paths });
}

export function corpusCancel(): Promise<void> {
  return invoke('corpus_cancel');
}

export function onCorpusProgress(cb: (p: CorpusProgress) => void): Promise<() => void> {
  return listen<CorpusProgress>('corpus-progress', (e) => cb(e.payload));
}

export function corpusDocuments(aiId?: string): Promise<DocRecord[]> {
  return invoke<DocRecord[]>('corpus_documents', { aiId: aiId ?? null });
}

/** Withholding the last grant removes the document from the library. */
export function corpusGrant(docId: string, aiId: string, on: boolean): Promise<void> {
  return invoke('corpus_grant', { docId, aiId, on });
}

export function corpusDelete(docId: string): Promise<void> {
  return invoke('corpus_delete', { docId });
}

/** A card written on the device (src/utils/documentSummaries.ts). */
export function corpusSetSummary(docId: string, summary: string | null): Promise<DocMeta> {
  return invoke<DocMeta>('corpus_set_summary', { docId, summary });
}

export function corpusSetMine(docId: string, mine: boolean): Promise<DocMeta> {
  return invoke<DocMeta>('corpus_set_mine', { docId, mine });
}

export function corpusRecall(aiId: string, query: number[], maxPassages = 8): Promise<RecallHit[]> {
  return invoke<RecallHit[]>('corpus_recall', { aiId, query, maxPassages });
}

export function corpusDocumentText(docId: string, maxChars: number): Promise<{ doc_id: string; filename: string; text: string; truncated: boolean; chunk_count: number }> {
  return invoke('corpus_document_text', { docId, maxChars });
}

const MIGRATED_KEY = 'corpusMigratedDocs';

/**
 * One-time move of document knowledge out of the per-AI embedding blobs into
 * the library (text and vectors are reused, nothing is re-embedded). Runs
 * once per launch until every AI's document chunks are gone; entries without
 * vectors (a restore in progress) wait for the re-embed and the next pass.
 */
export async function migrateLegacyDocuments(aiIds: string[]): Promise<number> {
  try {
    if (localStorage.getItem(MIGRATED_KEY) === '1') return 0;
  } catch {
    /* no storage */
  }
  const { getTranscriptEmbeddings, saveTranscriptEmbeddings } = await import('./transcriptMemory');
  let moved = 0;
  let leftover = false;
  for (const aiId of aiIds) {
    const all = await getTranscriptEmbeddings(aiId);
    const docs = new Map<string, { filename: string; size: number; passages: string[]; vectors: number[][]; ok: boolean }>();
    for (const e of all) {
      if (e.kind !== 'authored' || !e.source) continue;
      const d = docs.get(e.source.doc_id) ?? { filename: e.source.filename, size: e.source.size_bytes, passages: [], vectors: [], ok: true };
      d.passages.push(e.text);
      d.vectors.push(e.vector);
      if (!e.vector || e.vector.length === 0) d.ok = false;
      docs.set(e.source.doc_id, d);
    }
    if (docs.size === 0) continue;
    const movedIds = new Set<string>();
    for (const [docId, d] of docs) {
      if (!d.ok) {
        leftover = true;
        continue;
      }
      try {
        await invoke('corpus_import_prepared', { aiId, filename: d.filename, byteSize: d.size, passages: d.passages, vectors: d.vectors });
        movedIds.add(docId);
        moved += 1;
      } catch (e) {
        console.warn('[corpus] migration failed for', d.filename, e);
        leftover = true;
      }
    }
    if (movedIds.size > 0) {
      await saveTranscriptEmbeddings(aiId, all.filter((e) => !(e.kind === 'authored' && e.source && movedIds.has(e.source.doc_id))));
    }
  }
  if (!leftover) {
    try {
      localStorage.setItem(MIGRATED_KEY, '1');
    } catch {
      /* no storage */
    }
  }
  if (moved) console.log(`[corpus] moved ${moved} document(s) into the library`);
  return moved;
}

// ---- folders kept in sync (src-tauri/src/corpus/sync.rs)

export interface SyncedFolder {
  folder_id: string;
  added_at: number;
  last_scan_at: number | null;
  documents: number;
  meta: { path: string; ai_ids: string[]; kind?: string | null; /** A name to show in place of the folder's own. */ label?: string | null };
  /** False when the folder cannot be read right now (drive away, renamed). */
  reachable: boolean;
}

export interface FolderSyncReport {
  folder_id: string;
  folder: string;
  added: number;
  updated: number;
  removed: number;
  unchanged: number;
  /** Files kept in a cloud (OneDrive, iCloud, Dropbox): not read, not removed. */
  online_only: number;
  /** Documents you gave the AI yourself whose file went missing on this check: kept, marked offline. */
  offline: number;
  /** Still offline from an earlier check - state, not news. */
  still_offline?: number;
  /** Offline documents whose file turned up in this folder (the same words): found again, not added twice. */
  relinked?: number;
  failed: { file: string; reason: string }[];
  unreachable: boolean;
  cancelled: boolean;
}

/** Keep a folder in sync for this AI; returns its id. Run corpusFolderSync next. */
export function corpusFolderAdd(path: string, aiId: string, kind?: string): Promise<string> {
  return invoke<string>('corpus_folder_add', { path, aiId, kind: kind ?? null });
}

export function corpusFolders(): Promise<SyncedFolder[]> {
  return invoke<SyncedFolder[]>('corpus_folders');
}

/** Stop keeping a folder in sync; its documents stay unless removeDocuments. */
export function corpusFolderRemove(folderId: string, removeDocuments = false): Promise<void> {
  return invoke<void>('corpus_folder_remove', { folderId, removeDocuments });
}

/** One pass over one folder (or all). Progress on `corpus-progress`. Empty = a pass was already running. */
export function corpusFolderSync(folderId?: string): Promise<FolderSyncReport[]> {
  return invoke<FolderSyncReport[]>('corpus_folder_sync', { folderId: folderId ?? null });
}

/** A look at the synced folders and linked documents when a documents
 *  screen opens or the app comes back to the front - at most once every
 *  ten minutes across both (one `stat` per unchanged file; one run at a
 *  time). Best-effort: the screen shows what is there and the look
 *  corrects it through the library-changed event. */
let lastDocumentsLook = 0;
export function lookAtDocumentsSoon(): void {
  if (Date.now() - lastDocumentsLook < 10 * 60 * 1000) return;
  lastDocumentsLook = Date.now();
  corpusFolderSync()
    .then(async (reports) => {
      // Tell the folder lists what changed, in the words Check now uses.
      const changed = reports.some((r) => r.added + r.updated + r.removed + r.offline + (r.relinked ?? 0) > 0 || r.unreachable);
      if (changed) {
        const { emit } = await import('@tauri-apps/api/event');
        await emit('corpus-folders-synced', reports);
      }
    })
    .catch(() => { /* best-effort */ });
}

export function corpusFolderSyncCancel(): Promise<void> {
  return invoke<void>('corpus_folder_sync_cancel');
}

// ---- one document and its file (src-tauri/src/corpus/sync.rs)

/** Point one document at a file. Resolves true when the file was read in
 *  (different words), false when only its location was updated (same words). */
export function corpusRelinkOne(docId: string, path: string): Promise<boolean> {
  return invoke<boolean>('corpus_relink_one', { docId, path });
}

/** "Check again" on an offline document: is the file back where it was?
 *  Back with the same words = the row clears without a read; different
 *  words = read again in place. Rejects with a short reason otherwise. */
export function corpusCheckOne(docId: string): Promise<boolean> {
  return invoke<boolean>('corpus_check_one', { docId });
}

/** Read one document again from where it lives. */
export function corpusReadAgain(docId: string): Promise<void> {
  return invoke<void>('corpus_read_again', { docId });
}

export interface LocateReport {
  relinked: number;
  still_missing: number;
  failed: { file: string; reason: string }[];
}

/** A whole folder moved: documents that were under `oldDir` are looked for under `newDir`. */
export function corpusLocate(oldDir: string, newDir: string): Promise<LocateReport> {
  return invoke<LocateReport>('corpus_locate', { oldDir, newDir });
}

/** Look for every document that needs its file across this computer's own
 *  folders (home and the well-known ones; never a drive uninvited). A find
 *  must have the same words, not only the same name. */
export function corpusSearchMissing(): Promise<LocateReport> {
  return invoke<LocateReport>('corpus_search_missing');
}
