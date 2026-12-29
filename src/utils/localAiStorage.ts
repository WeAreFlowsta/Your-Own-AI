/**
 * Local AI Storage System
 * 
 * Manages user-created custom AIs in local-only mode using Tauri Store.
 * When user switches to cloud mode, these can be synced to Firestore.
 */

import { UserDefinedAI, LengthDisposition } from '../types';
import { withDeletedAi } from './deletedAis';
import { Store } from '@tauri-apps/plugin-store';
import { getDefaultPersonalities, getArchetypeById, RETIRED_ARCHETYPE_IDS } from '../data/bundled-archetypes';
import { MISSION_CORE } from '../data/missionCore';

/**
 * Migrate the old `responseLengthId` (chat/normal/report) → the new
 * `lengthDisposition`. Idempotent: passes through already-migrated values.
 */
export function toDisposition(old: string | undefined | null): LengthDisposition {
  switch (old) {
    case 'thorough':
    case 'balanced':
    case 'short':
    case 'conversational':
      return old;
    case 'report':
      return 'thorough';
    case 'normal':
      return 'balanced';
    case 'chat':
    default:
      return 'conversational';
  }
}

/** Ensure an AI loaded from the store uses the new fields (migrate the legacy
 *  `responseLengthId`). Legacy "report" was an always-report MODE, not a length —
 *  so it becomes a neutral length + `defaultMode: 'report'`. */
export function migrateAiDisposition(ai: UserDefinedAI): UserDefinedAI {
  if (ai.lengthDisposition && ai.defaultMode) return ai;
  const legacy = (ai as unknown as { responseLengthId?: string }).responseLengthId;
  const patched = { ...ai };
  if (!patched.lengthDisposition) {
    patched.lengthDisposition = legacy === 'report' ? 'balanced' : toDisposition(legacy);
  }
  if (!patched.defaultMode) {
    patched.defaultMode = legacy === 'report' ? 'report' : 'chat';
  }
  return patched;
}

const STORE_PATH = 'ai-data.json';
const CUSTOM_AIS_KEY = 'custom-ais';
/** Where the AIs deleted on any of the person's devices are noted (utils/deletedAis). */
const DELETED_AIS_KEY = 'deleted-ais';
const SYNC_STATUS_KEY = 'sync-status';
const DEFAULTS_SEEDED_KEY = 'defaults-seeded';

/** The archetype IDs of the three default AIs that ship with the app */
export const DEFAULT_ARCHETYPE_IDS = ['veebo', 'teresa', 'reeves'] as const;

let storeInstance: Store | null = null;

/**
 * Get or initialize the store instance
 */
/**
 * The AI configs belong to the signed-in identity's profile, so the store
 * is opened by the absolute path the Rust side resolves for this launch.
 */
export async function aiStorePath(): Promise<string> {
  try {
    const { invoke } = await import('@tauri-apps/api/core');
    return await invoke<string>('profile_store_path', { name: STORE_PATH });
  } catch {
    return STORE_PATH;
  }
}

async function getStore(): Promise<Store> {
  if (!storeInstance) {
    storeInstance = await Store.load(await aiStorePath());
  }
  return storeInstance;
}

/** One change to the stored list of AIs at a time. Every change reads the
 *  list, alters it and writes it whole. Two of them under way at once (an
 *  AI given its key while the welcome renames it) each wrote the list it
 *  had read, and the second put back what the first had changed: one
 *  starter AI kept its old name on a slow first launch. In line, each reads
 *  what the one before it wrote. */
let aisInLine: Promise<unknown> = Promise.resolve();
export function oneAtATime<T>(change: () => Promise<T>): Promise<T> {
  const run = aisInLine.then(change, change);
  aisInLine = run.catch(() => undefined);
  return run;
}

/**
 * Seed default AIs (Veebo, Teresa, Reeves) into the store on first launch.
 * Migrates any existing preferences from localStorage.
 * Idempotent — skips if already seeded or if the AIs already exist.
 */
export async function seedDefaultAisIfNeeded(): Promise<void> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();

    // Check if already seeded
    const alreadySeeded = await store.get<boolean>(DEFAULTS_SEEDED_KEY);
    if (!alreadySeeded) {

    const existingAis = await store.get<UserDefinedAI[]>(CUSTOM_AIS_KEY) || [];

    // Read any existing preferences from localStorage (migration)
    let oldPrefs: Record<string, { model?: string; responseLengthId?: string; useEmojis?: boolean; status?: string }> = {};
    try {
      const stored = localStorage.getItem('defaultAiPreferences');
      if (stored) {
        oldPrefs = JSON.parse(stored);
      }
    } catch {
      // Ignore parse errors
    }

    // Default AI display names and descriptions (archetypes provide the system prompts)
    const defaultAiNames: Record<string, { name: string; description: string }> = {
      veebo: { name: 'Veebo', description: '{name} is an AI with a {personality} personality - witty and truth-seeking. Answers come from {models}. {mode.sentence} {tools.sentence}' },
      teresa: { name: 'Teresa', description: '{name} is an AI with a {personality} personality - nurturing, empathetic and empowering. Answers come from {models}. {mode.sentence} {tools.sentence}' },
      reeves: { name: 'Reeves', description: '{name} is an AI with a {personality} personality - helpful and insightful. Answers come from {models}. {mode.sentence} {tools.sentence}' },
    };

    const defaults = getDefaultPersonalities();
    const newAis: UserDefinedAI[] = [];

    for (const [slotIndex, archetype] of defaults.entries()) {
      // Check if we already have an AI based on this archetype
      const alreadyHas = existingAis.some(ai => ai.baseArchetypeId === archetype.id);
      if (alreadyHas) continue;

      const prefs = oldPrefs[archetype.id] || {};
      const display = defaultAiNames[archetype.id] || { name: archetype.name, description: archetype.description };

      const ai: UserDefinedAI = {
        id: `local-${Date.now()}-${Math.random().toString(36).slice(2, 11)}`,
        name: display.name,
        description: display.description,
        baseArchetypeId: archetype.id,
        // Default to Auto (offline) so every AI always has a valid model — the
        // router picks the best downloaded model per query, no manual selection.
        model: prefs.model || 'auto:offline',
        systemPrompt: archetype.systemPromptTemplate,
        status: (prefs.status as 'active' | 'inactive') || 'active',
        lengthDisposition: toDisposition(prefs.responseLengthId),
        defaultMode: 'chat',
        useEmojis: prefs.useEmojis ?? false,
        // Slots follow DEFAULT_ARCHETYPE_IDS (Veebo 1, Teresa 2, Reeves 3), the same on every install.
        seedSlot: ((DEFAULT_ARCHETYPE_IDS as readonly string[]).indexOf(archetype.id) + 1 || slotIndex + 1) as 1 | 2 | 3,
        // When this install seeded it: between two installs' unused starters
        // the earlier one is the identity's (config_sync.rs `starter_gives_way`).
        seededAt: Date.now(),
      };

      newAis.push(ai);
    }

    if (newAis.length > 0) {
      const allAis = [...newAis, ...existingAis];
      await store.set(CUSTOM_AIS_KEY, allAis);
      console.log(`[LocalAiStorage] Seeded ${newAis.length} default AIs`);
    }

      await store.set(DEFAULTS_SEEDED_KEY, true);
      await store.save();

      // Clean up old localStorage preferences
      localStorage.removeItem('defaultAiPreferences');
    }

    // Ensure default AI thumbnails exist on disk as custom thumbnails
    const { invoke } = await import('@tauri-apps/api/core');
    const defaultThumbSources: Record<string, string> = {
      veebo: '/bundled/veebo.jpg',
      teresa: '/bundled/teresa.jpg',
      reeves: '/bundled/reeves.jpg',
    };
    const allAis = await store.get<UserDefinedAI[]>(CUSTOM_AIS_KEY) || [];
    // The character faces, read once: a picture equal to one is a default
    // face, which the AI's own picture from another device may replace.
    const defaultFaces: Record<string, Uint8Array | null> = {};
    const defaultFace = async (source: string): Promise<Uint8Array | null> => {
      if (!(source in defaultFaces)) {
        try {
          defaultFaces[source] = new Uint8Array(await (await fetch(source)).arrayBuffer());
        } catch {
          defaultFaces[source] = null;
        }
      }
      return defaultFaces[source];
    };
    const sameBytes = (a: number[], b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);
    for (const ai of allAis) {
      const thumbSource = defaultThumbSources[ai.baseArchetypeId];
      if (!thumbSource) continue;
      // Check if custom thumbnail already exists on disk
      try {
        const existing = await invoke<number[]>('get_ai_thumbnail', { aiId: ai.id });
        // A default face saved before it was marked as one (before 0.9.0-beta.9)
        // is marked now, so the AI's own picture can still arrive.
        const face = await defaultFace(thumbSource);
        if (face && sameBytes(existing, face)) {
          await invoke('save_ai_thumbnail', { aiId: ai.id, thumbnailData: existing, isDefault: true });
        }
      } catch {
        // A picture still under an earlier key (a synced AI re-keyed before
        // pictures followed it, 0.9.0-beta.3..5) is this AI's own: move it
        // rather than cover it with the character's face.
        const earlier = [ai.foundingKey, (ai as { restoredFromId?: string }).restoredFromId]
          .filter((k): k is string => !!k && k !== ai.id);
        let moved = false;
        for (const key of earlier) {
          try {
            const data = await invoke<number[]>('get_ai_thumbnail', { aiId: key });
            await invoke('save_ai_thumbnail', { aiId: ai.id, thumbnailData: data });
            await invoke('delete_ai_thumbnail', { aiId: key });
            moved = true;
            break;
          } catch { /* not under this key */ }
        }
        if (moved) continue;
        // No custom thumbnail on disk — save the default character face,
        // marked as one: the AI's own picture replaces it when it arrives.
        try {
          const face = await defaultFace(thumbSource);
          if (!face) throw new Error('the default face did not load');
          await invoke('save_ai_thumbnail', {
            aiId: ai.id,
            thumbnailData: Array.from(face),
            isDefault: true,
          });
          console.log(`[LocalAiStorage] Saved default thumbnail for ${ai.name}`);
        } catch (err) {
          console.warn(`[LocalAiStorage] Failed to save thumbnail for ${ai.name}:`, err);
        }
      }
    }
  } catch (error) {
    console.error('[LocalAiStorage] Error seeding default AIs:', error);
  }
  });
}

/**
 * Re-seed any missing default AIs (e.g. after user deleted them and wants them back)
 */
export async function reseedMissingDefaults(): Promise<UserDefinedAI[]> {
  return oneAtATime(async () => {
  const store = await getStore();
  const existingAis = await store.get<UserDefinedAI[]>(CUSTOM_AIS_KEY) || [];

  const defaultAiNames: Record<string, { name: string; description: string }> = {
    veebo: { name: 'Veebo', description: '{name} is an AI with a {personality} personality - witty and truth-seeking. Answers come from {models}. {mode.sentence} {tools.sentence}' },
    teresa: { name: 'Teresa', description: '{name} is an AI with a {personality} personality - nurturing, empathetic and empowering. Answers come from {models}. {mode.sentence} {tools.sentence}' },
    reeves: { name: 'Reeves', description: '{name} is an AI with a {personality} personality - helpful and insightful. Answers come from {models}. {mode.sentence} {tools.sentence}' },
  };

  const defaults = getDefaultPersonalities();
  const restored: UserDefinedAI[] = [];

  for (const archetype of defaults) {
    // Check if we already have an AI based on this archetype
    const alreadyHas = existingAis.some(ai => ai.baseArchetypeId === archetype.id);
    if (alreadyHas) continue;

    const display = defaultAiNames[archetype.id] || { name: archetype.name, description: archetype.description };

    const ai: UserDefinedAI = {
      id: `local-${Date.now()}-${Math.random().toString(36).slice(2, 11)}`,
      name: display.name,
      description: display.description,
      baseArchetypeId: archetype.id,
      model: 'auto:offline',
      systemPrompt: archetype.systemPromptTemplate,
      status: 'active',
      lengthDisposition: 'balanced',
      defaultMode: 'chat',
      useEmojis: false,
    };

    restored.push(ai);
  }

  if (restored.length > 0) {
    const allAis = [...restored, ...existingAis];
    await store.set(CUSTOM_AIS_KEY, allAis);
    await store.save();
    console.log(`[LocalAiStorage] Restored ${restored.length} default AIs`);
  }

  return restored;
  });
}

/**
 * Get all locally stored custom AIs
 */
/**
 * Materialize each AI's stored systemPrompt as the CURRENT mission-core + its
 * archetype's live persona template. The in-app chat resolves the template live,
 * but the inference API (Rust) reads this stored prompt — so republishing it here
 * keeps the API's persona identical to in-app, from one source (the templates).
 * Only writes when something actually changed (a persona update or new template).
 */
export async function republishStoredPersonas(): Promise<void> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();
    const ais = (await store.get<UserDefinedAI[]>(CUSTOM_AIS_KEY)) || [];
    if (ais.length === 0) return;
    let changed = false;
    const next = ais.map((ai) => {
      // An AI still on a personality retired on 2026-10-08 follows its twin.
      const archetype = getArchetypeById(RETIRED_ARCHETYPE_IDS[ai.baseArchetypeId] ?? ai.baseArchetypeId);
      const freshPrompt = archetype
        ? `${MISSION_CORE}\n\n${archetype.systemPromptTemplate}`
        : ai.systemPrompt;
      // Migrate AIs with no model to Auto (offline). An empty model breaks the
      // inference API ("no model configured") and in-app silently rode the
      // globally-loaded model; Auto is always valid and router-picked.
      const model = ai.model && ai.model.trim() ? ai.model : 'auto:offline';
      if (ai.systemPrompt === freshPrompt && ai.model === model) return ai;
      changed = true;
      return { ...ai, systemPrompt: freshPrompt, model };
    });
    if (changed) {
      await store.set(CUSTOM_AIS_KEY, next);
      await store.save();
      console.log('[LocalAiStorage] Republished stored personas to current templates (for the inference API)');
    }
  } catch (e) {
    console.error('[LocalAiStorage] republishStoredPersonas failed:', e);
  }
  });
}

/** The AIs the person sees: every stored AI but a twin folded into another
 *  (two starters that are one AI to the person; `config_sync.rs`
 *  `fold_twins`). A folded twin stays stored, with its cell and its records;
 *  its conversations and memory show under the AI it is folded into. */
export async function getLocalCustomAis(): Promise<UserDefinedAI[]> {
  const stored = await getStoredCustomAis();
  if (stored.some((ai) => ai.foldedInto)) {
    // What was chosen for the twin on this computer was chosen for this AI.
    try {
      const { carryToolsModesOfFoldedTwins } = await import("./agentPermissions");
      carryToolsModesOfFoldedTwins(stored);
    } catch { /* a convenience; never in the way of the list */ }
  }
  return stored.filter((ai) => !ai.foldedInto);
}

/** Every stored AI, folded twins included: for writing the list back, and
 *  for whatever walks every chain on this device. */
export async function getStoredCustomAis(): Promise<UserDefinedAI[]> {
  try {
    const store = await getStore();
    const ais = await store.get<UserDefinedAI[]>(CUSTOM_AIS_KEY);
    
    if (!ais) {
      console.log('[LocalAiStorage] No custom AIs found, returning empty array');
      return [];
    }
    
    console.log(`[LocalAiStorage] Retrieved ${ais.length} custom AIs`);
    // Migrate any legacy responseLengthId → lengthDisposition on read.
    const taken = new Set(ais.map((a) => a.seedSlot).filter(Boolean));
    return ais.map(migrateAiDisposition).map((ai) => {
      const twin = RETIRED_ARCHETYPE_IDS[ai.baseArchetypeId];
      const out = twin ? { ...ai, baseArchetypeId: twin } : ai;
      // Seeded before the slot stamp existed: a starter still on its seed
      // personality takes that slot (best effort, read-only; an edited one
      // stays unslotted and is treated as the person's own AI).
      let withSlot = out;
      if (out.seedSlot === undefined) {
        const slot = (DEFAULT_ARCHETYPE_IDS as readonly string[]).indexOf(out.baseArchetypeId) + 1;
        if (slot > 0 && !taken.has(slot as 1 | 2 | 3)) {
          taken.add(slot as 1 | 2 | 3);
          withSlot = { ...out, seedSlot: slot as 1 | 2 | 3 };
        }
      }
      // An AI from before the founding key existed: its agent on this device
      // is the first it ever had, so that is its address (read-only until
      // its next write persists it).
      if (!withSlot.foundingKey && withSlot.agentPubKey) {
        withSlot = { ...withSlot, foundingKey: withSlot.agentPubKey };
      }
      return withSlot;
    });
  } catch (error) {
    console.error('[LocalAiStorage] Error getting custom AIs:', error);
    return [];
  }
}

/**
 * Save a new custom AI locally
 */
/** Tell the Rust side an AI was saved here: the AIs reach the person's
 *  other devices in the Vault backup, which this schedules (debounced). */
function noteAiConfigsChanged(): void {
  import('@tauri-apps/api/core')
    .then(({ invoke }) => invoke('note_ai_configs_changed'))
    .catch(() => {});
}

export async function saveLocalCustomAi(ai: Omit<UserDefinedAI, 'id' | 'status'>): Promise<UserDefinedAI> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();
    const existingAis = await getStoredCustomAis();
    
    // Generate a unique ID with "local-" prefix
    const newAi: UserDefinedAI = {
      ...ai,
      id: `local-${Date.now()}-${Math.random().toString(36).substr(2, 9)}`,
      status: 'active',
      updatedAt: Date.now(),
    };
    
    const updatedAis = [...existingAis, newAi];
    await store.set(CUSTOM_AIS_KEY, updatedAis);
    await store.save();
    noteAiConfigsChanged();
    
    console.log('[LocalAiStorage] Saved new custom AI:', newAi.id, newAi.name);
    return newAi;
  } catch (error) {
    console.error('[LocalAiStorage] Error saving custom AI:', error);
    throw new Error('Failed to save custom AI locally');
  }
  });
}

/**
 * Update an existing custom AI locally
 */
export async function updateLocalCustomAi(
  id: string, 
  updates: Partial<UserDefinedAI>
): Promise<UserDefinedAI | null> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();
    const existingAis = await getStoredCustomAis();
    
    const aiIndex = existingAis.findIndex(ai => ai.id === id);
    if (aiIndex === -1) {
      console.warn('[LocalAiStorage] AI not found for update:', id);
      return null;
    }
    
    // A person's edit is stamped so the newest wins across devices; a key
    // change or a model pin (per device) is not an edit.
    const DEVICE_ONLY: ReadonlySet<string> = new Set(['id', 'agentPubKey', 'foundingKey', 'restoredFromId', 'model', 'seedSlot', 'updatedAt']);
    const isEdit = Object.keys(updates).some((k) => !DEVICE_ONLY.has(k));
    const updatedAi: UserDefinedAI = {
      ...existingAis[aiIndex],
      ...updates,
      ...(isEdit ? { updatedAt: Date.now() } : {}),
    };
    
    existingAis[aiIndex] = updatedAi;
    await store.set(CUSTOM_AIS_KEY, existingAis);
    await store.save();
    noteAiConfigsChanged();
    
    console.log('[LocalAiStorage] Updated custom AI:', id, updatedAi.name);
    return updatedAi;
  } catch (error) {
    console.error('[LocalAiStorage] Error updating custom AI:', error);
    throw new Error('Failed to update custom AI locally');
  }
  });
}

/**
 * Delete a custom AI locally
 */
export async function deleteLocalCustomAi(id: string): Promise<boolean> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();
    const existingAis = await getStoredCustomAis();
    
    const filteredAis = existingAis.filter(ai => ai.id !== id);
    
    if (filteredAis.length === existingAis.length) {
      console.warn('[LocalAiStorage] AI not found for deletion:', id);
      return false;
    }
    
    // The delete is recorded before the AI goes, in the same save: a list
    // without the AI and without the record would have it handed back by
    // the next device that still holds it.
    const gone = existingAis.find(ai => ai.id === id);
    const founding = gone?.foundingKey || gone?.agentPubKey || '';
    if (founding) await store.set(DELETED_AIS_KEY, withDeletedAi(await store.get(DELETED_AIS_KEY), founding, Date.now()));
    await store.set(CUSTOM_AIS_KEY, filteredAis);
    await store.save();
    noteAiConfigsChanged();
    
    console.log('[LocalAiStorage] Deleted custom AI:', id);
    return true;
  } catch (error) {
    console.error('[LocalAiStorage] Error deleting custom AI:', error);
    throw new Error('Failed to delete custom AI locally');
  }
  });
}

/**
 * Update custom AI status (active/inactive)
 */
export async function updateLocalCustomAiStatus(
  id: string, 
  status: 'active' | 'inactive'
): Promise<UserDefinedAI | null> {
  return updateLocalCustomAi(id, { status });
}

/**
 * Get sync status information
 */
export async function getSyncStatus(): Promise<{ lastSyncTime: string; userId: string } | null> {
  try {
    const store = await getStore();
    const status = await store.get<{ lastSyncTime: string; userId: string }>(SYNC_STATUS_KEY);
    return status || null;
  } catch (error) {
    console.error('[LocalAiStorage] Error getting sync status:', error);
    return null;
  }
}

/**
 * Sync local AIs to cloud (called when user logs in)
 * This is a placeholder for Phase 2 when we implement cloud sync
 */
export async function syncLocalAisToCloud(
  userId: string,
  uploadFn: (ai: UserDefinedAI) => Promise<string>
): Promise<{ synced: number; failed: number }> {
  try {
    const store = await getStore();
    const localAis = await getStoredCustomAis();
    
    // Filter AIs that haven't been synced yet (have "local-" prefix)
    const unsyncedAis = localAis.filter(ai => ai.id.startsWith('local-'));
    
    if (unsyncedAis.length === 0) {
      console.log('[LocalAiStorage] No unsynced AIs to upload');
      return { synced: 0, failed: 0 };
    }
    
    console.log(`[LocalAiStorage] Syncing ${unsyncedAis.length} local AIs to cloud...`);
    
    let syncedCount = 0;
    let failedCount = 0;
    const syncedAis: UserDefinedAI[] = [];
    
    for (const localAi of unsyncedAis) {
      try {
        // Upload to cloud and get the new cloud ID
        const cloudId = await uploadFn(localAi);
        
        // Update the local AI with the cloud ID
        const syncedAi: UserDefinedAI = {
          ...localAi,
          id: cloudId
        };
        
        syncedAis.push(syncedAi);
        syncedCount++;
        console.log(`[LocalAiStorage] Synced AI: ${localAi.name} (${localAi.id} → ${cloudId})`);
      } catch (error) {
        console.error(`[LocalAiStorage] Failed to sync AI: ${localAi.name}`, error);
        // Keep the local version if sync fails
        syncedAis.push(localAi);
        failedCount++;
      }
    }
    
    // Replace local AIs with synced versions
    const keptAis = localAis.filter(ai => !ai.id.startsWith('local-'));
    const allAis = [...keptAis, ...syncedAis];
    
    await store.set(CUSTOM_AIS_KEY, allAis);
    await store.set(SYNC_STATUS_KEY, {
      lastSyncTime: new Date().toISOString(),
      userId
    });
    await store.save();
    
    console.log(`[LocalAiStorage] Sync completed: ${syncedCount} synced, ${failedCount} failed`);
    return { synced: syncedCount, failed: failedCount };
    
  } catch (error) {
    console.error('[LocalAiStorage] Error syncing to cloud:', error);
    throw new Error('Failed to sync local AIs to cloud');
  }
}

/**
 * Merge cloud AIs into local storage (called after login)
 */
export async function mergeCloudAisToLocal(cloudAis: UserDefinedAI[]): Promise<void> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();
    const localAis = await getStoredCustomAis();
    
    // Keep local-only AIs and add/update cloud AIs
    const localOnlyAis = localAis.filter(ai => ai.id.startsWith('local-'));
    // const _cloudAiIds = new Set(cloudAis.map(ai => ai.id));
    
    // Combine: local-only AIs + all cloud AIs
    const mergedAis = [...localOnlyAis, ...cloudAis];
    
    await store.set(CUSTOM_AIS_KEY, mergedAis);
    await store.save();
    
    console.log(`[LocalAiStorage] Merged ${cloudAis.length} cloud AIs with ${localOnlyAis.length} local-only AIs`);
  } catch (error) {
    console.error('[LocalAiStorage] Error merging cloud AIs:', error);
    throw new Error('Failed to merge cloud AIs to local storage');
  }
  });
}

/**
 * Clear all locally stored AIs (use when logging out or resetting)
 */
export async function clearLocalAis(): Promise<void> {
  return oneAtATime(async () => {
  try {
    const store = await getStore();
    await store.set(CUSTOM_AIS_KEY, []);
    await store.set(SYNC_STATUS_KEY, null);
    await store.save();
    
    console.log('[LocalAiStorage] Cleared all local AIs');
  } catch (error) {
    console.error('[LocalAiStorage] Error clearing local AIs:', error);
    throw new Error('Failed to clear local AIs');
  }
  });
}

/**
 * Get count of unsynced (local-only) AIs
 */
export async function getUnsyncedAisCount(): Promise<number> {
  try {
    const localAis = await getStoredCustomAis();
    const unsyncedCount = localAis.filter(ai => ai.id.startsWith('local-')).length;
    return unsyncedCount;
  } catch (error) {
    console.error('[LocalAiStorage] Error getting unsynced count:', error);
    return 0;
  }
}
