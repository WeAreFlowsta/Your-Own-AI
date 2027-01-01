import { loadedModelNow } from "../../utils/loadedModel";
import { renderAiDescription } from "../../utils/aiDescription";
import { getCachedModels } from "../../utils/modelCache";
/**
 * Your AIs Page - Unified AI management
 *
 * Shows all AIs (seeded defaults + user-created) in a single list.
 * All AIs are editable, deletable, and toggleable.
 */

import {
  component$,
  useSignal,
  useVisibleTask$,
  $,
} from "@builder.io/qwik";
import { useNavigate, type DocumentHead } from "@builder.io/qwik-city";
import { BackButton } from "../../components/BackButton";
import { invoke } from "@tauri-apps/api/core";
import { useAiData, useAiDataActions, canDeactivate } from "../../contexts/AiDataContext";
import type { UserDefinedAI } from "../../types";
import {
  LuPlusCircle,
  LuPencil,
  LuTrash2,
  LuPauseCircle,
  LuPlayCircle,
  LuBrain,
  LuArchive,
  LuRotateCcw,
  LuUpload,
} from "@qwikest/icons/lucide";
import { ModelChip } from "../../components/ModelChip";
import AppHeader from "../../components/AppHeader";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import AiFormModal from "../../components/AiFormModal";
import DeleteAiModal from "../../components/DeleteAiModal";
import { aiKeptWords } from "../../utils/memoryDeleteWords";
import { conversationsOf, copiesGoingToo } from "../../utils/projectCopy";
import ConfirmModal from "../../components/ConfirmModal";
import LastActiveAiModal from "../../components/LastActiveAiModal";
import LiquidMetalButton from "../../components/LiquidMetalButton";
import { Callout } from "../../components/Callout";
import AiPackImportModal from "../../components/AiPackImportModal";
import { parseAiPack, verifyAiPack, thumbnailDataUrlToBytes, type AiPack } from "../../utils/aiPack";
import type { VerifyState } from "../../utils/packSigning";
import { addKnowledge } from "../../utils/transcriptMemory";
import { readPairing, mergePair, keepPairApart, pairQuestion, tagOf, conversationsText, foundingOf, EMPTY_PAIRING, type Pairing, type Lookalike } from "../../utils/lookalikes";

export default component$(() => {
  const nav = useNavigate();
  const headerWs = useHeaderWorkspace();
  const aiData = useAiData();
  const {
    archiveCustomAi,
    restoreCustomAi,
    purgeCustomAi,
    updateCustomAiStatus,
    reorderAis,
    createCustomAi,
    refreshThumbnail,
  } = useAiDataActions();

  const deletingAiId = useSignal<string | null>(null);
  // Import AI (pack file → preview → create)
  const importPack = useSignal<AiPack | null>(null);
  const importVerify = useSignal<VerifyState | null>(null);
  const importBusy = useSignal(false);
  const importNote = useSignal("");

  const onPackPicked = $(async (file: File) => {
    importNote.value = "";
    const pack = parseAiPack(await file.text());
    if (!pack) {
      importNote.value =
        "That file isn't an AI pack. Expected a .json pack exported with \"Export AI\".";
      return;
    }
    importVerify.value = await verifyAiPack(pack);
    importPack.value = pack;
  });

  const confirmImport = $(async () => {
    const pack = importPack.value;
    if (!pack || importVerify.value === "tampered") return;
    importBusy.value = true;
    try {
      const newAi = await createCustomAi({
        name: pack.name,
        description: pack.description,
        baseArchetypeId: pack.baseArchetypeId,
        systemPrompt: pack.systemPrompt,
        model: "auto:offline",
        askBlurb: pack.askBlurb,
        emoji: pack.emoji,
        useEmojis: pack.useEmojis,
        lengthDisposition: pack.lengthDisposition as UserDefinedAI["lengthDisposition"],
        defaultMode: pack.defaultMode as UserDefinedAI["defaultMode"],
      });
      if (pack.thumbnail) {
        const bytes = thumbnailDataUrlToBytes(pack.thumbnail);
        if (bytes) {
          try {
            await invoke("save_ai_thumbnail", { aiId: newAi.id, thumbnailData: bytes });
            await refreshThumbnail(newAi.id);
          } catch { /* portrait is a nice-to-have */ }
        }
      }
      let added = 0;
      for (const e of pack.knowledge) {
        if (e.text.trim() && (await addKnowledge(newAi.id, e.text))) added++;
      }
      importNote.value = `${pack.name} joined your AIs${added ? ` with ${added} knowledge item${added === 1 ? "" : "s"}` : ""}.`;
    } catch (e) {
      importNote.value = "The import didn't complete - please try again.";
      console.error("[YourAIs] Pack import failed:", e);
    } finally {
      importBusy.value = false;
      importPack.value = null;
      importVerify.value = null;
    }
  });
  // Which action is running in the remove modal: 'archive' | 'purge' | null.
  const deleteBusyAction = useSignal<"archive" | "purge" | null>(null);

  // Drag-and-drop — all handlers registered natively on mount to bypass
  // Qwik QRL lazy-loading (which causes the first drag to be missed).
  const draggedAiId = useSignal<string | null>(null);

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    let currentDragId: string | null = null;

    const onDragStart = (e: DragEvent) => {
      const el = (e.target as HTMLElement).closest?.('[data-ai-id]') as HTMLElement | null;
      if (!el) return;
      currentDragId = el.dataset.aiId!;
      draggedAiId.value = currentDragId;
      if (e.dataTransfer) {
        e.dataTransfer.effectAllowed = 'move';
        e.dataTransfer.setData('text/plain', currentDragId);
      }
      setTimeout(() => { el.style.opacity = '0.4'; }, 0);
    };

    const onDragOver = (e: DragEvent) => {
      e.preventDefault();
      if (!currentDragId) return;

      const grid = (e.target as HTMLElement).closest('[data-ai-grid]') as HTMLElement | null;
      if (!grid) return;

      const cards = Array.from(grid.querySelectorAll('[data-ai-id]')) as HTMLElement[];
      if (cards.length < 2) return;

      let hoverIndex = -1;
      for (let i = 0; i < cards.length; i++) {
        const rect = cards[i].getBoundingClientRect();
        if (e.clientX >= rect.left && e.clientX <= rect.right && e.clientY >= rect.top && e.clientY <= rect.bottom) {
          hoverIndex = i;
          break;
        }
      }
      if (hoverIndex === -1) return;

      const draggedIdx = cards.findIndex(c => c.dataset.aiId === currentDragId);
      if (draggedIdx === -1 || draggedIdx === hoverIndex) return;

      // Live swap
      const ais = [...aiData.userDefinedAis];
      const [moved] = ais.splice(draggedIdx, 1);
      ais.splice(hoverIndex, 0, moved);
      aiData.userDefinedAis = ais;
    };

    const onDrop = (e: DragEvent) => {
      e.preventDefault();
      if (currentDragId) {
        reorderAis([...aiData.userDefinedAis]);
      }
      currentDragId = null;
      draggedAiId.value = null;
    };

    const onDragEnd = () => {
      const cards = document.querySelectorAll('[data-ai-id]');
      cards.forEach(c => ((c as HTMLElement).style.opacity = ''));
      currentDragId = null;
      draggedAiId.value = null;
    };

    const grid = document.querySelector('[data-ai-grid]');
    if (grid) {
      grid.addEventListener('dragstart', onDragStart as EventListener);
      grid.addEventListener('dragover', onDragOver as EventListener);
      grid.addEventListener('drop', onDrop as EventListener);
      grid.addEventListener('dragend', onDragEnd as EventListener);
    }

    cleanup(() => {
      if (grid) {
        grid.removeEventListener('dragstart', onDragStart as EventListener);
        grid.removeEventListener('dragover', onDragOver as EventListener);
        grid.removeEventListener('drop', onDrop as EventListener);
        grid.removeEventListener('dragend', onDragEnd as EventListener);
      }
    });
  });

  // Modal states
  const isAiModalOpen = useSignal(false);
  const isDeleteAiModalOpen = useSignal(false);
  const isLastActiveAiModalOpen = useSignal(false);
  const editingAi = useSignal<UserDefinedAI | null>(null);
  const aiToDelete = useSignal<{ id: string; name: string } | null>(null);
  const cardVersion = useSignal(0);
  const lastActiveAiName = useSignal("");
  const isLastAiDeleteModalOpen = useSignal(false);
  const lastAiDeleteName = useSignal("");

  // Model widget state
  const currentModel = useSignal<string | null>(null);
  // Online model names for the description's "{models}" phrase ("GPT-6 Astra, online").
  const onlineNames = useSignal<Record<string, string>>({});
  // AIs that look alike, or were made one (utils/lookalikes.ts): the tag
  // two AIs of one name carry, the quiet "Looks the same" line, and
  // "Separate them again".
  const pairing = useSignal<Pairing>(EMPTY_PAIRING);
  const pairToMerge = useSignal<Lookalike | null>(null);
  const pairBusy = useSignal(false);
  const refreshPairing = $(async () => {
    pairing.value = await readPairing();
  });
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    await refreshPairing();
    try {
      const { listen } = await import("@tauri-apps/api/event");
      const un = await listen("ai-configs-changed", () => void refreshPairing());
      cleanup(() => un());
    } catch {
      /* not inside Tauri */
    }
  });
  const answerPair = $(async (a: string, b: string, merge: boolean) => {
    if (pairBusy.value) return;
    pairBusy.value = true;
    try {
      await (merge ? mergePair(a, b) : keepPairApart(a, b));
    } catch (e) {
      console.warn("[your-ais] the answer about two AIs was not saved:", e);
    } finally {
      pairBusy.value = false;
      pairToMerge.value = null;
      await refreshPairing();
    }
  });
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    const online = getCachedModels().online;
    if (online) onlineNames.value = Object.fromEntries(online.map((m) => [`online:${m.id}`, m.display_name]));
  });
  const showModelWidget = useSignal(false);

  // Check if any default AIs are missing (for restore button)
  // Listen for model and settings changes
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    const handleStorageChange = async () => {
      const saved = localStorage.getItem("showModelWidget");
      showModelWidget.value = saved === "true";

      const storedModel = localStorage.getItem("currentModel");
      if (storedModel) {
        try {
          const models = await invoke<any[]>("list_local_models");
          if (!models || models.length === 0) {
            currentModel.value = null;
            localStorage.removeItem("currentModel");
          } else {
            const modelExists = models.some((m: any) => m.name === storedModel);
            currentModel.value = modelExists ? storedModel : null;
            if (!modelExists) localStorage.removeItem("currentModel");
          }
        } catch (error) {
          console.error("[YourAisPage] Error checking model:", error);
        }
      } else {
        currentModel.value = null;
      }
    };

    loadedModelNow().then((m) => { currentModel.value = m; });
    const savedWidget = localStorage.getItem("showModelWidget");
    showModelWidget.value = savedWidget === "true";

    handleStorageChange();
    window.addEventListener("storage", handleStorageChange);
    window.addEventListener("focus", handleStorageChange);
    window.addEventListener("settingsChanged", handleStorageChange);
    window.addEventListener("modelDeleted", handleStorageChange);

    return () => {
      window.removeEventListener("storage", handleStorageChange);
      window.removeEventListener("focus", handleStorageChange);
      window.removeEventListener("settingsChanged", handleStorageChange);
      window.removeEventListener("modelDeleted", handleStorageChange);
    };
  });

  const handleNewQuestion = $(() => {
    nav("/chat");
  });

  const handleModelsClick = $(() => {
    nav("/setup");
  });

  const handleDeleteAiClick = $((ai: UserDefinedAI) => {
    // Prevent removing the last AI that's still on the active list.
    const visible = aiData.userDefinedAis.filter((a) => a.status !== "archived");
    if (visible.length <= 1) {
      lastAiDeleteName.value = ai.name;
      isLastAiDeleteModalOpen.value = true;
      return;
    }
    aiToDelete.value = { id: ai.id, name: ai.name };
    isDeleteAiModalOpen.value = true;
  });

  const handleArchiveConfirm = $(async () => {
    if (!aiToDelete.value) return;
    deleteBusyAction.value = "archive";
    try {
      await archiveCustomAi(aiToDelete.value.id);
      isDeleteAiModalOpen.value = false;
      aiToDelete.value = null;
    } catch (error) {
      console.error("Failed to archive AI:", error);
      alert("Failed to archive AI: " + error);
    } finally {
      deleteBusyAction.value = null;
    }
  });

  const handlePurgeConfirm = $(async () => {
    if (!aiToDelete.value) return;
    deleteBusyAction.value = "purge";
    try {
      await purgeCustomAi(aiToDelete.value.id);
      isDeleteAiModalOpen.value = false;
      aiToDelete.value = null;
    } catch (error) {
      console.error("Failed to delete AI:", error);
      alert("Failed to delete AI: " + error);
    } finally {
      deleteBusyAction.value = null;
    }
  });

  const handleDeleteAiCancel = $(() => {
    if (deleteBusyAction.value) return; // don't dismiss mid-action
    isDeleteAiModalOpen.value = false;
    aiToDelete.value = null;
  });

  const handleRestoreAi = $(async (ai: UserDefinedAI) => {
    deletingAiId.value = ai.id;
    try {
      await restoreCustomAi(ai.id);
    } catch (error) {
      console.error("Failed to restore AI:", error);
      alert("Failed to restore AI: " + error);
    } finally {
      deletingAiId.value = null;
    }
  });

  // Archived-AI purge goes through a styled confirm (not the native dialog).
  const archivedToPurge = useSignal<UserDefinedAI | null>(null);
  /** What the AI about to be deleted kept: how much stays and how much goes. */
  const purgeKept = useSignal<{ stay: number; go: number } | null>(null);
  /** Work of its conversations in copies of projects that goes with it. */
  const purgeCopies = useSignal("");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ track }) => {
    const archived = track(() => archivedToPurge.value);
    const asked = track(() => aiToDelete.value?.id);
    const ai = archived ?? (asked ? aiData.userDefinedAis.find((a) => a.id === asked) : undefined);
    purgeKept.value = null;
    purgeCopies.value = "";
    if (ai?.agentPubKey) void conversationsOf([ai.agentPubKey]).then(copiesGoingToo).then((line) => (purgeCopies.value = line));
    const founding = ai ? ai.foundingKey || ai.agentPubKey || "" : "";
    if (!founding) return;
    const { invoke } = await import("@tauri-apps/api/core");
    purgeKept.value = await invoke<{ stay: number; go: number }>("memory_ai_delete_preview", { founding }).catch(() => null);
  });

  const handlePurgeArchivedAi = $((ai: UserDefinedAI) => {
    archivedToPurge.value = ai;
  });

  const doPurgeArchivedAi = $(async () => {
    const ai = archivedToPurge.value;
    if (!ai) return;
    deletingAiId.value = ai.id;
    try {
      await purgeCustomAi(ai.id);
      archivedToPurge.value = null;
    } catch (error) {
      console.error("Failed to delete AI:", error);
      alert("Failed to delete AI: " + error);
    } finally {
      deletingAiId.value = null;
    }
  });

  const handleToggleAiStatus = $(async (ai: UserDefinedAI) => {
    const newStatus = ai.status === "active" ? "inactive" : "active";

    if (newStatus === "inactive" && !canDeactivate(aiData, ai.id)) {
      lastActiveAiName.value = ai.name;
      isLastActiveAiModalOpen.value = true;
      return;
    }

    try {
      await updateCustomAiStatus(ai.id, newStatus);
    } catch (error) {
      console.error("Failed to update AI status:", error);
      alert("Failed to update AI status: " + error);
    }
  });

  const handleCreateNewAi = $(() => {
    editingAi.value = null;
    isAiModalOpen.value = true;
  });

  const handleEditAi = $((ai: UserDefinedAI) => {
    editingAi.value = ai;
    isAiModalOpen.value = true;
  });


  /**
   * Get thumbnail URL for an AI, checking (in order):
   * 1. Custom uploaded thumbnail
   * 2. Static default thumb (veebo/teresa/reeves)
   * 3. Archetype default thumbnail
   * 4. Generic placeholder
   */
  const getThumbnail = (ai: UserDefinedAI): string => {
    const custom = aiData.thumbnailObjectUrls[ai.id];
    if (custom && custom !== "error") return custom;
    const archetypeThumb = aiData.archetypeDefaultThumbnailsMap[ai.baseArchetypeId];
    if (archetypeThumb) return archetypeThumb;
    return "/generic-ai-placeholder.svg";
  };

  // The personality name (Wizard, Caregiver, ...) — the archetype `category`
  // field is "General" for nearly every personality, so it read as a stuck
  // label that never followed personality changes.
  const getPersonalityName = (ai: UserDefinedAI): string => {
    const archetype = aiData.archetypeTemplates.find((a) => a.id === ai.baseArchetypeId);
    return archetype?.name || "Custom";
  };

  return (
    <div class="flex flex-col h-screen bg-[var(--bg-main)]">
      {/* Header */}
      {/* z-20: above page content so header dropdowns (projects, menus)
          are never painted over by in-page stacking contexts like the
          AI selector row (z-10). Page modals are fixed z-50 and still
          cover the header. */}
      <div class="relative z-20">
        <AppHeader
          handleNewQuestion$={handleNewQuestion}
          handleModelsClick$={handleModelsClick}
          currentModel={currentModel.value}
          folderPath={headerWs.folderPath.value}
          folderStatus={headerWs.folderStatus.value}
          onCloseFolder$={headerWs.closeFolder$}
          buildInstalled={headerWs.buildInstalled.value}
          recentFolders={headerWs.recentFolders.value}
          onOpenFolder$={headerWs.openFolder$}
          onBrowseFolder$={headerWs.browseFolder$}
          onOpenConversations$={headerWs.openConversations$}
          showModelWidget={showModelWidget.value && currentModel.value !== null}
        />
      </div>

      {/* Content */}
      <div class="flex-1 overflow-y-auto p-6">
        <div class="max-w-7xl mx-auto">
          {/* Section Header */}
          <div class="flex justify-between items-center mb-8">
            <div class="flex items-center gap-3">
              <BackButton />
              <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela">
                Your AIs
              </h2>
            </div>
            <div class="flex items-center gap-2">
              <label class="cursor-pointer">
                <input
                  type="file"
                  accept=".json,application/json"
                  class="hidden"
                  onChange$={(_, el) => {
                    const f = el.files?.[0];
                    el.value = "";
                    if (f) onPackPicked(f);
                  }}
                />
                <LiquidMetalButton
                  variant="secondary"
                  class="pointer-events-none flex items-center h-9 px-4 sm:px-5 text-[0.9375rem]"
                >
                  <LuUpload class="w-4 h-4 mr-1.5" />
                  Import AI
                </LiquidMetalButton>
              </label>
              <LiquidMetalButton
                onClick$={handleCreateNewAi}
                class="flex items-center h-9 px-4 sm:px-5 text-[0.9375rem] transition-all duration-150 ease-in-out"
              >
                <LuPlusCircle class="w-5 h-5 mr-1" />
                Create New AI
              </LiquidMetalButton>
            </div>
          </div>

          {/* AIs Grid */}
          {aiData.isLoadingUserAis ? (
            <div class="text-center py-12">
              <div class="inline-block w-8 h-8 border-4 border-[var(--border-subtle)] border-t-[var(--bg-button-primary)] rounded-full animate-spin"></div>
              <p class="mt-4 text-[var(--text-secondary)]">Loading your AIs...</p>
            </div>
          ) : aiData.userDefinedAis.filter((ai) => ai.status !== "archived").length === 0 ? (
            <div class="generic-container p-8 rounded-2xl text-center">
              <p class="text-[var(--text-secondary)] mb-4">
                No active AIs. Click "Create New AI", restore one from Archived below, or "Restore Defaults" to get started.
              </p>
            </div>
          ) : (
            <div
              data-ai-grid
              class="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 gap-6"
            >
              {aiData.userDefinedAis.filter((ai) => ai.status !== "archived").map((ai) => (
                  <div
                    key={`${ai.id}-${cardVersion.value}`}
                    data-ai-id={ai.id}
                    draggable={true}
                    class={`generic-container rounded-2xl overflow-hidden flex flex-col justify-between transition-all hover:shadow-2xl transform hover:-translate-y-1 ${
                      ai.status === "inactive" ? "opacity-50" : ""
                    } ${draggedAiId.value === ai.id ? "opacity-40 scale-95" : ""}`}
                    style={{ cursor: "grab" }}
                  >
                  <div class="p-5 relative">
                    {/* Drag handle */}
                    <div class="absolute top-3 right-3 text-[var(--text-muted)] cursor-grab opacity-40 hover:opacity-100 transition-opacity" title="Drag to reorder">
                      <svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor">
                        <circle cx="5" cy="3" r="1.5" />
                        <circle cx="11" cy="3" r="1.5" />
                        <circle cx="5" cy="8" r="1.5" />
                        <circle cx="11" cy="8" r="1.5" />
                        <circle cx="5" cy="13" r="1.5" />
                        <circle cx="11" cy="13" r="1.5" />
                      </svg>
                    </div>
                    <div class="flex items-start mb-4">
                      <div class="relative mr-4 flex-shrink-0">
                        <div class="w-16 h-16 rounded-full border-2 border-[var(--border-subtle)] bg-[var(--bg-dropdown)] flex items-center justify-center overflow-hidden">
                          <img
                            src={getThumbnail(ai)}
                            alt={`${ai.name} thumbnail`}
                            class="w-full h-full object-cover object-center"
                            onError$={(e: Event) => {
                              const img = e.currentTarget as HTMLImageElement;
                              if (!img.src.endsWith("/generic-ai-placeholder.svg")) {
                                img.src = "/generic-ai-placeholder.svg";
                              }
                            }}
                          />
                        </div>
                      </div>
                      <div class="overflow-hidden flex-1">
                        <h3
                          class="text-lg font-semibold text-[var(--text-primary)] truncate"
                          title={ai.name}
                        >
                          {ai.name}
                        </h3>
                        {/* Two AIs under one name: a tag says which is which.
                            The name itself is the person's and is not changed. */}
                        {(() => {
                          const f = foundingOf(ai);
                          const sameName = aiData.userDefinedAis.filter((x) => x.status !== "archived" && x.name.trim().toLowerCase() === ai.name.trim().toLowerCase()).length > 1;
                          return sameName && f in pairing.value.origins ? (
                            <span data-testid="ai-origin-tag" class="inline-block mb-0.5 px-1.5 py-0.5 rounded text-[10px] uppercase tracking-wide bg-[var(--bg-dropdown)] text-[var(--text-muted)]">
                              {tagOf(pairing.value.origins[f])}
                            </span>
                          ) : null;
                        })()}
                        <p class="text-xs text-[var(--text-secondary)] truncate">
                          {getPersonalityName(ai)} • {ai.status === "active" ? "Active" : "Inactive"}
                        </p>
                        {(() => {
                          const f = foundingOf(ai);
                          const look = pairing.value.lookalikes.find((p) => p.a === f || p.b === f);
                          const joined = pairing.value.merged.filter((m) => m.leader === f);
                          return (
                            <>
                              {look && (
                                <p class="text-xs text-[var(--text-muted)]" data-testid="ai-lookalike-line">
                                  Looks the same as another {look.name}.{" "}
                                  <button type="button" class="underline hover:text-[var(--text-secondary)]" data-testid="ai-lookalike-merge" onClick$={() => { pairToMerge.value = look; }}>
                                    Merge
                                  </button>
                                  {" · "}
                                  <button type="button" class="underline hover:text-[var(--text-secondary)]" data-testid="ai-lookalike-keep" disabled={pairBusy.value} onClick$={() => answerPair(look.a, look.b, false)}>
                                    Keep both
                                  </button>
                                </p>
                              )}
                              {joined.map((m) => (
                                <p key={m.other} class="text-xs text-[var(--text-muted)]" data-testid="ai-merged-line">
                                  Includes another {ai.name} ({tagOf(m.other_from)}, {conversationsText(m.other_conversations)}).{" "}
                                  <button type="button" class="underline hover:text-[var(--text-secondary)]" data-testid="ai-separate" disabled={pairBusy.value} onClick$={() => answerPair(m.leader, m.other, false)}>
                                    Separate them again
                                  </button>
                                </p>
                              ))}
                            </>
                          );
                        })()}
                        {/* The model line IS the switcher - the control
                            sits where its effect shows. The edit modal
                            keeps its picker; both render from
                            utils/modelOptions. */}
                        <ModelChip aiId={ai.id} model={ai.model} variant="card" />
                      </div>
                    </div>
                    <p class="text-sm text-[var(--text-secondary)] line-clamp-3 overflow-hidden">
                      {renderAiDescription(ai, { onlineNames: onlineNames.value })}
                    </p>
                  </div>
                  <div class="px-5 py-3 mt-auto">
                    <div class="flex justify-between items-center">
                      <LiquidMetalButton
                        variant="secondary"
                        onClick$={() => {
                          sessionStorage.setItem("memory-view-ai", ai.id);
                          nav("/your-memory/");
                        }}
                        title="Memory"
                        class="px-3 py-1.5 transition-colors duration-150 flex items-center gap-1.5 rounded-full text-xs"
                      >
                        <LuBrain class="w-[14px] h-[14px]" />
                        <span>Memory</span>
                      </LiquidMetalButton>
                      <div class="flex gap-2">
                      <LiquidMetalButton
                        variant="secondary"
                        onClick$={() => handleEditAi(ai)}
                        title="Edit AI - persona, knowledge, and which model answers"
                        class="px-3 py-1.5 flex items-center gap-1.5 rounded-full text-xs"
                      >
                        <LuPencil class="w-[14px] h-[14px]" />
                        <span>Edit</span>
                      </LiquidMetalButton>
                      <LiquidMetalButton
                        variant="secondary"
                        onClick$={() => handleToggleAiStatus(ai)}
                        title={ai.status === "active" ? "Deactivate" : "Activate"}
                        class="px-2.5 py-1.5 flex items-center rounded-full"
                      >
                        {ai.status === "active" ? (
                          <LuPauseCircle class="w-[16px] h-[16px]" />
                        ) : (
                          <LuPlayCircle class="w-[16px] h-[16px]" />
                        )}
                      </LiquidMetalButton>
                      <LiquidMetalButton
                        variant="danger"
                        onClick$={() => handleDeleteAiClick(ai)}
                        disabled={deletingAiId.value === ai.id}
                        title="Delete AI"
                        class="px-2.5 py-1.5 flex items-center rounded-full"
                      >
                        {deletingAiId.value === ai.id ? (
                          <div class="w-[16px] h-[16px] border-2 border-current border-t-transparent rounded-full animate-spin" />
                        ) : (
                          <LuTrash2 class="w-[16px] h-[16px]" />
                        )}
                      </LiquidMetalButton>
                      </div>
                    </div>
                  </div>
                </div>
              ))}
            </div>
          )}

          {/* Archived AIs — retired but recoverable */}
          {aiData.userDefinedAis.filter((ai) => ai.status === "archived").length > 0 && (
            <div class="mt-10">
              <h3 class="text-sm font-semibold text-[var(--text-secondary)] mb-1 flex items-center gap-2">
                <LuArchive class="w-4 h-4" />
                Archived
              </h3>
              <p class="text-xs text-[var(--text-muted)] mb-4">
                Hidden from your list. Their conversations and memory are kept — restore anytime, or delete for good.
              </p>
              <div class="space-y-2">
                {aiData.userDefinedAis
                  .filter((ai) => ai.status === "archived")
                  .map((ai) => (
                    <div
                      key={ai.id}
                      class="flex items-center gap-3 p-3 rounded-xl bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] opacity-90"
                    >
                      <div class="w-10 h-10 rounded-full border border-[var(--border-subtle)] bg-[var(--bg-card)] flex items-center justify-center overflow-hidden flex-shrink-0">
                        <img
                          src={getThumbnail(ai)}
                          alt={`${ai.name} thumbnail`}
                          class="w-full h-full object-cover object-center grayscale"
                          onError$={(e: Event) => {
                            const img = e.currentTarget as HTMLImageElement;
                            if (!img.src.endsWith("/generic-ai-placeholder.svg")) {
                              img.src = "/generic-ai-placeholder.svg";
                            }
                          }}
                        />
                      </div>
                      <div class="min-w-0 flex-1">
                        <p class="text-sm font-medium text-[var(--text-primary)] truncate">{ai.name}</p>
                        <p class="text-xs text-[var(--text-muted)] truncate">{getPersonalityName(ai)} • Archived</p>
                      </div>
                      <LiquidMetalButton
                        variant="secondary"
                        onClick$={() => handleRestoreAi(ai)}
                        disabled={deletingAiId.value === ai.id}
                        class="flex items-center gap-1.5 px-3 py-1.5 text-xs"
                      >
                        {deletingAiId.value === ai.id ? (
                          <div class="w-3.5 h-3.5 border-2 border-current border-t-transparent rounded-full animate-spin" />
                        ) : (
                          <LuRotateCcw class="w-3.5 h-3.5" />
                        )}
                        Restore
                      </LiquidMetalButton>
                      <LiquidMetalButton
                        variant="danger"
                        onClick$={() => handlePurgeArchivedAi(ai)}
                        disabled={deletingAiId.value === ai.id}
                        title="Delete permanently"
                        class="p-2"
                      >
                        <LuTrash2 class="w-4 h-4" />
                      </LiquidMetalButton>
                    </div>
                  ))}
              </div>
            </div>
          )}

          {/* Help tip — what an AI is + that they're yours to shape */}
          <Callout intent="premium" title="Make it your own" id="your-ais-intro" class="mt-8">
            Each AI is a personality with its own model and its own private,
            encrypted memory. Edit or delete the ones that come built in, and make
            as many of your own as you like — a coder, a writer, a brainstorm
            partner. To switch a model, click the model name on any card - offline,
            online, or automatic routing, anytime.
          </Callout>
        </div>
      </div>

      {/* Modals */}
      {importPack.value && (
        <AiPackImportModal
          pack={importPack}
          verify={importVerify}
          importing={importBusy}
          archetypeLabel={
            aiData.archetypeTemplates.find(
              (a) => a.id === importPack.value?.baseArchetypeId,
            )?.name || "Custom personality"
          }
          onConfirm$={confirmImport}
          onCancel$={$(() => {
            importPack.value = null;
            importVerify.value = null;
          })}
        />
      )}
      {importNote.value && (
        <div class="fixed bottom-6 left-1/2 z-40 -translate-x-1/2 rounded-full border border-[var(--border-subtle)] bg-[var(--bg-dropdown)] px-4 py-2 text-sm text-[var(--text-secondary)] shadow-lg"
          onClick$={() => (importNote.value = "")}
        >
          {importNote.value}
        </div>
      )}
      {isAiModalOpen.value && (
        <AiFormModal
          isOpen={isAiModalOpen.value}
          onClose$={$(() => {
            isAiModalOpen.value = false;
            cardVersion.value++;
          })}
          editingAi={editingAi.value}
          currentDisplayableThumbnailUrl={
            editingAi.value
              ? (aiData.thumbnailObjectUrls[editingAi.value.id] &&
                 aiData.thumbnailObjectUrls[editingAi.value.id] !== "error"
                  ? aiData.thumbnailObjectUrls[editingAi.value.id]
                  : null)
              : null
          }
        />
      )}

      <DeleteAiModal
        isOpen={isDeleteAiModalOpen.value}
        onClose$={handleDeleteAiCancel}
        onArchive$={handleArchiveConfirm}
        onPurge$={handlePurgeConfirm}
        aiName={aiToDelete.value?.name || ""}
        keptWords={aiKeptWords(aiToDelete.value?.name || "It", purgeKept.value) + purgeCopies.value}
        busyAction={deleteBusyAction.value}
      />

      <ConfirmModal
        isOpen={pairToMerge.value !== null}
        testId="ai-merge-confirm"
        title="Are they the same AI?"
        message={pairToMerge.value ? `${pairQuestion(pairToMerge.value)} Merged, you see one ${pairToMerge.value.name} with both sets of conversations. Nothing is deleted, and you can separate them again here.` : ""}
        confirmLabel="Merge them"
        cancelLabel="Not now"
        busy={pairBusy.value}
        onConfirm$={() => { const p = pairToMerge.value; if (p) void answerPair(p.a, p.b, true); }}
        onCancel$={() => { pairToMerge.value = null; }}
      />
      <ConfirmModal
        isOpen={!!archivedToPurge.value}
        variant="danger"
        title={`Permanently delete ${archivedToPurge.value?.name ?? "this AI"}?`}
        message={`This erases ${archivedToPurge.value?.name ?? "this AI"}'s conversations, on this computer and on your other devices when they next connect. ${aiKeptWords(archivedToPurge.value?.name ?? "It", purgeKept.value)}${purgeCopies.value}It can't be undone.`}
        confirmLabel="Delete permanently"
        busy={!!archivedToPurge.value && deletingAiId.value === archivedToPurge.value?.id}
        onConfirm$={doPurgeArchivedAi}
        onCancel$={() => (archivedToPurge.value = null)}
      />

      <LastActiveAiModal
        isOpen={isLastActiveAiModalOpen.value}
        onClose={$(() => {
          isLastActiveAiModalOpen.value = false;
        })}
        aiName={lastActiveAiName.value}
      />

      <LastActiveAiModal
        isOpen={isLastAiDeleteModalOpen.value}
        onClose={$(() => {
          isLastAiDeleteModalOpen.value = false;
        })}
        aiName={lastAiDeleteName.value}
        title="Cannot Delete AI"
        message="You must have at least one AI."
        detail="Create another AI before deleting this one."
      />
    </div>
  );
});

export const head: DocumentHead = {
  title: "Your AIs - Your Own AI",
};
