/**
 * AiDataContext (Qwik) - Manages AI personalities and custom AIs
 *
 * State is held in a reactive store via createContextId.
 * Actions are provided via useAiDataActions() hook.
 */

import { copiesDeleted } from "../utils/projectCopy";
import { pictureAddress } from "../utils/aiPictures";
import {
  createContextId,
  useContext,
  useContextProvider,
  useStore,
  useVisibleTask$,
  $,
  component$,
  Slot,
} from "@builder.io/qwik";
import type {
  Archetype,
  UserDefinedAI,
  CreateUserAiData,
  UpdateUserAiData,
  ResponseLengthOption,
} from "../types";
import { bundledArchetypes } from "../data/bundled-archetypes";
import { responseLengthOptions as bundledResponseLengths } from "../data/response-lengths";
import { invoke } from "@tauri-apps/api/core";
import {
  getLocalCustomAis,
  saveLocalCustomAi,
  updateLocalCustomAi,
  deleteLocalCustomAi,
  updateLocalCustomAiStatus,
  seedDefaultAisIfNeeded,
  republishStoredPersonas,
} from "../utils/localAiStorage";

export interface AiDataState {
  archetypeTemplates: Archetype[];
  userDefinedAis: UserDefinedAI[];
  thumbnailObjectUrls: Record<string, string>;
  archetypeDefaultThumbnailsMap: Record<string, string>;
  responseLengthOptions: ResponseLengthOption[];
  isLoadingArchetypes: boolean;
  isLoadingUserAis: boolean;
  isInitialized: boolean;
  archetypesError: string | null;
  userAisError: string | null;
  /** Startup Vault-restore outcome the user must see (restore failed or was
   *  partial); null when nothing needs attention. Dismissable in the UI. */
  startupRestoreWarning: string | null;
  /** Agent provisioning gave up (conductor never came up, or every install
   *  failed the same way). Chat still works; records are paused. Dismissable. */
  provisioningWarning: string | null;
}

export const AiDataContext = createContextId<AiDataState>("app.aidata");


/** An AI's picture: under its id, else under its founding key (an AI that
 *  arrived from another device took its picture under that key; a re-key
 *  before 0.9.0-beta.6 left it there) - moved to the id when found. */
async function readAiThumbnail(ai: { id: string; foundingKey?: string }): Promise<number[]> {
  try {
    return await invoke<number[]>("get_ai_thumbnail", { aiId: ai.id });
  } catch (e) {
    if (!ai.foundingKey || ai.foundingKey === ai.id) throw e;
    const data = await invoke<number[]>("get_ai_thumbnail", { aiId: ai.foundingKey });
    await invoke("save_ai_thumbnail", { aiId: ai.id, thumbnailData: data });
    await invoke("delete_ai_thumbnail", { aiId: ai.foundingKey });
    return data;
  }
}

export const AiDataProvider = component$(() => {
  const state = useStore<AiDataState>(
    {
      archetypeTemplates: [],
      userDefinedAis: [],
      thumbnailObjectUrls: {},
      archetypeDefaultThumbnailsMap: {},
      responseLengthOptions: bundledResponseLengths,
      isLoadingArchetypes: false,
      isLoadingUserAis: false,
      isInitialized: false,
      archetypesError: null,
      userAisError: null,
      startupRestoreWarning: null,
      provisioningWarning: null,
    },
    { deep: true }
  );

  // Load archetypes, user AIs, and preferences on mount
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async () => {
    // Load archetypes (always bundled for now)
    state.isLoadingArchetypes = true;
    try {
      state.archetypeTemplates = bundledArchetypes;
      console.log(
        `[AiDataContext] Loaded ${bundledArchetypes.length} bundled archetypes`
      );

      const thumbnailsMap: Record<string, string> = {};
      bundledArchetypes.forEach((archetype) => {
        thumbnailsMap[archetype.id] =
          archetype.thumbnailPath || "/generic-ai-placeholder.svg";
      });
      state.archetypeDefaultThumbnailsMap = thumbnailsMap;
    } catch (error) {
      console.error("[AiDataContext] Error loading archetypes:", error);
      state.archetypesError =
        error instanceof Error ? error.message : "Failed to load archetypes";
      state.archetypeTemplates = bundledArchetypes;
    } finally {
      state.isLoadingArchetypes = false;
    }

    // Helper to update loading overlay text
    const setLoadingText = (text: string) => {
      const el = document.getElementById("app-loading-text");
      if (el) el.textContent = text;
    };

    // Seed default AIs on first launch (migrates localStorage prefs if any)
    await seedDefaultAisIfNeeded();

    // Keep each AI's stored prompt = current mission-core + live persona, so the
    // inference API (which reads the stored prompt) matches in-app chat.
    await republishStoredPersonas();

    // Finish a device restore begun with "Restore key from Vault": that flow
    // relaunches the app holding the right key but none of the conversations,
    // leaving a restore-pending marker. Complete the user's one intent here,
    // visibly, before the AI list loads - this happens once, on a new machine,
    // and nobody should have to find a second button. The conductor may still
    // be starting, so retry; any other failure leaves the marker in place and
    // the manual button in Settings as the fallback.
    try {
      const restorePending = await invoke<boolean>("vault_restore_pending");
      if (restorePending) {
        setLoadingText("Restoring your conversations from your Vault…");
        // Up to about two minutes: after a key swap or on a slow machine the
        // AIs' cells are still being installed for a while (the restore waits
        // for the records the same two minutes).
        for (let attempt = 0; attempt < 60; attempt++) {
          try {
            const stats = await invoke<{ missing_objects?: number; missing_records?: number; orphan_entries?: number; island?: string | null; conversations_restored?: number; conversations_preserved?: number }>(
              "vault_restore_conversations"
            );
            console.log("[AiDataContext] Startup restore complete:", stats);
            const n = (stats.conversations_restored ?? 0) + (stats.conversations_preserved ?? 0);
            if (stats.island && n > 0) {
              // This device's own earlier conversations joined the identity's
              // network (none: nothing to say - 10-17 showed "0 conversations").
              const { announceActivity } = await import("../utils/activity");
              announceActivity({
                id: "island-merge",
                title: "Your earlier conversations on this device joined your identity",
                detail: n === 1 ? "1 conversation" : `${n} conversations`,
                state: "done",
                ttlMs: 30000,
              });
            }
            // A restore that dropped anything must say so - silence here
            // used to turn permanent data loss into a normal-looking boot.
            const missing = stats.missing_objects ?? 0;
            const orphans = stats.orphan_entries ?? 0;
            if (missing > 0 || orphans > 0) {
              state.startupRestoreWarning =
                `Restored from your Vault; ${missing + orphans} item${missing + orphans === 1 ? "" : "s"} couldn't be read.`;
            }
            break;
          } catch (e) {
            if (String(e).includes("still starting")) {
              await new Promise((r) => setTimeout(r, 2000));
            } else {
              console.warn("[AiDataContext] Startup restore failed (Settings button remains):", e);
              // The restore-pending marker stays on disk, so backups stay
              // suspended and the next launch retries - tell the user
              // instead of booting as if nothing happened.
              state.startupRestoreWarning =
                "Restoring from your Vault didn't finish. It retries next launch; backups wait until then.";
              break;
            }
          }
        }
      }
    } catch (e) {
      console.warn("[AiDataContext] Restore-pending check failed:", e);
    }

    // Load all AIs (defaults + custom, now unified in one store)
    setLoadingText("Loading your AIs...");
    state.isLoadingUserAis = true;
    try {
      const localAis = await getLocalCustomAis();
      state.userDefinedAis = localAis;
      console.log(
        `[AiDataContext] Loaded ${localAis.length} AIs from local storage`
      );
    } catch (error) {
      console.error("[AiDataContext] Error loading AIs:", error);
      state.userAisError =
        error instanceof Error ? error.message : "Failed to load AIs";
      state.userDefinedAis = [];
    } finally {
      state.isLoadingUserAis = false;
    }

    // Ids changed by provisioning (old -> new). Provisioning can run in the
    // background while the pictures load below; both ends apply this, so the
    // pictures end up under the new ids whichever finishes first.
    const renamedIds = new Map<string, string>();
    const followRenames = (urls: Record<string, string>): Record<string, string> => {
      const out = { ...urls };
      for (const [oldId, newId] of renamedIds) {
        if (out[oldId]) {
          out[newId] = out[oldId];
          delete out[oldId];
        }
      }
      return out;
    };

    // Provision Holochain agents for all AIs (assigns agent pub keys)
    if (state.userDefinedAis.length > 0) {
      const runProvisioning = async () => {
        try {
          const { provisionAllAgents } = await import(
            "../utils/holochainTranscripts"
          );
          const aiIds = state.userDefinedAis.map((ai) => ai.id);
          console.log(`[AiDataContext] Provisioning ${aiIds.length} AI agents...`);

          // Retry while the conductor is still starting - with backoff, not a
          // fixed 2s hammer (a beta box once retried failing installs every 2s
          // for hours, silently). A hard install error is NOT retried: it
          // fails identically every time; give up and tell the user instead.
          // CellDisabled is transient despite arriving as an error: on a
          // slow or busy machine the conductor enables cells in a wave that
          // outlives the Rust-side retry budget (seen live: every cell
          // enabled ~70s after "ready", seconds AFTER provisioning had
          // permanently given up) - so it rides the ladder too, and the two
          // longest rungs exist to outlast that wave.
          const delays = [1000, 2000, 4000, 8000, 15000, 30000, 45000, 60000];
          let agentKeys: Record<string, string> = {};
          for (let attempt = 0; ; attempt++) {
            try {
              agentKeys = await provisionAllAgents(aiIds);
              state.provisioningWarning = null;
              break;
            } catch (e) {
              const msg = e instanceof Error ? e.message : String(e);
              const transient =
                msg.includes("still starting") || msg.includes("CellDisabled");
              if (transient && attempt < delays.length) {
                console.log(
                  `[AiDataContext] Conductor starting, retrying in ${delays[attempt]}ms (${attempt + 1}/${delays.length})`
                );
                await new Promise((r) => setTimeout(r, delays[attempt]));
                continue;
              }
              console.warn("[AiDataContext] Agent provisioning gave up:", msg);
              state.provisioningWarning =
                "Couldn't set up your records this session, so new chats aren't saved. Restarting usually fixes it.";
              break;
            }
          }

          // Set AI IDs to their agent pub keys (the canonical identifier)
          for (const ai of state.userDefinedAis) {
            const pubKey = agentKeys[ai.id];
            if (pubKey && ai.id !== pubKey) {
              const oldId = ai.id;
              ai.agentPubKey = pubKey;
              ai.id = pubKey;
              // The first agent this AI ever had is its address everywhere.
              if (!ai.foundingKey) ai.foundingKey = pubKey;
              await updateLocalCustomAi(oldId, { id: pubKey, agentPubKey: pubKey, foundingKey: ai.foundingKey } as any);
              // Migrate thumbnail to new ID
              try {
                const thumbData = await invoke<number[]>('get_ai_thumbnail', { aiId: oldId });
                await invoke('save_ai_thumbnail', { aiId: pubKey, thumbnailData: thumbData });
                await invoke('delete_ai_thumbnail', { aiId: oldId });
              } catch {
                // No thumbnail to migrate
              }
              console.log(`[AiDataContext] AI ${ai.name}: ${oldId} → ${pubKey.slice(0, 16)}...`);
              renamedIds.set(oldId, pubKey);
            } else if (pubKey) {
              ai.agentPubKey = pubKey;
            }
          }
          // Pictures already shown follow the new ids. This runs in the
          // background after the pictures loaded when every AI had a key:
          // after a join's restart re-keyed every AI, the cards looked under
          // the new ids and showed the character faces until a reload (10-17).
          if (renamedIds.size > 0) state.thumbnailObjectUrls = followRenames(state.thumbnailObjectUrls);
          // The ids changed in place: hand out a new array so anything that
          // tracks the list (the welcome wizard's three slots) sees it. The
          // chat page stops waiting for startup after 10 s and can land on
          // the wizard while this is still running (2026-10-08).
          state.userDefinedAis = [...state.userDefinedAis];
        } catch (e) {
          console.warn("[AiDataContext] Agent provisioning failed (non-fatal):", e);
        }
      };

      // The loading gate only truly needs provisioning when some AI has no
      // agent key yet (first launch / freshly restored device): the id
      // migration below renames ids the rest of startup depends on. On every
      // other launch the keys are already stored, the Rust side reconnects
      // the cells independently, and the sweep is verification - running it
      // in the background cuts the slowest step out of a normal start (on a
      // busy low-resource machine the conductor wait + per-cell re-enable
      // retries held the gate for a minute or more). The records-paused
      // banner still appears if the background sweep ultimately fails.
      if (
        state.userDefinedAis.some(
          (ai) => !ai.agentPubKey || ai.id !== ai.agentPubKey
        )
      ) {
        setLoadingText("Setting up AI agents...");
        await runProvisioning();
      } else {
        runProvisioning().catch((e) =>
          console.warn("[AiDataContext] Background provisioning failed:", e)
        );
      }
    }

    // After a device restore, rebuild the per-AI memory index (episodic
    // recall + authored-knowledge vectors) in the background - no-op unless
    // the restore left its marker and the embedding model is present.
    // Also after an update that changed the memory component: every index is
    // rebuilt once with the current model (migrateEmbeddingIndexIfNeeded).
    import("../utils/transcriptMemory")
      .then(async ({ rebuildMemoryIndexIfPending, migrateEmbeddingIndexIfNeeded }) => {
        await rebuildMemoryIndexIfPending();
        await migrateEmbeddingIndexIfNeeded();
      })
      .catch((e) => console.warn("[AiDataContext] Memory re-embed check failed:", e));
    // Document knowledge moved into the person's library (0.7.1): one pass
    // per launch until every AI's document chunks have crossed over.
    import("../utils/corpus")
      .then(({ migrateLegacyDocuments }) => migrateLegacyDocuments(state.userDefinedAis.map((a) => a.id)))
      .catch((e) => console.warn("[AiDataContext] library migration skipped:", e));

    setLoadingText("Loading thumbnails...");
    // Load thumbnails for custom AIs (before marking initialized so
    // downstream consumers see complete data on first render)
    if (state.userDefinedAis.length > 0) {
      const newUrls: Record<string, string> = {};
      for (const ai of state.userDefinedAis) {
        try {
          newUrls[ai.id] = pictureAddress(ai.id, await readAiThumbnail(ai));
        } catch {
          // No custom thumbnail, will use archetype default
        }
      }
      state.thumbnailObjectUrls = followRenames(newUrls);
    }

    state.isInitialized = true;

    // Dismiss the loading overlay now that all data is ready
    // (archetypes + AIs + agent provisioning + thumbnails)
    const loader = document.getElementById("app-loading");
    if (loader) {
      loader.style.opacity = "0";
      setTimeout(() => {
        loader.style.display = "none";
      }, 300);
    }
  });

  useContextProvider(AiDataContext, state);

  return <Slot />;
});

/**
 * Hook to access AI data state
 */
export function useAiData() {
  return useContext(AiDataContext);
}

/**
 * Pure utility — checks if an AI can be deactivated (must keep at least 1 active).
 */
export function canDeactivate(
  state: AiDataState,
  aiId: string
): boolean {
  const activeAis = state.userDefinedAis.filter(
    (ai) => ai.status === "active"
  );

  if (activeAis.length <= 1) {
    const ai = state.userDefinedAis.find((a) => a.id === aiId);
    return ai?.status !== "active";
  }
  return true;
}

/**
 * Hook providing action QRLs for AI data mutations.
 * Must be called from within a component$.
 */
export function useAiDataActions() {
  const state = useAiData();

  const createCustomAi = $(
    async (
      ai: Omit<UserDefinedAI, "id" | "status">
    ): Promise<UserDefinedAI> => {
      const newAi = await saveLocalCustomAi(ai);

      // Provision Holochain agent and use pub key as canonical ID
      try {
        const { provisionAgent } = await import(
          "../utils/holochainTranscripts"
        );
        const agentKey = await provisionAgent(newAi.id);
        if (agentKey) {
          const oldId = newAi.id;
          newAi.agentPubKey = agentKey;
          newAi.id = agentKey;
          await updateLocalCustomAi(oldId, { id: agentKey, agentPubKey: agentKey } as any);
          // Migrate thumbnail if one was saved
          try {
            const thumbData = await invoke<number[]>('get_ai_thumbnail', { aiId: oldId });
            await invoke('save_ai_thumbnail', { aiId: agentKey, thumbnailData: thumbData });
            await invoke('delete_ai_thumbnail', { aiId: oldId });
          } catch { /* no thumbnail */ }
          console.log(`[AiDataContext] Agent provisioned for new AI: ${newAi.name} (${agentKey.slice(0, 16)}...)`);
        }
      } catch (e) {
        console.warn("[AiDataContext] Agent provisioning for new AI failed:", e);
      }

      state.userDefinedAis = [...state.userDefinedAis, newAi];
      return newAi;
    }
  );

  const updateCustomAi = $(
    async (
      id: string,
      updates: Partial<UserDefinedAI>
    ): Promise<UserDefinedAI> => {
      const updatedAi = await updateLocalCustomAi(id, updates);
      if (!updatedAi) throw new Error("AI not found");
      state.userDefinedAis = state.userDefinedAis.map((ai) =>
        ai.id === id ? updatedAi : ai
      );
      return updatedAi;
    }
  );

  const deleteCustomAi = $(async (id: string): Promise<boolean> => {
    const success = await deleteLocalCustomAi(id);
    if (success) {
      state.userDefinedAis = state.userDefinedAis.filter(
        (ai) => ai.id !== id
      );
    }
    return success;
  });

  /**
   * Archive an AI: retire it from the active list but keep everything —
   * its config, agent key, and the signed transcripts on the conductor.
   * Reversible via restoreCustomAi.
   */
  const archiveCustomAi = $(async (id: string): Promise<UserDefinedAI> => {
    const updatedAi = await updateLocalCustomAi(id, {
      status: "archived",
      archivedAt: Date.now(),
    });
    if (!updatedAi) throw new Error("AI not found");
    state.userDefinedAis = state.userDefinedAis.map((ai) =>
      ai.id === id ? updatedAi : ai
    );
    return updatedAi;
  });

  /** Bring an archived AI back to active. */
  const restoreCustomAi = $(async (id: string): Promise<UserDefinedAI> => {
    const updatedAi = await updateLocalCustomAi(id, {
      status: "active",
      archivedAt: undefined,
    });
    if (!updatedAi) throw new Error("AI not found");
    state.userDefinedAis = state.userDefinedAis.map((ai) =>
      ai.id === id ? updatedAi : ai
    );
    return updatedAi;
  });

  /**
   * Purge an AI: irreversibly delete it and everything it produced — the
   * hApp + signed transcripts on the conductor, the memory facts it taught,
   * its thumbnail, and the local config. hApp uninstall is best-effort
   * (the conductor may be down); local cleanup proceeds regardless.
   */
  const purgeCustomAi = $(async (id: string): Promise<boolean> => {
    // Who it is, before it is gone: what it kept is settled by its key.
    const doomed = state.userDefinedAis.find((a) => a.id === id);
    const founding = doomed ? doomed.foundingKey || doomed.agentPubKey || "" : "";
    // Its conversations' starts, read before they go: an item kept from one
    // of them stays and says its conversation was deleted with the AI.
    const its = doomed?.agentPubKey
      ? await invoke<{ hash: string; started_at: number }[]>("get_conversations_cached", { agentKey: doomed.agentPubKey }).catch(() => [])
      : [];
    const conversations = its.map((c) => c.started_at);
    try {
      await invoke("purge_ai_app", { aiId: id });
    } catch (e) {
      console.warn(
        "[AiDataContext] purge_ai_app failed (continuing with local cleanup):",
        e
      );
    }
    try {
      // What it kept for this AI alone goes with it; what it kept for all
      // the person's AIs stays, and says its conversation went with the AI.
      if (founding) await invoke("memory_ai_deleted", { founding, name: doomed?.name ?? "", conversations });
    } catch (e) {
      console.warn("[AiDataContext] what the AI kept could not be settled:", e);
    }
    try {
      await invoke("delete_ai_thumbnail", { aiId: id });
    } catch {
      /* no thumbnail */
    }
    const success = await deleteLocalCustomAi(id);
    if (success) {
      // Work of its conversations in copies of projects: the person was told.
      for (const c of its) await copiesDeleted(c.hash);
      state.userDefinedAis = state.userDefinedAis.filter(
        (ai) => ai.id !== id
      );
    }
    return success;
  });

  const updateCustomAiStatus = $(
    async (
      id: string,
      status: "active" | "inactive"
    ): Promise<UserDefinedAI> => {
      const updatedAi = await updateLocalCustomAiStatus(id, status);
      if (!updatedAi) throw new Error("AI not found");
      state.userDefinedAis = state.userDefinedAis.map((ai) =>
        ai.id === id ? updatedAi : ai
      );
      return updatedAi;
    }
  );

  const addUserAi = $(
    async (data: CreateUserAiData): Promise<UserDefinedAI | null> => {
      try {
        const newAi = await saveLocalCustomAi({
          name: data.name,
          baseArchetypeId: data.baseArchetypeId,
          systemPrompt: data.systemPrompt,
          description: data.description,
          lengthDisposition: data.lengthDisposition,
          defaultMode: data.defaultMode,
          model: data.model,
          emoji: data.emoji,
        });

        // Provision the Holochain agent NOW (and adopt its pub key as the
        // canonical ID) so transcripts record from the very first turn and the
        // Memory page works immediately. Without this the AI has no
        // agentPubKey until the next provisioning sweep, so its early
        // conversations aren't recorded (the "new AI doesn't work straight
        // away" bug).
        try {
          const { provisionAgent } = await import("../utils/holochainTranscripts");
          const agentKey = await provisionAgent(newAi.id);
          if (agentKey) {
            const oldId = newAi.id;
            newAi.agentPubKey = agentKey;
            newAi.id = agentKey;
            newAi.foundingKey = newAi.foundingKey || agentKey;
            await updateLocalCustomAi(oldId, { id: agentKey, agentPubKey: agentKey, foundingKey: newAi.foundingKey } as any);
            try {
              const thumbData = await invoke<number[]>("get_ai_thumbnail", { aiId: oldId });
              await invoke("save_ai_thumbnail", { aiId: agentKey, thumbnailData: thumbData });
              await invoke("delete_ai_thumbnail", { aiId: oldId });
            } catch { /* no thumbnail */ }
            console.log(`[AiDataContext] Agent provisioned for new AI: ${newAi.name} (${agentKey.slice(0, 16)}...)`);
          }
        } catch (e) {
          console.warn("[AiDataContext] Agent provisioning for new AI failed:", e);
        }

        state.userDefinedAis = [...state.userDefinedAis, newAi];
        return newAi;
      } catch (error) {
        console.error("[AiDataContext] Error in addUserAi:", error);
        state.userAisError =
          error instanceof Error ? error.message : "Failed to create AI";
        return null;
      }
    }
  );

  const editUserAi = $(
    async (
      id: string,
      data: UpdateUserAiData
    ): Promise<UserDefinedAI | null> => {
      try {
        const updatedAi = await updateLocalCustomAi(id, data);
        if (!updatedAi) throw new Error("AI not found");
        state.userDefinedAis = state.userDefinedAis.map((ai) =>
          ai.id === id ? updatedAi : ai
        );
        return updatedAi;
      } catch (error) {
        console.error("[AiDataContext] Error in editUserAi:", error);
        state.userAisError =
          error instanceof Error ? error.message : "Failed to update AI";
        return null;
      }
    }
  );

  const updateAllAisWithFirstModel = $(async (filename: string) => {
    // First model downloaded: point every AI at Auto - Offline Only rather
    // than pinning the starter model. Auto resolves to the only model today
    // (identical behavior), and automatically upgrades as better models are
    // downloaded - pinning left AIs stuck on the small welcome model forever.
    console.log(
      "[AiDataContext] First model downloaded (",
      filename,
      ") - setting all AIs to auto:offline"
    );

    for (const ai of state.userDefinedAis) {
      const updatedAi = await updateLocalCustomAi(ai.id, {
        model: "auto:offline",
      });
      if (updatedAi) {
        state.userDefinedAis = state.userDefinedAis.map((a) =>
          a.id === ai.id ? updatedAi : a
        );
      }
    }
  });

  // An AI this device runs was deleted on another of the person's devices
  // (config_sync.rs names it each round until it is gone): erase it here the
  // way a delete here does - its records, what it kept, its picture.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    const { listen } = await import("@tauri-apps/api/event");
    let busy = false;
    const un = await listen<{ ids?: string[] }>("ais-deleted-elsewhere", async (e) => {
      if (busy) return;
      busy = true;
      try {
        for (const id of e.payload?.ids ?? []) {
          if (!state.userDefinedAis.some((a) => a.id === id)) continue;
          try {
            await purgeCustomAi(id);
            console.log(`[AiDataContext] ${id.slice(0, 8)} was deleted on another device: erased here`);
          } catch (err) {
            console.warn("[AiDataContext] an AI deleted on another device could not be erased here:", err);
          }
        }
      } finally {
        busy = false;
      }
    });
    cleanup(() => un());
  });

  // AI configs arrived from another of the person's devices (config_sync.rs):
  // reload the list, give any AI new here its own agent, and say so.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    const { listen } = await import("@tauri-apps/api/event");
    const un = await listen<{ updated: number; added: number }>("ai-configs-changed", async (e) => {
      // Every card's picture from disk, under the ids the AIs have now.
      const loadPictures = async () => {
        const urls: Record<string, string> = {};
        for (const ai of state.userDefinedAis) {
          try {
            urls[ai.id] = pictureAddress(ai.id, await readAiThumbnail(ai));
          } catch { /* the archetype default */ }
        }
        // No address is taken away: messages on screen show from the ones
        // they were given (utils/aiPictures).
        state.thumbnailObjectUrls = urls;
      };
      try {
        const localAis = await getLocalCustomAis();
        state.userDefinedAis = localAis;
        // An AI from another device arrives with its picture under a
        // stand-in id: show it now. Giving the AI its own agent below can
        // take a minute, and until then the card showed the character's
        // stock face (every AI that came across, 10-19).
        await loadPictures();
        const { provisionAgent } = await import("../utils/holochainTranscripts");
        for (const ai of state.userDefinedAis) {
          if (ai.agentPubKey) continue;
          try {
            const agentKey = await provisionAgent(ai.id);
            if (!agentKey) continue;
            const oldId = ai.id;
            ai.agentPubKey = agentKey;
            ai.id = agentKey;
            ai.foundingKey = ai.foundingKey || oldId;
            await updateLocalCustomAi(oldId, { id: agentKey, agentPubKey: agentKey, foundingKey: ai.foundingKey } as any);
            // Its picture arrived under the stand-in id: it follows the AI.
            try {
              const thumbData = await invoke<number[]>("get_ai_thumbnail", { aiId: oldId });
              await invoke("save_ai_thumbnail", { aiId: agentKey, thumbnailData: thumbData });
              await invoke("delete_ai_thumbnail", { aiId: oldId });
            } catch { /* no picture came with it */ }
          } catch (err) {
            console.warn("[AiDataContext] agent for an AI from another device failed:", err);
          }
        }
        state.userDefinedAis = [...state.userDefinedAis];
        // Again under the AIs' own ids, now the pictures have followed them.
        await loadPictures();
        const { announceActivity } = await import("../utils/activity");
        const n = (e.payload?.updated ?? 0) + (e.payload?.added ?? 0);
        // Pictures filled in alone: they show; no notice for that.
        if (n > 0) announceActivity({
          id: "ai-configs-changed",
          title: "Your AIs were updated from another of your devices",
          detail: n === 1 ? "1 AI" : `${n} AIs`,
          state: "done",
          ttlMs: 20000,
        });
      } catch (err) {
        console.warn("[AiDataContext] reload after a config sync failed:", err);
      }
    });
    cleanup(() => un());
  });

  const refreshUserAis = $(async () => {
    state.isLoadingUserAis = true;
    try {
      const localAis = await getLocalCustomAis();
      state.userDefinedAis = localAis;
    } catch (error) {
      console.error("[AiDataContext] Error refreshing user AIs:", error);
    } finally {
      state.isLoadingUserAis = false;
    }
  });

  /** Reload a single AI's thumbnail from disk into thumbnailObjectUrls */
  const refreshThumbnail = $(async (aiId: string) => {
    try {
      const thumbnailData = await invoke<number[]>("get_ai_thumbnail", { aiId });
      state.thumbnailObjectUrls = {
        ...state.thumbnailObjectUrls,
        [aiId]: pictureAddress(aiId, thumbnailData),
      };
    } catch {
      // No custom thumbnail on disk — remove from map if it was there
      if (state.thumbnailObjectUrls[aiId]) {
        const { [aiId]: _, ...rest } = state.thumbnailObjectUrls;
        state.thumbnailObjectUrls = rest;
      }
    }
  });

  /** Reorder AIs and persist to store */
  const reorderAis = $(async (reorderedAis: UserDefinedAI[]) => {
    state.userDefinedAis = reorderedAis;
    // Persist the new order by overwriting the store
    try {
      const { Store } = await import("@tauri-apps/plugin-store");
      const { aiStorePath, oneAtATime } = await import("../utils/localAiStorage");
      // In line with every other change to the list, and the order alone
      // is taken from here: each AI is written as the store holds it now.
      await oneAtATime(async () => {
        const store = await Store.load(await aiStorePath());
        const held = ((await store.get("custom-ais")) || []) as UserDefinedAI[];
        const byId = new Map(held.map((a) => [a.id, a]));
        const ordered = reorderedAis.map((a) => byId.get(a.id) ?? a);
        const rest = held.filter((a) => !reorderedAis.some((r) => r.id === a.id));
        await store.set("custom-ais", [...ordered, ...rest]);
        await store.save();
      });
    } catch (error) {
      console.error("[AiDataContext] Error persisting AI order:", error);
    }
  });

  return {
    createCustomAi,
    updateCustomAi,
    deleteCustomAi,
    archiveCustomAi,
    restoreCustomAi,
    purgeCustomAi,
    updateCustomAiStatus,
    addUserAi,
    editUserAi,
    updateAllAisWithFirstModel,
    refreshUserAis,
    refreshThumbnail,
    reorderAis,
  };
}
