import { component$, useSignal, useVisibleTask$, $ } from "@builder.io/qwik";
import { backWords, RESTORE_NOTE_EVENT } from "../utils/memoryRestore";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { openUrl } from "@tauri-apps/plugin-opener";
import { getButtonUrl } from "@flowsta/login-button";
import { noteEntitlement } from "../utils/entitlement";
import LiquidMetalButton from "./LiquidMetalButton";
import ConfirmModal from "./ConfirmModal";
import { useAiDataActions } from "../contexts/AiDataContext";
import {
  fetchUsage,
  includedLine,
  resetsLine,
  overageCap,
  formatUsage,
  setUsageTickerEnabled,
  usageTickerEnabled,
  type UsageSummary,
} from "../utils/usagePrefs";

interface VaultStatus {
  installed: boolean;
  unlocked: boolean;
  /** Installed on this computer (found on disk) even when nothing answered. */
  present?: boolean;
}

interface FlowstaSession {
  signed_in: boolean;
  agent_pub_key: string | null;
  tier: string | null;
  linked: boolean | null;
  display_name: string | null;
  web_username: string | null;
  profile_picture: string | null;
}

interface EscrowStatus {
  state:
    | "synced"
    | "island_merging"
    | "island_pending"
    | "island_deferred"
    | "conflict"
    | "unlinked"
    | "vault_unavailable"
    | "vault_locked"
    | "identity_mismatch"
    | "error";
  local_conversations: number | null;
  error: string | null;
  backups_held: boolean;
}

/** The last config-sync round (config_sync.rs): which of the person's other
 *  devices hold copies here and whether one needs the update. */
interface ConfigSyncState {
  checked_at: number;
  devices: { id: string; name: string | null; needs_update: boolean }[];
  updated: number;
  added: number;
}

/** "Synced with Office PC · just now" - one line, or nothing when this is
 *  the identity's only device so far. */
function devicesLine(s: ConfigSyncState | null): { text: string; warn: boolean } | null {
  if (!s || s.devices.length === 0) return null;
  const nameOf = (d: ConfigSyncState["devices"][number]) => d.name || "another of your devices";
  const stale = s.devices.filter((d) => d.needs_update);
  if (stale.length > 0) {
    // Another computer on an older version of Your Own AI (this one is on
    // the newest): it is the one to update.
    const names = stale.map(nameOf).join(" and ");
    return { text: `${names.charAt(0).toUpperCase()}${names.slice(1)} ${stale.length === 1 ? "is" : "are"} on an older version of Your Own AI`, warn: true };
  }
  const [first, ...rest] = s.devices;
  const who = rest.length === 0 ? nameOf(first) : `${nameOf(first)} and ${rest.length} other${rest.length === 1 ? "" : "s"}`;
  const mins = Math.max(0, Math.round((Date.now() - s.checked_at) / 60000));
  const when = mins < 1 ? "just now" : mins < 60 ? `${mins} min ago` : mins < 1440 ? `${Math.round(mins / 60)} h ago` : "more than a day ago";
  return { text: `Synced with ${who} · ${when}`, warn: false };
}

interface RestoreStats {
  ais_added: number;
  ais_replaced: number;
  conversations_restored: number;
  records_restored: number;
  conversations_preserved: number;
  records_preserved: number;
  conversations_skipped: number;
  conversations_deleted_here?: number;
  orphan_entries: number;
  missing_objects: number;
  missing_records: number;
  memory_facts_restored: boolean;
  memory_rows_restored?: number;
  memory_items_in_backup?: number;
  memory_rules_in_backup?: number;
  thumbnails_restored: number;
  knowledge_restored: number;
  documents_restored?: number;
}

const VAULT_DOWNLOAD_URL = "https://flowsta.com/vault/?from=app&app=your-own-ai";

/**
 * Flowsta account + backups settings. Vault detection, sign in with
 * Flowsta (via Vault's approval dialog), plan + Link-my-plan, and the
 * backups/recovery block. Local features never require any of it.
 *
 * `section` renders one half so the settings page can place the account
 * card first and "Backups & recovery" as its own section below: the two
 * halves share this component's state logic, so they stay one component
 * rendered twice rather than a copy-paste split.
 */
interface FlowstaAccountProps {
  section?: "account" | "backups" | "all";
}

/** The computers named in a "siblings_hold_data:[...]" refusal. */
function holdingDevices(msg: string): { id: string; name: string | null }[] {
  const at = msg.indexOf("siblings_hold_data:");
  if (at < 0) return [];
  const rest = msg.slice(at + "siblings_hold_data:".length);
  // The first complete list (an error may carry more text after it).
  for (let end = rest.indexOf("]"); end >= 0; end = rest.indexOf("]", end + 1)) {
    try {
      const list = JSON.parse(rest.slice(0, end + 1));
      return Array.isArray(list) ? list.filter((d) => typeof d?.id === "string") : [];
    } catch { /* not complete yet */ }
  }
  return [];
}

/** What a refused restore says, naming the computers that hold the data. */
function holdingMessage(devices: { name: string | null }[]): string {
  const names = devices.map((d) => d.name || "your other computer");
  if (names.length === 0) {
    return "Your conversations are on another of your computers and arrive from there by themselves.";
  }
  if (names.length === 1) {
    return `Your conversations are on ${names[0]} and arrive from there whenever it's on. If ${names[0]} is gone for good, restore them here instead.`;
  }
  const list = names.length === 2 ? `${names[0]} and ${names[1]}` : `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
  return `Your conversations are on ${list} and arrive from there whenever one of them is on. If they're gone for good, restore them here instead.`;
}

export default component$<FlowstaAccountProps>((props) => {
  const section = props.section ?? "all";
  const vault = useSignal<VaultStatus | null>(null);
  const session = useSignal<FlowstaSession | null>(null);
  const busy = useSignal(false);
  const error = useSignal("");
  // A restore refused because other computers hold the data: which ones, so
  // the person can say one is gone and restore here instead.
  const goneOffer = useSignal<{ devices: { id: string; name: string | null }[]; retry: "key" | "data" } | null>(null);
  // Said BEFORE the browser opens (rule 3 of the connection UX): the dashboard
  // opens signed in through the hand-off, so nothing in the browser asks again.
  const opening = useSignal("");
  // "Open Flowsta Vault" was clicked: the deep link is on its way; the 5 s
  // re-probe flips this card the moment the Vault answers.
  const openingVault = useSignal(false);
  const escrow = useSignal<EscrowStatus | null>(null);
  const configSync = useSignal<ConfigSyncState | null>(null);
  // Outcome of the most recent backup attempt - a held or failed backup
  // must be visible here, never log-only (this section says backups are
  // automatic, so silence reads as success).
  const lastBackup = useSignal<{ status: string; reason?: string } | null>(null);
  const backingUp = useSignal(false);
  const backupNote = useSignal("");
  const escrowBusy = useSignal(false);
  // Which confirmation dialog is open, if any.
  const confirmAction = useSignal<"restore" | "keep_local" | "restore_data" | null>(null);
  const restarting = useSignal(false);
  const restoreDataBusy = useSignal(false);
  const restoreDataResult = useSignal("");
  const restoreDataWarning = useSignal("");
  const { refreshUserAis } = useAiDataActions();

  const syncEscrow = $(async () => {
    if (escrowBusy.value) return;
    escrowBusy.value = true;
    try {
      escrow.value = await invoke<EscrowStatus>("vault_escrow_sync");
    } catch (e) {
      console.warn("[Flowsta] escrow sync failed:", e);
    } finally {
      escrowBusy.value = false;
    }
  });

  const usage = useSignal<UsageSummary | null>(null);
  const tickerOn = useSignal(false);

  const refresh = $(async () => {
    tickerOn.value = usageTickerEnabled();
    fetchUsage().then((u) => (usage.value = u));
    try {
      const [v, s] = await Promise.all([
        invoke<VaultStatus>("flowsta_vault_status"),
        invoke<FlowstaSession>("flowsta_session"),
      ]);
      vault.value = v;
      session.value = s;
      noteEntitlement(s);
      // Reconcile the transcript-key escrow whenever we're signed in. The
      // backend never overwrites a differing Vault copy - a mismatch just
      // reports "conflict" for the panel below.
      if (s.signed_in) {
        await syncEscrow();
        try {
          configSync.value = await invoke<ConfigSyncState | null>("config_sync_status");
        } catch { /* older backend without the command */ }
      } else {
        configSync.value = null;
      }
    } catch (e) {
      console.warn("[Flowsta] status check failed:", e);
    }
  });

  const handleRestore = $(async () => {
    goneOffer.value = null;
    const count = escrow.value?.local_conversations ?? 0;
    try {
      restarting.value = true;
      await invoke("vault_escrow_restore", { acceptDataLoss: count > 0 });
      // On success the app restarts; in dev builds it exits instead.
    } catch (e) {
      restarting.value = false;
      const msg = String(e);
      if (msg.includes("siblings_hold_data")) {
        const devices = holdingDevices(msg);
        error.value = holdingMessage(devices);
        goneOffer.value = devices.length > 0 ? { devices, retry: "key" } : null;
      } else {
        error.value = `Restore failed: ${msg}`;
      }
    } finally {
      confirmAction.value = null;
    }
  });

  // Replay conversations (and any missing AIs) from the Vault "latest"
  // backup onto this device. Idempotent on the backend - conversations
  // already here are skipped, so re-running is always safe.
  const handleRestoreData = $(async () => {
    confirmAction.value = null;
    goneOffer.value = null;
    restoreDataBusy.value = true;
    restoreDataResult.value = "";
    restoreDataWarning.value = "";
    error.value = "";
    try {
      const stats = await invoke<RestoreStats>("vault_restore_conversations");
      const parts: string[] = [];
      if (stats.conversations_restored > 0) {
        parts.push(
          `Restored ${stats.conversations_restored} conversation${stats.conversations_restored === 1 ? "" : "s"} (${stats.records_restored} records).`
        );
      }
      const aisBack = stats.ais_added + stats.ais_replaced;
      if (aisBack > 0) {
        parts.push(`${aisBack} AI${aisBack === 1 ? "" : "s"} brought back.`);
      }
      // Memory's rows may have arrived a moment before the restore, read
      // from the same backup: the line is about what the backup held.
      const what = backWords(stats.memory_items_in_backup ?? 0, stats.memory_rules_in_backup ?? 0);
      const broughtBack = !!stats.memory_rows_restored || stats.conversations_restored + stats.conversations_preserved > 0;
      if (stats.memory_rows_restored || (what && broughtBack)) {
        parts.push(what ? `Your memory is back: ${what}.` : "Your memory is back.");
        window.dispatchEvent(new CustomEvent(RESTORE_NOTE_EVENT));
      } else if (stats.memory_facts_restored) {
        parts.push("Your Memory profile facts restored.");
      }
      if (stats.knowledge_restored > 0) {
        parts.push(
          `${stats.knowledge_restored} authored knowledge entr${stats.knowledge_restored === 1 ? "y" : "ies"} restored.`
        );
      }
      if (stats.documents_restored) {
        parts.push(
          `${stats.documents_restored} document${stats.documents_restored === 1 ? "" : "s"} restored; the files are being read from where they were, and the Knowledge tab asks for any that moved.`
        );
      }
      if (stats.conversations_preserved > 0) {
        parts.push(
          `${stats.conversations_preserved} conversation${stats.conversations_preserved === 1 ? "" : "s"} from deleted AIs preserved - kept in your data and backups, not shown in the app.`
        );
      }
      if (stats.conversations_restored === 0 && stats.conversations_preserved === 0) {
        parts.push(
          stats.conversations_skipped > 0
            ? "Everything in your Vault backup is already on this device."
            : "No conversations found in your Vault backup."
        );
      }
      if (stats.conversations_deleted_here) {
        parts.push(
          `${stats.conversations_deleted_here} conversation${stats.conversations_deleted_here === 1 ? "" : "s"} you deleted on this device stayed deleted.`
        );
      }
      restoreDataResult.value = parts.join(" ");
      // Partial-recovery honesty: anything the backup promised but could
      // not deliver is a warning, never silence.
      const warnings: string[] = [];
      if (stats.missing_objects > 0) {
        warnings.push(
          `${stats.missing_objects} conversation object${stats.missing_objects === 1 ? " was" : "s were"} missing or corrupted in the Vault (about ${stats.missing_records} record${stats.missing_records === 1 ? "" : "s"}) and could not be recovered. Everything else was restored. The next backup from the device that has them uploads them again.`
        );
      }
      if (stats.orphan_entries > 0) {
        warnings.push(
          `${stats.orphan_entries} record${stats.orphan_entries === 1 ? "" : "s"} in the backup had no parent conversation (truncated or partial backup) and could not be restored.`
        );
      }
      restoreDataWarning.value = warnings.join(" ");
      await refreshUserAis();
    } catch (e) {
      const msg = String(e);
      if (msg.includes("siblings_hold_data")) {
        const devices = holdingDevices(msg);
        error.value = holdingMessage(devices);
        goneOffer.value = devices.length > 0 ? { devices, retry: "data" } : null;
      } else if (msg.includes("key_mismatch")) {
        error.value =
          "Your Vault backup was made by a different setup of this app. Restore from Vault first (above), then try again.";
      } else if (msg.includes("no_backup")) {
        error.value = "No conversation backup found in your Vault yet.";
      } else if (msg.includes("identity_mismatch")) {
        error.value =
          "Your Vault is signed in as someone else. Unlock the identity this device belongs to, or restore from this Vault to make the device theirs.";
      } else if (msg.includes("vault_locked")) {
        error.value = "Your Vault is locked. Unlock it and try again.";
      } else if (msg.includes("vault_unavailable")) {
        error.value = "Flowsta Vault isn't running. Start it and try again.";
      } else {
        error.value = `Restore failed: ${msg}`;
      }
    } finally {
      restoreDataBusy.value = false;
    }
  });

  // "<name> is gone": stop waiting for those computers (the wait resumes by
  // itself if one writes again), then the same restore again.
  const handleGone = $(async () => {
    const offer = goneOffer.value;
    if (!offer) return;
    goneOffer.value = null;
    error.value = "";
    for (const d of offer.devices) {
      await invoke("line_stop_waiting", { device: d.id }).catch((e) => console.warn("[Flowsta] stop waiting:", e));
    }
    if (offer.retry === "data") await handleRestoreData();
    else await handleRestore();
  });

  const handleKeepLocal = $(async () => {
    try {
      escrow.value = await invoke<EscrowStatus>("vault_escrow_keep_local");
    } catch (e) {
      error.value = `Could not update the Vault backup: ${String(e)}`;
    } finally {
      confirmAction.value = null;
    }
  });

  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(async ({ cleanup }) => {
    await refresh();
    try {
      lastBackup.value = await invoke<{ status: string; reason?: string } | null>(
        "last_backup_outcome"
      );
    } catch { /* older backend without the command */ }
    const unlistenBackup = await listen<{ status: string; reason?: string }>(
      "escrow-backup-outcome",
      (event) => {
        lastBackup.value = event.payload;
        if (backingUp.value) {
          backingUp.value = false;
          backupNote.value = "";
        }
      }
    );
    cleanup(() => unlistenBackup());
    // Live-poll Vault state until signed in - installing or unlocking
    // Vault updates this section without restarting the app.
    const interval = setInterval(async () => {
      // Don't poll while a sign-in is in flight - the authenticate call
      // holds a long request open on Vault, and concurrent /status polls
      // pile up against it. Also stop once signed in.
      if (!session.value?.signed_in && !busy.value) await refresh();
    }, 5000);
    cleanup(() => clearInterval(interval));
    // A plan activated (the layout's focus re-check noticed) - re-read so
    // the pitch gives way to the usage card without a manual refresh.
    const onEntitlement = () => { if (!busy.value) void refresh(); };
    window.addEventListener("entitlementChanged", onEntitlement);
    cleanup(() => window.removeEventListener("entitlementChanged", onEntitlement));
    // The stored identity follows the Vault's answer: re-read on focus (a
    // connection revoked on another device reaches the Vault between
    // visits) and the moment the backend signs this device out.
    const onFocus = () => { if (session.value?.signed_in && !busy.value) void refresh(); };
    window.addEventListener("focus", onFocus);
    cleanup(() => window.removeEventListener("focus", onFocus));
    const unlistenSession = await listen<{ reason?: string }>("flowsta-session-changed", (ev) => {
      // Told, not inferred: a Disconnect in the Vault (on this device or
      // another) says so here instead of the card quietly going signed-out.
      if (ev.payload?.reason === "revoked") error.value = "Your Vault disconnected Your Own AI. Sign in again to continue.";
      if (ev.payload?.reason === "unlinked") error.value = "This device was unlinked from your account. Sign in again to continue.";
      if (ev.payload?.reason === "ended") error.value = "Your sign-in ended. Sign in again to continue.";
      if (!busy.value) void refresh();
    });
    cleanup(() => unlistenSession());
  });

  const handleSignIn = $(async () => {
    busy.value = true;
    error.value = "";
    try {
      session.value = await invoke<FlowstaSession>("flowsta_sign_in");
    } catch (e) {
      const msg = String(e);
      if (msg.includes("vault_locked")) {
        error.value = "Your Vault is locked. Unlock it and try again.";
      } else if (msg.includes("vault_not_found")) {
        error.value = "Flowsta Vault isn't running. Start it and try again.";
      } else if (msg.includes("vault_interrupted")) {
        error.value =
          "Your Vault stopped answering before the sign-in finished. It may have locked. Unlock it and try again.";
      } else if (msg.includes("denied") || msg.includes("rejected") || msg.includes("user_denied")) {
        error.value = "You declined the sign-in in your Vault.";
      } else {
        error.value = msg.includes("link_denied") ? "You declined the connection in your Vault." : msg.includes("identity_switched") || msg.includes("identity_mismatch") ? "Your Vault holds a different identity now. Sign out here, then sign in again." : "Sign-in failed. Try again. If it keeps happening, the log file has the detail."; console.warn("[flowsta] sign-in failed:", msg);
      }
      // Re-probe so the section reflects Vault's real current state
      // (locked / gone) and offers the right next action.
      await refresh();
    } finally {
      busy.value = false;
      await refresh();
    }
  });

  const handleSignOut = $(async () => {
    await invoke("flowsta_sign_out");
    await refresh();
  });

  const handleLinkPlan = $(async () => {
    opening.value = "Your browser opens signed in.";
    try {
      const url = await invoke<string>("flowsta_handoff_url");
      await openUrl(url);
    } catch (e) {
      opening.value = "";
      error.value = String(e);
      return;
    }
    setTimeout(() => { opening.value = ""; }, 6000);
  });

  const signedIn = () => !!session.value?.signed_in;

  return (
    <section class="bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]">
      {section !== "backups" && (
        <>
      <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-1">
        Your Flowsta Identity
      </h2>
      <p class="text-sm text-[var(--text-secondary)] mb-3">
        Everything offline works without this, forever. Flowsta Vault is a free app that keeps your identity on your own computer. No password, and nobody can lock you out, not even us. Connect it and Your Own AI can:
      </p>
      {!signedIn() && (
        <>
          <ul class="mb-3 space-y-1.5 text-sm text-[var(--text-secondary)]">
            <li class="flex items-start gap-2">
              <span class="text-emerald-400 mt-0.5">✓</span>
              <span>
                Back up your AIs, conversations and memory, and sync them between devices.
              </span>
            </li>
            <li class="flex items-start gap-2">
              <span class="text-emerald-400 mt-0.5">✓</span>
              <span>
                Sign your exports, so anyone can check they came from you.
              </span>
            </li>
            <li class="flex items-start gap-2">
              <span class="text-emerald-400 mt-0.5">✓</span>
              <span>
                Use online models with your Vault signing you in. The most private way possible to use online models.
              </span>
            </li>
          </ul>
          <p class="mb-4 text-xs text-[var(--text-muted)]">
            Free, about two minutes. The Vault gives you 24 recovery words to keep on paper. They are the only way back in, which is why no one can take it from you.
          </p>
        </>
      )}

      {error.value && (
        <p class="mb-4 rounded-lg border border-red-800 bg-red-900/30 p-3 text-sm text-red-300">
          {error.value}
        </p>
      )}

      {goneOffer.value && (
        <button
          type="button"
          data-testid="gone-restore-here"
          class="mb-4 rounded-full border border-[var(--border-subtle)] px-5 py-2 text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:border-[var(--text-muted)]"
          onClick$={handleGone}
        >
          {goneOffer.value.devices.length === 1
            ? `${goneOffer.value.devices[0].name || "That computer"} is gone: restore here`
            : "They're gone: restore here"}
        </button>
      )}

      {!vault.value ? (
        <p class="text-sm text-[var(--text-muted)]">Checking for Flowsta Vault…</p>
      ) : !vault.value.installed && vault.value.present ? (
        <div class="space-y-3" data-testid="vault-closed">
          <p class="text-sm text-[var(--text-secondary)]">
            Flowsta Vault is on this computer but not open.
          </p>
          <LiquidMetalButton onClick$={async () => { openingVault.value = true; await openUrl("flowsta://open/v1"); setTimeout(() => { openingVault.value = false; }, 15000); }}>
            <span class="px-5 py-2.5 text-sm">Open Flowsta Vault</span>
          </LiquidMetalButton>
          <button
            class="ml-3 text-sm text-[var(--text-link)] hover:underline"
            onClick$={refresh}
          >
            Not showing up? Check again
          </button>
          {openingVault.value && (
            <p class="text-xs text-[var(--text-muted)]">Opening Flowsta Vault… this page notices the moment it is ready.</p>
          )}
        </div>
      ) : !vault.value.installed ? (
        <div class="space-y-3">
          <p class="text-sm text-[var(--text-secondary)]">
            Get the Vault and create your identity in it. This page notices the moment it is ready.
          </p>
          <LiquidMetalButton onClick$={() => openUrl(VAULT_DOWNLOAD_URL)}>
            <span class="px-5 py-2.5 text-sm">Get Flowsta Vault - free</span>
          </LiquidMetalButton>
          <button
            class="ml-3 text-sm text-[var(--text-link)] hover:underline"
            onClick$={refresh}
          >
            Not showing up? Check again
          </button>
        </div>
      ) : !session.value?.signed_in ? (
        <div class="space-y-3">
          {!vault.value.unlocked && (
            <div class="space-y-2">
              <p class="text-sm text-amber-300">
                Your Vault is locked. Unlock it, then sign in.
              </p>
              {/* A Vault answering on this computer is not always YOURS:
                  another Windows or macOS account still signed in keeps
                  its Vault running, and the port is shared. Keep the
                  install path visible so a fresh account is never told
                  to unlock something it never installed. */}
              <p class="text-sm text-[var(--text-muted)]">
                Is this Vault from another user account on this computer? Install{" "}
                <button
                  type="button"
                  class="text-[var(--text-link)] hover:underline"
                  onClick$={() => openUrl(VAULT_DOWNLOAD_URL)}
                >
                  Flowsta Vault </button>{" "} under this account too, then check again.
              </p>
            </div>
          )}
          <button
            type="button"
            onClick$={handleSignIn}
            disabled={busy.value || !vault.value.unlocked}
            aria-label="Sign in with Flowsta"
            class="block cursor-pointer transition-opacity hover:opacity-85 disabled:cursor-not-allowed disabled:opacity-50"
            style={{ border: "none", background: "transparent", padding: "0" }}
          >
            <img
              src={getButtonUrl("dark", "pill")}
              alt="Sign in with Flowsta"
              width={175}
              height={40}
            />
          </button>
          <p class="text-xs text-[var(--text-muted)]">
            {busy.value
              ? "Waiting for your Vault…" : "Your Vault asks you to approve."}
          </p>
        </div>
      ) : (
        <div class="space-y-4">
          <div class="flex items-center justify-between rounded-lg bg-[var(--bg-main)] p-4">
            <div class="flex min-w-0 items-center gap-3">
              {session.value.profile_picture ? (
                <img
                  src={session.value.profile_picture}
                  alt=""
                  width={40}
                  height={40}
                  class="h-10 w-10 shrink-0 rounded-full object-cover"
                />
              ) : (
                <div class="flex h-10 w-10 shrink-0 items-center justify-center rounded-full bg-[var(--bg-button-secondary)] font-varela text-white">
                  {(session.value.display_name || session.value.web_username || "?").charAt(0).toUpperCase()}
                </div>
              )}
              <div class="min-w-0">
                <p class="truncate text-sm text-[var(--text-primary)]">
                  {session.value.display_name || "Signed in with Flowsta"}
                  {session.value.web_username && (
                    <span class="ml-2 text-xs text-[var(--text-muted)]">@{session.value.web_username}</span>
                  )}
                </p>
                <p class="truncate font-mono text-xs text-[var(--text-muted)]">
                  {session.value.agent_pub_key?.slice(0, 12)}…{session.value.agent_pub_key?.slice(-6)}
                </p>
              </div>
            </div>
            <span
              class={`rounded-full px-3 py-1 text-xs font-medium ${
                session.value.tier && session.value.tier !== "free"
                  ? "bg-emerald-900/50 text-emerald-300"
                  : "bg-[var(--bg-input)] text-[var(--text-secondary)]"
              }`}
            >
              {(session.value.tier || "free").toUpperCase()}
            </span>
          </div>

          {usage.value && (
            <div class="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-main)] p-4">
              <div class="flex items-center justify-between gap-3">
                <div>
                  <p class="text-sm text-[var(--text-primary)]">
                    {formatUsage(usage.value)}
                  </p>
                  <p class="mt-0.5 text-xs text-[var(--text-muted)]">
                    {includedLine(usage.value)} · {resetsLine(usage.value)} · {usage.value.requests} requests
                    {usage.value.overage_opt_in && usage.value.overage_usd > 0
                      ? ` · $${usage.value.overage_usd.toFixed(2)} overage so far`
                      : ""}
                  </p>
                  {usage.value.overage_opt_in && (
                    <p class="mt-1 text-xs text-[var(--text-muted)]">
                      Past your allowance you pay the same rates. We charge your card whenever accrued overage reaches {overageCap(usage.value)}, and again when the period ends; if a charge fails, online models pause past your allowance until the invoice is paid.
                    </p>
                  )}
                  {usage.value.overage_hold && (
                    <p class="mt-1 text-xs text-amber-400">
                      Your ${usage.value.overage_hold.amount_usd.toFixed(2)} overage invoice for {usage.value.overage_hold.month} hasn't been paid - online models pause past your allowance until it is.
                      {usage.value.overage_hold.hosted_invoice_url && (
                        <>
                          {" "}
                          <button
                            type="button"
                            class="text-[var(--text-link)] hover:underline"
                            onClick$={async () => {
                              const { openUrl } = await import("@tauri-apps/plugin-opener");
                              await openUrl(usage.value!.overage_hold!.hosted_invoice_url!);
                            }}
                          >
                            Pay the invoice
                          </button>
                        </>
                      )}
                    </p>
                  )}
                </div>
              </div>
              <div class="mt-3 flex items-center justify-between gap-3 border-t border-[var(--border-subtle)] pt-3">
                <div>
                  <p class="text-sm text-[var(--text-primary)]">Show usage in the header</p>
                  <p class="mt-0.5 text-xs text-[var(--text-muted)]">
                    A small live "{formatUsage(usage.value)}" pill beside the
                    model indicator. Off keeps the header clean.
                  </p>
                </div>
                <button
                  onClick$={() => {
                    setUsageTickerEnabled(!tickerOn.value);
                    tickerOn.value = !tickerOn.value;
                  }}
                  class={`relative h-6 w-11 shrink-0 rounded-full transition-colors ${
                    tickerOn.value ? "bg-emerald-500" : "bg-[var(--border-subtle)]"
                  }`}
                  aria-label="Show usage in the header"
                >
                  <span
                    class={`absolute top-0.5 h-5 w-5 rounded-full bg-white transition-all ${
                      tickerOn.value ? "left-[22px]" : "left-0.5"
                    }`}
                  />
                </button>
              </div>
            </div>
          )}

          {(session.value.linked === false ||
            session.value.tier === "free") && (
            // Linked is not entitled: a device can be linked to a FREE
            // account (linking rides sign-in/checkout independently now),
            // and that account still needs the pitch, not "you're all set".
            <div class="rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-main)] p-4">
              <p class="text-sm font-medium text-[var(--text-primary)]">
                Give your AIs the online frontier
              </p>
              <p class="mt-1 text-xs text-[var(--text-muted)]">
                One plan adds models from OpenAI (GPT), Grok, Meta, Kimi, DeepSeek, Qwen and GLM, plus Perplexity web search, next to your offline models. Smart routing picks the model for each message, and your AIs remember you online or off. From $20 a month, every dollar back as model credit. Everything offline stays free.
              </p>
              <div class="mt-3">
                <LiquidMetalButton onClick$={handleLinkPlan}>
                  <span class="px-5 py-2 text-sm">See plans</span>
                </LiquidMetalButton>
              </div>
              {opening.value && (
                <p class="mt-2 text-xs text-[var(--text-secondary)]" data-testid="plans-opening">{opening.value}</p>
              )}
              <p class="mt-2 text-xs text-[var(--text-muted)]">
                Already subscribed? See plans links this device to your plan too. Just did it?{" "}
                <button
                  class="text-[var(--text-link)] hover:underline"
                  onClick$={refresh}
                >
                  Refresh </button>
              </p>
            </div>
          )}

          {session.value.linked !== false &&
            session.value.tier &&
            session.value.tier !== "free" && (
              <button
                class="block text-sm text-[var(--text-link)] hover:underline"
                onClick$={async () => {
                  const url = await invoke<string>("flowsta_account_url");
                  await openUrl(url);
                }}
              >
                Manage plan
              </button>
            )}

          {devicesLine(configSync.value) && (
            <button
              type="button"
              class={`block text-left text-xs bg-transparent border-none p-0 cursor-pointer hover:underline ${devicesLine(configSync.value)!.warn ? "text-amber-300" : "text-[var(--text-muted)]"}`}
              data-testid="flowsta-devices-line"
              onClick$={() => document.getElementById("settings-devices")?.scrollIntoView({ behavior: "smooth" })}
            >
              {devicesLine(configSync.value)!.text}
            </button>
          )}

          {escrow.value?.state === "identity_mismatch" && (
            <div class="rounded-lg border border-amber-700/60 bg-amber-900/20 p-4">
              <p class="text-sm font-medium text-amber-200">
                Your Vault is signed in as someone else
              </p>
              <p class="mt-1 text-xs text-[var(--text-secondary)]">
                The AIs and conversations on this device belong to a different
                Flowsta identity, so backups are paused. Unlock that identity's
                Vault to continue, or restore from this Vault below to make
                the device theirs (that replaces what is here).
              </p>
            </div>
          )}

          <button
            class="mt-3 block text-sm text-[var(--text-muted)] underline hover:text-[var(--text-secondary)]"
            onClick$={handleSignOut}
          >
            Sign out
          </button>
        </div>
      )}
        </>
      )}

      {/* Backups & recovery - the CAL story. The recovery KEY is escrowed
          automatically when signed in; the copy stays precise about which
          is which. Standalone section when `section === "backups"`. */}
      {section !== "account" && (
      <div class={section === "backups" ? "" : "mt-6 border-t border-[var(--border-subtle)] pt-4"}>
        {section === "backups" ? (
          <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-1">
            Backups & recovery
          </h2>
        ) : (
          <h3 class="text-sm font-semibold text-[var(--text-primary)]">
            Backups & data export
          </h3>
        )}
        <p class="mt-1 text-sm text-[var(--text-secondary)]">
          Your conversations live on this device, encrypted so only you can
          read them. While you're signed in they back up to your Flowsta
          Vault automatically, together with what a new machine needs to
          read them. The Vault's "Download Export" hands you all of it,
          readable, to take anywhere. No lock-in, by design.
        </p>
        {/* Key conflict = the start of the RECOVERY story, so it lives here
            with the rest of it, framed as the two steps it actually is.
            (It used to sit in the account card above, which read as a
            second, competing "restore from Vault" narrative.) */}
        {/* No join card: joining the identity's network is part of signing
            in - the activity tray says what syncs and offers the one restart
            the conversations need (device_sync.rs). */}
        {signedIn() && escrow.value?.state === "island_deferred" && (
          <p class="mt-3 text-xs text-[var(--text-muted)]" data-testid="island-later">
            Your other devices join at the next launch.
          </p>
        )}
        {signedIn() && escrow.value?.state === "island_merging" && (
          <div class="mt-3 rounded-lg border border-[var(--border-subtle)] bg-[var(--bg-card)] p-4">
            <p class="text-sm font-medium">Joining your other devices</p>
            <p class="mt-1 text-xs text-[var(--text-secondary)]">
              The conversations already on this device are being brought into your identity, so every device shows the same ones. Your Own AI restarts in a moment.
            </p>
          </div>
        )}
        {signedIn() && escrow.value?.state === "conflict" && (
          <div class="mt-3 rounded-lg border border-amber-700/60 bg-amber-900/20 p-4">
            <p class="text-sm font-medium text-amber-200">
              Pick up where you left off
            </p>
            <p class="mt-1 text-xs text-[var(--text-secondary)]">
              This is a fresh install. Your Vault backup brings it back in
              two steps: restore (the app restarts), then bring your
              conversations back.
              {(escrow.value.local_conversations ?? 0) > 0
                ? ` This device already has ${escrow.value.local_conversations} conversation record${escrow.value.local_conversations === 1 ? "" : "s"} of its own. Restoring deletes ${escrow.value.local_conversations === 1 ? "it" : "them"}.`
                : ""}
            </p>
            <div class="mt-3 flex flex-col-reverse gap-2 sm:flex-row sm:items-center">
              <button
                class="rounded-full border border-[var(--border-subtle)] px-5 py-2 text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:border-[var(--text-muted)]"
                onClick$={() => (confirmAction.value = "keep_local")}
              >
                Keep this device as is
              </button>
              <LiquidMetalButton onClick$={() => (confirmAction.value = "restore")}>
                <span class="px-5 py-2 text-sm">Step 1: Restore from Vault</span>
              </LiquidMetalButton>
            </div>
          </div>
        )}
        {!signedIn() && section === "backups" && (
          <p class="mt-2 text-xs text-[var(--text-muted)]">
            Connect your Flowsta Vault above to turn on automatic backup.
          </p>
        )}
        {signedIn() && escrow.value?.state === "synced" && !escrow.value.backups_held && (
          <p class="mt-2 text-xs text-emerald-400">
            ✓ Backed up to your Vault automatically. A new machine can pick
            up where you left off.
          </p>
        )}
        {signedIn() && escrow.value?.backups_held && (
          <p class="mt-2 text-xs text-amber-300">
            Automatic backups are paused: your Vault backup may hold
            conversations this device doesn't (after a restore or a reset).
            Restore conversations from Vault below to resume - or they
            resume on their own if the Vault backup turns out to be empty.
          </p>
        )}
        {signedIn() && escrow.value?.state === "vault_locked" && (
          <p class="mt-2 text-xs text-amber-300">
            Your Vault is locked - backups resume when you unlock it.
          </p>
        )}
        {/* The last backup attempt was refused or failed. The Vault-side
            restore hold has no local marker, so without this line the
            refusal would be invisible. ONE amber voice at a time: whenever
            a richer escrow-state panel (key conflict, locked, identity
            mismatch, this device's restore-pending) is already telling the
            story, this line stays silent - those states pause backups by
            definition and their panels carry the action to take. */}
        {signedIn() &&
          lastBackup.value &&
          lastBackup.value.status !== "ok" &&
          !(lastBackup.value.reason ?? "").includes("restore_pending") &&
          !(lastBackup.value.reason ?? "").includes("escrow_conflict") &&
          escrow.value?.state !== "vault_locked" &&
          escrow.value?.state !== "conflict" &&
          escrow.value?.state !== "identity_mismatch" &&
          !escrow.value?.backups_held && (
            <p class="mt-2 text-xs text-amber-300">
              {/* Substring match: vault refusals arrive wrapped (e.g.
                  "backup object conv-… rejected: restore_choice_pending"). */}
              {(lastBackup.value.reason ?? "").includes("restore_choice_pending")
                ? "Automatic backups are paused: your Vault was just restored and is waiting for you to import your Vault export (or choose to start fresh) in the Vault. Backups resume once you decide."
                : (lastBackup.value.reason ?? "").includes("escrow_conflict")
                  ? "Automatic backups are paused: your Vault backup was made by a different setup of this app. Restore from Vault in Backups & recovery, or keep this device as is, to resume."
                  : (lastBackup.value.reason ?? "").includes("empty_would_overwrite")
                    ? "Automatic backups are paused: the Vault backup has conversations this device doesn't. Restore conversations from Vault below to resume."
                    : (lastBackup.value.reason ?? "").includes("probe_failed")
                      ? "The last backup couldn't check the Vault first, so it held off. It retries automatically."
                      : `The last backup attempt didn't complete (${lastBackup.value.reason ?? "unknown"}). It retries automatically; the log file has detail.`}
            </p>
          )}
        {signedIn() && escrow.value?.state === "identity_mismatch" && section === "backups" && (
          <p class="mt-2 text-xs text-amber-300">
            Backups are paused: your Vault is unlocked under a different
            identity than the one this device's data belongs to. See Your
            Flowsta Identity above.
          </p>
        )}
        {signedIn() && (
          <div class="mt-3">
            <div class="flex flex-wrap items-center gap-3">
            {section === "backups" && escrow.value?.state === "synced" && !escrow.value.backups_held && (
            <LiquidMetalButton
              variant="secondary"
              class="px-3 py-1.5 text-xs"
              disabled={backingUp.value}
              onClick$={async () => {
                backingUp.value = true;
                backupNote.value = "";
                try {
                  const r = await invoke<{ records?: number; skipped?: string }>("vault_backup_now");
                  backupNote.value = r?.skipped
                    ? "Held: " + r.skipped
                    : "Backed up" + (r?.records != null ? ` (${r.records} records)` : "") + ".";
                } catch (e) {
                  if (String(e) === "backup_in_progress") {
                    // The launch pass or the unlock fired one first; the
                    // outcome listener clears this when it finishes.
                    backupNote.value = "A backup is already running. It will show here when it finishes.";
                    return;
                  }
                  backupNote.value = `Backup did not complete (${String(e)}).`;
                }
                backingUp.value = false;
              }}
            >
              {backingUp.value ? "Backing up..." : "Back up now"}
            </LiquidMetalButton>
            )}
            <LiquidMetalButton
              variant="secondary"
              class="px-3 py-1.5 text-xs"
              disabled={restoreDataBusy.value}
              testId="restore-conversations"
              onClick$={() => (confirmAction.value = "restore_data")}
            >
              {restoreDataBusy.value
                ? "Restoring conversations..."
                : "Restore conversations from Vault"}
            </LiquidMetalButton>
            </div>
            {backupNote.value && <p class="mt-2 text-xs text-[var(--text-muted)]">{backupNote.value}</p>}
            <p class="mt-2 text-xs text-[var(--text-muted)]">
              New device, or something missing? This brings the conversations
              (and AIs) in your Vault backup onto this device. Nothing here is
              deleted or overwritten.
            </p>
            {restoreDataResult.value && (
              <p class="mt-2 text-xs text-emerald-400">{restoreDataResult.value}</p>
            )}
            {restoreDataWarning.value && (
              <p class="mt-2 rounded-lg border border-amber-700/60 bg-amber-900/20 p-3 text-xs text-amber-200">
                {restoreDataWarning.value}
              </p>
            )}
            {/* The account half renders errors too, but as a separate
                component instance when the settings page splits sections -
                without this block, restore failures were invisible here. */}
            {error.value && section === "backups" && (
              <p class="mt-2 rounded-lg border border-red-800 bg-red-900/30 p-3 text-sm text-red-300">
                {error.value}
              </p>
            )}
            {goneOffer.value && section === "backups" && (
              <button
                type="button"
                data-testid="gone-restore-here"
                class="mt-2 rounded-full border border-[var(--border-subtle)] px-5 py-2 text-sm text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:border-[var(--text-muted)]"
                onClick$={handleGone}
              >
                {goneOffer.value.devices.length === 1
                  ? `${goneOffer.value.devices[0].name || "That computer"} is gone: restore here`
                  : "They're gone: restore here"}
              </button>
            )}
          </div>
        )}
      </div>
      )}

      <ConfirmModal
        isOpen={confirmAction.value === "restore"}
        title="Restore from Vault?"
        message={
          (escrow.value?.local_conversations ?? 0) > 0
            ? `Your Own AI restarts as the setup saved in your Vault. The ${escrow.value?.local_conversations} conversation record${escrow.value?.local_conversations === 1 ? "" : "s"} on this device will be permanently deleted. A copy of this device's current setup is saved to a file first, and your AIs and downloaded models stay.`
            : "Your Own AI restarts as the setup saved in your Vault. Your AIs and downloaded models stay, and a copy of this device's current setup is saved to a file first."
        }
        confirmLabel={restarting.value ? "Restarting…" : "Restore and restart"}
        variant={(escrow.value?.local_conversations ?? 0) > 0 ? "danger" : "default"}
        busy={restarting.value}
        onConfirm$={handleRestore}
        onCancel$={() => (confirmAction.value = null)}
      />
      <ConfirmModal
        isOpen={confirmAction.value === "restore_data"}
        title="Restore conversations from Vault?"
        message="Your Own AI will bring the conversations stored in your Vault backup onto this device, and add any AIs from the backup that aren't here yet. Conversations already on this device are skipped - nothing is deleted or overwritten."
        confirmLabel="Restore conversations"
        onConfirm$={handleRestoreData}
        onCancel$={() => (confirmAction.value = null)}
      />
      <ConfirmModal
        isOpen={confirmAction.value === "keep_local"}
        title="Keep this device as is?"
        message="Your Vault backup is replaced with this device's. Conversations from the old backup can only be read with the old setup, so a copy of it is saved to a file on this device first - nothing is lost."
        confirmLabel="Replace Vault backup"
        variant="danger"
        onConfirm$={handleKeepLocal}
        onCancel$={() => (confirmAction.value = null)}
      />
    </section>
  );
});
