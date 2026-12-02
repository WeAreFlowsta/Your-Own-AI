import { moreMemoryControls, setMoreMemoryControls } from "../../utils/memoryMore";
import { loadedModelNow } from "../../utils/loadedModel";
import { getAgentView, setAgentView } from "../../utils/agentView";
import {
  component$,
  useSignal,
  useVisibleTask$,
  useContext,
  Slot,
  $,
  type Signal,
  type QRL,
} from "@builder.io/qwik";
import { useNavigate, type DocumentHead } from "@builder.io/qwik-city";
import { BackButton } from "../../components/BackButton";
import AppHeader from "../../components/AppHeader";
import { useHeaderWorkspace } from "../../hooks/useHeaderWorkspace";
import packageJson from "../../../package.json";
import { ThemeContext } from "../layout";
import { HIGHLIGHTS, type HighlightId, setHighlight, storedHighlight } from "../../utils/appearance";
import { LiquidMetalBorder } from "../../components/LiquidMetalBorder";
import FlowstaAccount from "../../components/FlowstaAccount";
import DevicesSettings from "../../components/DevicesSettings";
import ComponentsSettings from "../../components/ComponentsSettings";
import EnginesSettings from "../../components/EnginesSettings";
import ExternalAccess from "../../components/ExternalAccess";
import ConfirmModal from "../../components/ConfirmModal";
import LiquidMetalButton from "../../components/LiquidMetalButton";
import { helpTipsEnabled, setHelpTipsEnabled, resetHelpDismissals } from "../../utils/helpPrefs";
import { downloadUpdateNow, setAutoUpdates, updateStatus, type WaitingUpdate } from "../../utils/updates";
import {
  ensureMedicalModel,
  isMedicalSpecialist,
  medicalOnlineAlways,
  setMedicalModel,
  setMedicalOnlineAlways,
} from "../../utils/medicalModel";
import { modelManager } from "../../utils/modelManager";
import {
  PERMISSION_MODE_COPY,
  defaultPermissionMode,
  setDefaultPermissionMode,
  type AgentPermissionMode,
} from "../../utils/agentPermissions";
import { LuChevronDown, LuChevronLeft } from "@qwikest/icons/lucide";
import { AutoRoutingModels } from "../../components/AutoRoutingModels";
import { RoutingBreakdown } from "../../components/RoutingBreakdown";
import { AUTO_ROUTING_CHANGED } from "../../utils/autoRouting";

/** One "which online model answers" row: label + recommended-or-override
    dropdown. Native <select> popups are GTK-themed on webkit (they ignore our
    light/dark vars), so this uses the same custom-dropdown pattern as the
    Offline Models sort control. */
const OnlineModelPicker = component$<{
  label: string;
  hint: string;
  recommended: string;
  storageKey: string;
  selected: Signal<string>;
  models: Signal<{ id: string; display_name: string }[]>;
}>((props) => {
  const open = useSignal(false);
  const currentLabel = props.selected.value
    ? (props.models.value.find((m) => m.id === props.selected.value)?.display_name ??
      props.selected.value.replace("online:", ""))
    : `Recommended (${props.recommended})`;
  return (
    <div class="flex flex-col sm:flex-row sm:items-center gap-2 sm:gap-4 py-3 border-b border-[var(--border-subtle)] last:border-b-0">
      <div class="flex-1 min-w-0">
        <div class="text-sm font-medium text-[var(--text-primary)]">{props.label}</div>
        <div class="text-xs text-[var(--text-secondary)] mt-0.5">{props.hint}</div>
      </div>
      <div class="relative shrink-0">
        <button
          type="button"
          onClick$={() => { open.value = !open.value; }}
          class="flex items-center justify-between gap-2 min-w-[13rem] px-3 py-2 rounded-xl text-sm bg-[var(--bg-main)] text-[var(--text-primary)] border border-[var(--border-subtle)] hover:opacity-90 focus:outline-none"
        >
          <span class="truncate">{currentLabel}</span>
          <LuChevronDown class="w-4 h-4 text-[var(--text-muted)] flex-shrink-0" />
        </button>
        {open.value && (
          <>
            <div class="fixed inset-0 z-40" onClick$={() => { open.value = false; }} />
            <div class="absolute right-0 top-full mt-1 min-w-[13rem] max-h-64 overflow-y-auto z-50 rounded-lg bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] shadow-xl py-1">
              <div class="px-3 pt-1.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-[var(--text-muted)]">
                Online models
              </div>
              <button
                type="button"
                onClick$={async () => {
                  props.selected.value = "";
                  localStorage.removeItem(props.storageKey);
                  open.value = false;
                  try {
                    const { Store } = await import("@tauri-apps/plugin-store");
                    const store = await Store.load("settings.json");
                    await store.set(props.storageKey, "");
                    await store.save();
                  } catch { /* store mirror is best-effort */ }
                }}
                class={`block w-full text-left px-3 py-1.5 text-sm hover:bg-[var(--bg-card)] transition-colors ${
                  !props.selected.value
                    ? "text-[var(--text-primary)] font-medium"
                    : "text-[var(--text-secondary)]"
                }`}
              >
                Recommended ({props.recommended})
              </button>
              {props.models.value.map((m) => (
                <button
                  key={m.id}
                  type="button"
                  onClick$={async () => {
                    props.selected.value = m.id;
                    localStorage.setItem(props.storageKey, m.id);
                    open.value = false;
                    try {
                      const { Store } = await import("@tauri-apps/plugin-store");
                      const store = await Store.load("settings.json");
                      await store.set(props.storageKey, m.id);
                      await store.save();
                    } catch { /* store mirror is best-effort */ }
                  }}
                  class={`block w-full text-left px-3 py-1.5 text-sm hover:bg-[var(--bg-card)] transition-colors ${
                    m.id === props.selected.value
                      ? "text-[var(--text-primary)] font-medium"
                      : "text-[var(--text-secondary)]"
                  }`}
                >
                  {m.display_name}
                </button>
              ))}
            </div>
          </>
        )}
      </div>
    </div>
  );
});

/** The page's section order — drives both the layout and the jump nav. */
const SECTIONS = [
  { id: "settings-account", label: "Flowsta Identity" },
  { id: "settings-backups", label: "Backups & recovery" },
  { id: "settings-devices", label: "Devices" },
  { id: "settings-behavior", label: "AI behavior" },
  { id: "settings-memory", label: "Memory" },
  { id: "settings-routing", label: "Routing" },
  { id: "settings-agent", label: "Agent" },
  { id: "settings-components", label: "Storage" },
  { id: "settings-engines", label: "Engines" },
  { id: "settings-external", label: "External access" },
  { id: "settings-appearance", label: "Appearance" },
  { id: "settings-diagnostics", label: "Help & diagnostics" },
  { id: "settings-reset", label: "Reset" },
];

/** One titled toggle row — the standard switch used across settings.
 *  The description is the Slot (some descriptions carry links/buttons). */
const SettingToggle = component$<{
  title: string;
  checked: Signal<boolean>;
  onToggle$: QRL<() => void>;
  /** For the UI tests: lands on the switch as data-testid. */
  testId?: string;
}>((p) => {
  const { theme } = useContext(ThemeContext);
  return (
    <div class="flex items-center justify-between gap-4">
      <div>
        <h3 class="text-lg font-semibold text-[var(--text-primary)]">{p.title}</h3>
        <p class="text-sm text-[var(--text-secondary)] mt-1">
          <Slot />
        </p>
      </div>
      <LiquidMetalBorder
        borderRadius="9999px"
        theme={theme.value}
        style={{
          display: "inline-flex",
          alignItems: "center",
          justifyContent: "center",
          verticalAlign: "middle",
          lineHeight: "0",
        }}
      >
        <button
          onClick$={p.onToggle$}
          data-testid={p.testId}
          aria-pressed={p.checked.value}
          class="gradient-border-target relative inline-flex h-6 w-11 items-center rounded-full transition-colors"
          style={{
            backgroundColor: p.checked.value
              ? "var(--highlight-solid)" : "var(--border-field)",
            margin: "0",
            padding: "0",
            border: "none",
            verticalAlign: "middle",
          }}
          role="switch"
          aria-checked={p.checked.value}
        >
          <span
            class={`inline-block h-4 w-4 transform rounded-full shadow-md transition-transform ${
              p.checked.value ? "translate-x-6 bg-white" : "translate-x-1 bg-white"
            }`}
          />
        </button>
      </LiquidMetalBorder>
    </div>
  );
});

export default component$(() => {
  const nav = useNavigate();
  // Where the person came from (Add-ons > Components -> Engines, etc.): one
  // back link at the top, cleared once used. The sender sets sessionStorage;
  // query params do not survive the static adapter in Tauri.
  const cameFrom = useSignal<{ label: string; href: string; at?: string } | null>(null);
  const goBack = $(async () => {
    const href = cameFrom.value?.href;
    try { sessionStorage.removeItem("settings-from"); } catch { /* fine */ }
    cameFrom.value = null;
    if (href) await nav(href);
  });
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    try {
      const raw = sessionStorage.getItem("settings-from");
      if (raw) cameFrom.value = JSON.parse(raw);
    } catch { /* no back link */ }
    // Land on the section a link asked for (/settings#settings-components):
    // the page renders long, so scroll once everything has laid out. The
    // static adapter keeps the hash but nothing scrolled to it before.
    const h = window.location.hash.slice(1);
    if (h) setTimeout(() => document.getElementById(h)?.scrollIntoView({ block: "start" }), 80);
  });
  const headerWs = useHeaderWorkspace();

  const showModelWidget = useSignal(false);
  const { themeChoice } = useContext(ThemeContext);
  /** The highlight picked, for the mark on its sample. */
  const highlight = useSignal<HighlightId>("ocean");
  const showChatModelChip = useSignal(true);
  const showChatCarryChip = useSignal(true);
  const showContinueLast = useSignal(true);
  const showHelpTips = useSignal(true);
  const allowAttachmentsOnline = useSignal(false);
  // Agent: the permission default for new projects - ask unless set.
  const agentPermMode = useSignal<AgentPermissionMode>("ask");
  const checkUpdates = useSignal(true);
  // A newer release the app has seen whose download waits for the computer.
  const updateWaiting = useSignal<WaitingUpdate | null>(null);
  // A newer version that is out while automatic updates are off.
  const updateOutWhileOff = useSignal<string | null>(null);
  const updateAsked = useSignal(false);
  // Background work only when the computer is idle (src-tauri/src/machine.rs);
  // on unless the person turned it off.
  const backgroundOnlyIdle = useSignal(true);
  // What waits for a quiet computer right now (machine.rs), named under the
  // switch: the tray stays quiet about it.
  const waitingNow = useSignal("");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const look = async () => {
      try {
        const { machineStatus } = await import("../../utils/machine");
        const st = await machineStatus();
        waitingNow.value = (st?.held ?? []).map(([job]) => job).join(", ");
      } catch {
        waitingNow.value = "";
      }
    };
    void look();
    const timer = setInterval(() => void look(), 15_000);
    cleanup(() => clearInterval(timer));
  });
  // Health questions: which installed model answers them (always offline).
  const medicalModel = useSignal<string>("");
  const installedChatModels = useSignal<string[]>([]);
  const onlineModelIds = useSignal<{ id: string; name: string }[]>([]);
  const medicalOnlineAlwaysSig = useSignal(false);
  const medicalPickerOpen = useSignal(false);
  const groundDocumentsAuto = useSignal(false);
  const smartModeDetection = useSignal(true);
  // The rail's view per surface (utils/agentView.ts) - the same setting the
  // Simple | Detailed control on a rail changes. Only shown when the Build
  // agent is actually installed.
  const agentDetailedProjects = useSignal(true);
  const agentNotify = useSignal(true);
  const buildInstalled = useSignal(false);
  // "Run in your terminal" behavior: default = pre-filled, Enter to run.
  const terminalRunImmediately = useSignal(false);
  const currentModel = useSignal<string | null>(null);
  // On = memory keeps what is settled and tidies by itself. The switch is
  // the one the Memory page's tidying line turns: one row, for all the
  // person's devices.
  const memoryLearning = useSignal(true);
  // Further memory controls on the screens: off unless turned on here.
  const memoryMore = useSignal(false);
  // Replies on this computer look in memory (this computer only).
  const memoryInReplies = useSignal(true);
  // The one online dial ("How much goes online"); frontier-first by default.
  const routingShare = useSignal<"frontier" | "balanced" | "local">("frontier");
  const shareRecent = useSignal<{ online: number; total: number } | null>(null);
  const routingLean = useSignal<"speed" | "balanced" | "quality">("balanced");
  // Per-slot online model overrides ("" = the router's recommended default).
  const onlineAgent = useSignal("");
  const onlinePlanning = useSignal("");
  // Project cost levers (router reads the store mirror at session start).
  const projectDeviceSubagents = useSignal(true);
  const projectThrifty = useSignal(false);
  const projectServerPref = useSignal("auto");
  const routingExplainerOpen = useSignal(false);
  const routingDecisions = useSignal<{ at_ms: number; model: string; reason: string; think?: boolean | null; adjusted?: boolean }[]>([]);
  const feedbackReset = useSignal(false);
  /** Installed models as routing sees them (fit grade, split, measured
   *  speed, load time, runtime context, agent-ready) + registry caps. */
  const routingOverview = useSignal<
    {
      name: string;
      fit: "green" | "split" | "yellow" | "red";
      moe_cpu_layers?: number | null;
      n_layers?: number;
      measured_tps?: number | null;
      load_secs?: number | null;
      context_runtime: number;
      agent_template_ok: boolean;
      caps?: { overall: number; coding: number; reasoning: number; math: number; agent: number; known: boolean };
    }[]
  >([]);
  const onlineFresh = useSignal("");
  const onlineEveryday = useSignal("");
  const onlineHard = useSignal("");
  const onlineModels = useSignal<{ id: string; display_name: string }[]>([]);
  // The router's recommended id per slot (Rust DEFAULT_*), named through the
  // online list - the labels can never drift from the defaults.
  const routingDefaults = useSignal<Record<string, string>>({});
  // The recommended names follow the list of models automatic routing may use.
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(({ cleanup }) => {
    const refresh = async () => {
      const { invoke } = await import("@tauri-apps/api/core");
      routingDefaults.value = await invoke<Record<string, string>>("routing_defaults").catch(() => routingDefaults.value);
    };
    window.addEventListener(AUTO_ROUTING_CHANGED, refresh);
    cleanup(() => window.removeEventListener(AUTO_ROUTING_CHANGED, refresh));
  });
  const recName = (slot: string): string => {
    const id = routingDefaults.value[slot];
    if (!id) return "recommended";
    return (
      onlineModels.value.find((m) => m.id === id || m.id === id.replace("online:", ""))?.display_name ??
      id.replace("online:", "")
    );
  };
  // Tool-capable subset for the Agent slot (a tools-blind pick would mean
  // broken folder sessions - the picker only offers models that can drive).
  const onlineAgentModels = useSignal<{ id: string; display_name: string }[]>([]);
  // May online routing options be OFFERED? (signed in + plan; starts true so
  // a slow check never hides controls from a paying user.)
  const onlineEntitled = useSignal(true);
  // The running build's version (tauri.conf.json, which CI enforces equals
  // the release tag). package.json is only the pre-hydration fallback.
  const appVersion = useSignal(packageJson.version);

  // Initialise from localStorage
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    // Init
    highlight.value = storedHighlight();
    const savedWidget = localStorage.getItem("showModelWidget");
    showModelWidget.value =
      savedWidget === null ? false : savedWidget === "true";
    // Default ON - only an explicit "false" hides the chip.
    showChatModelChip.value =
      localStorage.getItem("showChatModelChip") !== "false";
    showChatCarryChip.value =
      localStorage.getItem("showChatCarryChip") !== "false";
    showContinueLast.value =
      localStorage.getItem("showContinueLast") !== "false";
    showHelpTips.value = helpTipsEnabled();
    allowAttachmentsOnline.value =
      localStorage.getItem("allowAttachmentsOnline") === "true";
    agentPermMode.value = defaultPermissionMode();
    updateStatus()
      .then((st) => {
        checkUpdates.value = st.auto;
        updateWaiting.value = st.waiting ?? null;
        updateOutWhileOff.value = st.out_while_off ?? null;
      })
      .catch(() => {});
    import("@tauri-apps/api/event")
      .then(({ listen }) =>
        listen<WaitingUpdate | null>("update-waiting", (e) => {
          updateWaiting.value = e.payload ?? null;
          if (!e.payload) updateAsked.value = false;
        }),
      )
      .catch(() => {});
    import("@tauri-apps/plugin-store")
      .then(({ load }) => load("settings.json"))
      .then((store) => store.get<boolean>("backgroundOnlyWhenIdle"))
      .then((v) => (backgroundOnlyIdle.value = v !== false))
      .catch(() => {});
    (async () => {
      try {
        installedChatModels.value = (await modelManager.listModels()).map((m) => m.name);
        medicalModel.value = (await ensureMedicalModel()) ?? "";
        medicalOnlineAlwaysSig.value = medicalOnlineAlways();
      } catch {
        /* models list not reachable = leave the picker empty */
      }
      try {
        const { invoke } = await import("@tauri-apps/api/core");
        const online = await invoke<{ id: string; display_name?: string }[]>("list_online_models");
        onlineModelIds.value = online.map((m) => ({ id: m.id, name: m.display_name ?? m.id.replace(/^online:/, "") }));
      } catch {
        /* offline / signed out = no online options */
      }
    })();
    groundDocumentsAuto.value =
      localStorage.getItem("groundDocumentsAuto") === "true";
    smartModeDetection.value =
      localStorage.getItem("smartModeDetection") !== "false"; // default ON
    agentDetailedProjects.value = getAgentView("project") === "detailed";
    agentNotify.value = localStorage.getItem("agent-notify") !== "off";
    terminalRunImmediately.value =
      localStorage.getItem("terminal-run-immediately") === "true";
    // Async: reveal the Build settings once the agent binary is confirmed.
    Promise.all([
      import("@tauri-apps/api/core"),
      import("../../hooks/useAgentSession"),
    ])
      .then(([{ invoke }, { resolveBinaryPath }]) =>
        invoke<boolean>("path_is_file", { path: resolveBinaryPath() }),
      )
      .then((present) => (buildInstalled.value = present))
      .catch(() => (buildInstalled.value = false));
    memoryMore.value = moreMemoryControls();
    import("@tauri-apps/api/core")
      .then(({ invoke }) => invoke<{ state: string }>("memory_tidy_status"))
      .then((t) => (memoryLearning.value = t.state !== "off"))
      .catch(() => { /* not signed in or still starting: the switch shows on */ });
    import("../../utils/memoryKeep")
      .then(({ memoryInReplies: read }) => read())
      .then((on) => (memoryInReplies.value = on))
      .catch(() => { /* still starting: the switch shows on */ });
    loadedModelNow().then((m) => { currentModel.value = m; });
    const savedShare = localStorage.getItem("routingOnlineShare");
    if (savedShare === "balanced" || savedShare === "local") {
      routingShare.value = savedShare;
    }
    import("@tauri-apps/api/core")
      .then(({ invoke }) => invoke<{ online: number; total: number }>("routing_online_share_recent"))
      .then((r) => (shareRecent.value = r))
      .catch(() => {});
    const savedLean = localStorage.getItem("routingOfflineLean");
    if (savedLean === "speed" || savedLean === "quality") {
      routingLean.value = savedLean;
    }
    onlineFresh.value = localStorage.getItem("routingOnlineFresh") || "";
    onlineAgent.value = localStorage.getItem("routingOnlineAgent") || "";
    projectDeviceSubagents.value =
      localStorage.getItem("routingProjectDeviceSubagents") !== "0";
    projectThrifty.value = localStorage.getItem("routingProjectThrifty") === "1";
    projectServerPref.value = localStorage.getItem("projectServerPref") || "auto";
    onlinePlanning.value = localStorage.getItem("routingOnlinePlanning") || "";
    import("@tauri-apps/api/core")
      .then(({ invoke }) =>
        invoke<{ at_ms: number; model: string; reason: string }[]>(
          "recent_routing_decisions",
        ),
      )
      .then((d) => (routingDecisions.value = d))
      .catch(() => {});
    // The routing overview: fit + measurements from assess, caps from the registry.
    import("@tauri-apps/api/core")
      .then(async ({ invoke }) => {
        const fits = await invoke<typeof routingOverview.value>("assess_model_fit");
        const caps = await invoke<
          { name: string; overall: number; coding: number; reasoning: number; math: number; agent: number; known: boolean }[]
        >("model_caps_for", { names: fits.map((f) => f.name) }).catch(() => []);
        const byName = new Map(caps.map((c) => [c.name, c]));
        routingOverview.value = fits.map((f) => ({ ...f, caps: byName.get(f.name) }));
      })
      .catch(() => {});
    onlineEveryday.value = localStorage.getItem("routingOnlineEveryday") || "";
    onlineHard.value = localStorage.getItem("routingOnlineHard") || "";

    import("@tauri-apps/api/app")
      .then(({ getVersion }) => getVersion())
      .then((v) => { appVersion.value = v; })
      .catch(() => { /* keep package.json fallback */ });

    // Re-run when a plan activates (entitlementChanged) so the routing
    // section unlocks in place instead of on the next visit.
    const loadEntitlement = () => import("../../utils/entitlement")
      .then(({ getOnlineEntitlement }) => getOnlineEntitlement())
      .then(async (e) => {
        onlineEntitled.value = e.entitled;
        if (e.entitled) {
          // Populate the per-slot model pickers from the live catalog.
          const { invoke } = await import("@tauri-apps/api/core");
          const models =
            await invoke<{ id: string; display_name: string }[]>("list_online_models");
          onlineModels.value = models.map(({ id, display_name }) => ({ id, display_name }));
          routingDefaults.value = await invoke<Record<string, string>>("routing_defaults").catch(() => ({}));
          Promise.all(
            onlineModels.value.map(async (m) => {
              const { invoke } = await import("@tauri-apps/api/core");
              return {
                m,
                cap: await invoke<number>("agent_capability", { model: m.id }).catch(() => 0),
              };
            }),
          ).then((scored) => {
            onlineAgentModels.value = scored.filter((x) => x.cap >= 6).map((x) => x.m);
          });
        }
      })
      .catch(() => { /* keep fail-open default */ });
    loadEntitlement();
    // getOnlineEntitlement records the state it saw, so this cannot loop:
    // a repeat read of the same state dispatches nothing.
    const onEntitlement = () => { loadEntitlement(); };
    window.addEventListener("entitlementChanged", onEntitlement);

    const handleStorageChange = () => {
      loadedModelNow().then((m) => { currentModel.value = m; });
    };

    window.addEventListener("storage", handleStorageChange);
    window.addEventListener("focus", handleStorageChange);

    return () => {
      window.removeEventListener("entitlementChanged", onEntitlement);
      window.removeEventListener("storage", handleStorageChange);
      window.removeEventListener("focus", handleStorageChange);
    };
  });

  const toggleModelWidget = $(() => {
    showModelWidget.value = !showModelWidget.value;
    localStorage.setItem(
      "showModelWidget",
      showModelWidget.value.toString()
    );
    // Dispatch custom event so ChatPage can react immediately
    window.dispatchEvent(
      new CustomEvent("settingsChanged", {
        detail: { showModelWidget: showModelWidget.value },
      })
    );
  });

  const toggleChatModelChip = $(() => {
    showChatModelChip.value = !showChatModelChip.value;
    localStorage.setItem(
      "showChatModelChip",
      showChatModelChip.value.toString()
    );
    window.dispatchEvent(
      new CustomEvent("settingsChanged", {
        detail: { showChatModelChip: showChatModelChip.value },
      })
    );
  });

  const toggleChatCarryChip = $(() => {
    showChatCarryChip.value = !showChatCarryChip.value;
    localStorage.setItem("showChatCarryChip", showChatCarryChip.value.toString());
    window.dispatchEvent(
      new CustomEvent("settingsChanged", {
        detail: { showChatCarryChip: showChatCarryChip.value },
      })
    );
  });

  const toggleContinueLast = $(() => {
    showContinueLast.value = !showContinueLast.value;
    localStorage.setItem("showContinueLast", showContinueLast.value.toString());
    window.dispatchEvent(
      new CustomEvent("settingsChanged", {
        detail: { showContinueLast: showContinueLast.value },
      })
    );
  });

  const toggleHelpTips = $(() => {
    showHelpTips.value = !showHelpTips.value;
    setHelpTipsEnabled(showHelpTips.value);
  });

  const toggleBackgroundOnlyIdle = $(async () => {
    backgroundOnlyIdle.value = !backgroundOnlyIdle.value;
    try {
      const { load } = await import("@tauri-apps/plugin-store");
      const store = await load("settings.json");
      await store.set("backgroundOnlyWhenIdle", backgroundOnlyIdle.value);
      await store.save();
    } catch {
      /* fresh profile: the default stands */
    }
  });
  const toggleCheckUpdates = $(async () => {
    checkUpdates.value = !checkUpdates.value;
    try {
      const st = await setAutoUpdates(checkUpdates.value);
      checkUpdates.value = st.auto;
      updateOutWhileOff.value = st.out_while_off ?? null;
    } catch {
      /* the updater is not in this build */
    }
  });
  const setAgentPermMode = $((mode: AgentPermissionMode) => {
    agentPermMode.value = mode;
    setDefaultPermissionMode(mode);
    // Retry once if the write was swallowed (a lost click here once cost a
    // whole session of unexpected asks).
    if (defaultPermissionMode() !== mode) setDefaultPermissionMode(mode);
  });

  const toggleAttachmentsOnline = $(async () => {
    allowAttachmentsOnline.value = !allowAttachmentsOnline.value;
    localStorage.setItem(
      "allowAttachmentsOnline",
      allowAttachmentsOnline.value.toString()
    );
    // Mirror into the store the Rust router reads, so agent turns (routed
    // in the inference server) honor the same answer as direct chats.
    try {
      const { Store } = await import("@tauri-apps/plugin-store");
      const store = await Store.load("settings.json");
      await store.set("allowAttachmentsOnline", allowAttachmentsOnline.value);
      await store.save();
    } catch { /* store mirror is best-effort */ }
  });

  const toggleMemoryMore = $(() => {
    memoryMore.value = !memoryMore.value;
    setMoreMemoryControls(memoryMore.value);
  });

  const toggleMemoryLearning = $(async () => {
    const on = !memoryLearning.value;
    memoryLearning.value = on;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke("memory_tidy_set", { off: !on });
      window.dispatchEvent(new CustomEvent("yoai-memory-changed"));
    } catch {
      memoryLearning.value = !on;
    }
  });

  const toggleMemoryInReplies = $(async () => {
    const on = !memoryInReplies.value;
    memoryInReplies.value = on;
    try {
      const { setMemoryInReplies } = await import("../../utils/memoryKeep");
      await setMemoryInReplies(on);
    } catch {
      memoryInReplies.value = !on;
    }
  });

  const toggleSmartMode = $(() => {
    smartModeDetection.value = !smartModeDetection.value;
    localStorage.setItem("smartModeDetection", smartModeDetection.value.toString());
  });

  const toggleTerminalImmediate = $(() => {
    terminalRunImmediately.value = !terminalRunImmediately.value;
    localStorage.setItem(
      "terminal-run-immediately",
      terminalRunImmediately.value.toString(),
    );
  });

  const toggleAgentDetailedProjects = $(() => {
    agentDetailedProjects.value = !agentDetailedProjects.value;
    setAgentView("project", agentDetailedProjects.value ? "detailed" : "simple");
  });
  const toggleAgentNotify = $(() => {
    agentNotify.value = !agentNotify.value;
    localStorage.setItem("agent-notify", agentNotify.value ? "on" : "off");
  });
  const toggleGroundDocuments = $(() => {
    groundDocumentsAuto.value = !groundDocumentsAuto.value;
    localStorage.setItem(
      "groundDocumentsAuto",
      groundDocumentsAuto.value.toString()
    );
  });

  const resetTips = $(() => {
    resetHelpDismissals();
    showHelpTips.value = true;
    setHelpTipsEnabled(true);
  });

  const setShare = $((value: "frontier" | "balanced" | "local") => {
    routingShare.value = value;
    localStorage.setItem("routingOnlineShare", value);
    // Mirror to the tauri store: the inference server and agent bridge
    // route under the same dial.
    import("@tauri-apps/plugin-store").then(async ({ Store }) => {
      try {
        const store = await Store.load("settings.json");
        await store.set("routingOnlineShare", value);
        await store.save();
      } catch (e) {
        console.warn("[Settings] dial mirror failed:", e);
      }
    });
  });

  const setLean = $((value: "speed" | "balanced" | "quality") => {
    routingLean.value = value;
    localStorage.setItem("routingOfflineLean", value);
    // Mirror to the tauri store so the inference server and agent bridge
    // (which never see this storage) follow the same choice.
    import("@tauri-apps/plugin-store").then(async ({ Store }) => {
      try {
        const store = await Store.load("settings.json");
        await store.set("routingOfflineLean", value);
        await store.save();
      } catch (e) {
        console.warn("[Settings] lean mirror failed:", e);
      }
    });
  });

  // Factory reset — wipe local AIs/conversations/memory and restore defaults.
  const resetModalOpen = useSignal(false);
  const resetting = useSignal(false);

  // Help & diagnostics
  /** What this OS calls its crash evidence, for the section description. */
  const crashRecordsName = useSignal("your system's crash records for this app");
  // eslint-disable-next-line qwik/no-use-visible-task
  useVisibleTask$(() => {
    const ua = navigator.userAgent;
    crashRecordsName.value = ua.includes("Windows")
      ? "Windows' crash records for this app"
      : ua.includes("Mac")
        ? "macOS's crash reports for this app"
        : "your system's crash journal entries for this app";
  });
  const diagBusy = useSignal(false);
  const diagSavedPath = useSignal("");
  const diagError = useSignal("");
  const diagCopied = useSignal(false);

  // Clipboard variant: no file to find and attach - paste straight into an
  // email or chat. Copying happens on the Rust side (same report builder).
  const copyDiagnostics = $(async () => {
    diagError.value = "";
    diagCopied.value = false;
    diagBusy.value = true;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      await invoke<number>("copy_diagnostics");
      diagCopied.value = true;
    } catch (e) {
      diagError.value = String(e);
    } finally {
      diagBusy.value = false;
    }
  });

  const saveDiagnostics = $(async () => {
    diagError.value = "";
    try {
      const [{ save }, { invoke }] = await Promise.all([
        import("@tauri-apps/plugin-dialog"),
        import("@tauri-apps/api/core"),
      ]);
      const date = new Date().toISOString().slice(0, 10);
      const path = await save({
        defaultPath: `your-own-ai-diagnostics-${date}.txt`,
        filters: [{ name: "Text file", extensions: ["txt"] }],
      });
      if (!path) return;
      diagBusy.value = true;
      diagSavedPath.value = await invoke<string>("export_diagnostics", { path });
    } catch (e) {
      diagError.value = String(e);
    } finally {
      diagBusy.value = false;
    }
  });

  const revealDiagnostics = $(async () => {
    try {
      const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
      await revealItemInDir(diagSavedPath.value);
    } catch {
      // Reveal is a convenience; the saved-path text remains the fallback.
    }
  });

  const censusBusy = useSignal(false);
  const censusResult = useSignal("");
  const censusError = useSignal("");
  const censusWouldDisable = useSignal(0);
  const tidyModalOpen = useSignal(false);
  const tidyBusy = useSignal(false);
  const tidyResult = useSignal("");
  /** Read-only census of the records cells behind your AIs - counts every
   *  cell's on-disk history and writes cell-lineage-report.json for
   *  review. Changes nothing. */
  const runCellCensus = $(async () => {
    censusError.value = "";
    censusResult.value = "";
    censusBusy.value = true;
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const r = await invoke<{ summary: Record<string, number>; path: string }>(
        "cell_lineage_report"
      );
      const sm = r.summary as Record<string, number>;
      censusResult.value = `${sm.total_cells} cells for ${sm.live_ais} AIs - ${sm.live} live, ${sm.stranded_data} holding older history, ${(sm.empty_link_verified ?? 0) + (sm.empty_orphan_verified ?? 0)} verified empty, ${sm.unverified} unverified, ${sm.disabled} already quiet. Full report: ${r.path}`;
      censusWouldDisable.value = sm.would_disable ?? 0;
    } catch (e) {
      censusError.value = String(e);
    } finally {
      censusBusy.value = false;
    }
  });

  /** Tidy v2: turn off exactly the cells a FRESH census verifies as empty.
   *  disable only - reversible, nothing deleted; a cell is re-enabled
   *  automatically if its id is ever needed again. */
  const runTidy = $(async () => {
    tidyModalOpen.value = false;
    tidyBusy.value = true;
    tidyResult.value = "";
    censusError.value = "";
    try {
      const { invoke } = await import("@tauri-apps/api/core");
      const r = await invoke<{ planned: number; disabled: number; errors: string[] }>("cell_tidy");
      tidyResult.value = `${r.disabled} of ${r.planned} empty cells turned off${r.errors.length ? ` - ${r.errors.length} errors (see cell-tidy-log.json)` : ", no errors"}.`;
      await runCellCensus();
    } catch (e) {
      censusError.value = String(e);
    } finally {
      tidyBusy.value = false;
    }
  });
  // Truth matrix (every build): every downloaded model, claim vs reality,
  // on THIS machine - fit grades, chat format, sampling, tune arms. One
  // report file out; progress streams line by line.
  const matrixBusy = useSignal(false);
  const matrixLines = useSignal<string[]>([]);
  const matrixPath = useSignal("");
  const matrixError = useSignal("");
  const runMatrix = $(async (legs?: string[]) => {
    matrixError.value = "";
    matrixPath.value = "";
    matrixLines.value = [];
    matrixBusy.value = true;
    let unlisten: (() => void) | undefined;
    try {
      const [{ invoke }, { listen }] = await Promise.all([
        import("@tauri-apps/api/core"),
        import("@tauri-apps/api/event"),
      ]);
      unlisten = await listen<string>("matrix-progress", (e) => {
        matrixLines.value = [...matrixLines.value.slice(-199), e.payload];
      });
      const now = new Date();
      const stamp = `${now.toISOString().slice(0, 10)}-${String(now.getHours()).padStart(2, "0")}${String(now.getMinutes()).padStart(2, "0")}`;
      matrixPath.value = await invoke<string>("matrix_run", legs?.length ? { stamp, legs } : { stamp });
    } catch (e) {
      matrixError.value = String(e);
    } finally {
      unlisten?.();
      matrixBusy.value = false;
    }
  });
  const cancelMatrix = $(async () => {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("matrix_cancel").catch(() => {});
  });
  const revealMatrix = $(async () => {
    try {
      const { revealItemInDir } = await import("@tauri-apps/plugin-opener");
      await revealItemInDir(matrixPath.value);
    } catch {
      // Reveal is a convenience; the path text remains the fallback.
    }
  });

  const doReset = $(async () => {
    resetting.value = true;
    try {
      // Clear all UI preferences (theme, model choice, help tips, memory queue…).
      // The Flowsta account lives in a Rust-side store, not localStorage, so this
      // doesn't sign the user out.
      localStorage.clear();
      const { invoke } = await import("@tauri-apps/api/core");
      // Wipes local data and relaunches — this call doesn't return normally.
      await invoke("reset_to_defaults");
    } catch (e) {
      console.error("[Settings] reset failed:", e);
      resetting.value = false;
      resetModalOpen.value = false;
    }
  });

  const jumpTo = $((id: string) => {
    document.getElementById(id)?.scrollIntoView({ behavior: "smooth", block: "start" });
  });

  const handleNewQuestion = $(() => {
    nav("/chat");
  });

  const handleModelsClick = $(() => {
    nav("/setup");
  });

  return (
    <div class="min-h-screen flex flex-col bg-[var(--bg-main)]">
      {/* The header and the page's title stay at the top while the page scrolls under them. */}
      <div class="sticky top-0 z-30">
      <AppHeader
        handleNewQuestion$={handleNewQuestion}
        handleModelsClick$={handleModelsClick}
        currentModel={currentModel.value}
        folderPath={headerWs.folderPath.value}
        folderStatus={headerWs.folderStatus.value}
        permissionMode={headerWs.permissionMode.value}
        onCloseFolder$={headerWs.closeFolder$}
        buildInstalled={headerWs.buildInstalled.value}
        recentFolders={headerWs.recentFolders.value}
        onOpenFolder$={headerWs.openFolder$}
        onBrowseFolder$={headerWs.browseFolder$}
        onOpenConversations$={headerWs.openConversations$}
        showModelWidget={showModelWidget.value && currentModel.value !== null}
      />
        {/* Page title, kept in view with the header */}
        <div class="bg-[var(--bg-main)]">
          <div class="max-w-5xl mx-auto px-4 pt-4">
            <div class="flex items-center gap-3 border-b border-[var(--border-subtle)] pb-2">
              <BackButton />
              <h1 class="text-2xl font-bold text-[var(--text-primary)] font-varela">
                Settings
              </h1>
            </div>
          </div>
        </div>
      </div>

      {/* No overflow wrapper here: the page root is min-h-screen, so the
          WINDOW is what scrolls - an overflow-y-auto div that never
          actually scrolls becomes the scrollport the sticky nav binds to,
          and the nav never moves. Body scrolling lets it stick. */}
      <div class="flex-1">
        <div class="max-w-5xl mx-auto px-4 pt-6 pb-8">
          <div class="flex gap-6 items-start">
            {/* Section index — jump nav, sticky beside the sections. */}
            <nav class="hidden md:flex flex-col gap-0.5 w-44 flex-shrink-0 sticky top-[9.5rem]">
              {SECTIONS.map((s) => (
                <button
                  key={s.id}
                  onClick$={() => jumpTo(s.id)}
                  class="text-left text-sm px-3 py-1.5 rounded-lg text-[var(--text-secondary)] hover:text-[var(--text-primary)] hover:bg-[var(--bg-card)] transition-colors"
                >
                  {s.label}
                </button>
              ))}
            </nav>

            {/* Settings sections — identity & protection, then how your AI
                behaves, then capability infrastructure, then app chrome. */}
            <div class="flex-1 min-w-0 space-y-6">
              {/* Your Flowsta Account — first: what connecting gets you. */}
              <div id="settings-account" class="scroll-mt-[9.5rem]">
                <FlowstaAccount section="account" />
              </div>

              {/* Backups & recovery — the payoff, right below the relationship. */}
              <div id="settings-backups" class="scroll-mt-[9.5rem]">
                <FlowstaAccount section="backups" />
              </div>

              {/* Devices - who this identity's computers are, who is there now. */}
              <DevicesSettings />

              {/* AI behavior */}
              <section
                id="settings-behavior"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-4">
                  AI behavior
                </h2>
                <div class="space-y-4">
                  <SettingToggle
                    title="Smart mode detection"
                    checked={smartModeDetection}
                    onToggle$={toggleSmartMode}
                  >
                    When on, your AI notices when you ask for a report or for code
                    and switches automatically — no need to pick it from the sparkle
                    menu. It runs a quick check on your own model only when a message
                    looks like a request, so normal chat stays instant. Turn off for
                    fully manual control.
                  </SettingToggle>
                  <SettingToggle
                    title="Verify answers against documents"
                    checked={groundDocumentsAuto}
                    onToggle$={toggleGroundDocuments}
                  >
                    When on, after every answer about an attached document your AI
                    checks each claim against the source and links the exact
                    supporting quote. It's thorough but adds a local pass that can
                    take a while. When off, you'll get a "Verify sources" button on
                    document answers to run it on demand.
                  </SettingToggle>
                  <SettingToggle
                    title="Run commands immediately"
                    checked={terminalRunImmediately}
                    onToggle$={toggleTerminalImmediate}
                  >
                    "Run in your terminal" on a suggested command normally
                    types it onto your prompt, ready to edit and run with
                    Enter - the final look stays with you. Turn this on to
                    execute the moment you click instead.
                  </SettingToggle>
                  {buildInstalled.value && (
                    <>
                      <SettingToggle
                        title="Detailed view in projects"
                        checked={agentDetailedProjects}
                        onToggle$={toggleAgentDetailedProjects}
                      >
                        Every step, thought and live log as it happens. Off, the
                        rail tells the story in Simple: steps of a kind fold into
                        one row and thoughts stay out of the way. The Simple |
                        Detailed control on any rail changes this too, and Ctrl+O
                        flips it.
                      </SettingToggle>
                      <SettingToggle
                        title="Tell me when a project finishes"
                        checked={agentNotify}
                        onToggle$={toggleAgentNotify}
                      >
                        A desktop notification when a project turn that ran
                        longer than half a minute ends while you are in another
                        window: the AI's name and what it did, never the reply.
                      </SettingToggle>
                    </>
                  )}
                </div>
              </section>

              {/* Memory - what your AIs remember. */}
              <section
                id="settings-memory"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-2">
                  Memory
                </h2>
                <p class="text-sm text-[var(--text-secondary)] mb-4">
                  What you keep with "Remember" is for all your AIs. With more
                  memory controls on, you can change who an item is for in
                  Memory.
                </p>

                <div class="space-y-5">
                  <div>
                    <SettingToggle
                      title="Keep and tidy by itself"
                      checked={memoryLearning}
                      onToggle$={toggleMemoryLearning}
                      testId="settings-memory-tidy"
                    >
                      Memory keeps what you settle in conversation and replaces
                      what is out of date, by itself, on all your devices. Turn
                      off and it keeps only what you save with Remember and
                      changes nothing by itself. What is already kept stays.
                    </SettingToggle>
                  </div>
                  <div>
                    <SettingToggle
                      title="Use memory in replies on this computer"
                      checked={memoryInReplies}
                      onToggle$={toggleMemoryInReplies}
                      testId="settings-memory-in-replies"
                    >
                      Before a reply, memory looks through your earlier
                      conversations for what bears on your question. On a
                      slower computer that makes each reply start later. Turn
                      off and replies here start sooner and do not look. Your
                      conversations are still kept, and your rules still go
                      with every reply. This switch is for this computer only,
                      so a faster one keeps using memory.
                    </SettingToggle>
                  </div>
                  <div>
                    <SettingToggle
                      title="Show more memory controls"
                      checked={memoryMore}
                      onToggle$={toggleMemoryMore}
                      testId="settings-memory-more"
                    >
                      Memory works the same either way. On, the Memory page
                      and replies also let you move what is kept, choose which
                      AIs can use it, see where it came from, leave a passage
                      out, and see how tidying is going.
                    </SettingToggle>
                  </div>

                  <p class="text-xs text-[var(--text-muted)]">
                    Remembering and recall use the small on-device memory model
                    - download or remove it under Components below. Everything
                    here stays on your device.
                  </p>
                </div>
              </section>

              {/* Routing — eagerness today; the planned routing knobs land here. */}
              <section
                id="settings-routing"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-2">
                  Routing
                </h2>
                <p class="text-sm text-[var(--text-secondary)] mb-5">
                  How the Auto modes pick a model for each question. Offline
                  routing chooses among the models on this computer; online
                  routing decides when a question goes to an online model, and
                  which one. AIs set to a specific model are never routed. You
                  don't need to change anything here.
                </p>

                {/* Offline routing: for everyone, both Auto modes. */}
                <h3 class="text-lg font-semibold text-[var(--text-primary)]">
                  Offline models
                </h3>
                <p class="text-sm text-[var(--text-secondary)] mt-1 mb-4">
                  The models on this computer, from the Offline Models page.
                  Both Auto modes - Offline Only and Online and Offline - pick
                  from them.
                </p>
                {/* Biases the fit-aware offline pick. */}
                <h4 class="text-base font-semibold text-[var(--text-primary)]">
                  Choosing a model
                </h4>
                <p class="text-sm text-[var(--text-secondary)] mt-1 mb-3">
                  What the pick leans toward among the models you've downloaded.
                </p>
                <div class="grid grid-cols-1 sm:grid-cols-3 gap-2 mb-2">
                  {[
                    { id: "speed", label: "Prefer fastest", hint: "Measured speed on this computer wins; until measured, a model that fits fully on your GPU" },
                    { id: "balanced", label: "Balanced", hint: "Best capability that still runs well" },
                    { id: "quality", label: "Prefer strongest", hint: "The most capable model, even if slower" },
                  ].map((opt) => (
                    <button
                      key={opt.id}
                      onClick$={() => setLean(opt.id as "speed" | "balanced" | "quality")}
                      class={`text-left rounded-xl p-3 border transition-colors ${
                        routingLean.value === opt.id
                          ? "bg-[var(--bg-button-primary)] text-[var(--text-button-primary)] border-[var(--border-subtle)]"
                          : "bg-[var(--bg-main)] text-[var(--text-primary)] border-[var(--border-subtle)] hover:opacity-90"
                      }`}
                      aria-pressed={routingLean.value === opt.id}
                    >
                      <div class="font-semibold text-sm">{opt.label}</div>
                      <div
                        class={`text-xs mt-1 ${
                          routingLean.value === opt.id ? "" : "text-[var(--text-secondary)]"
                        }`}
                      >
                        {opt.hint}
                      </div>
                    </button>
                  ))}
                </div>
                <p class="text-xs text-[var(--text-muted)] mb-5">
                  Tip: pausing a model on the Offline Models page also removes it
                  from the Auto pool.
                </p>

                {/* Health questions: always answered on the device; this
                    picks WHICH installed model answers them. Starts as the
                    first model downloaded; installing a medical specialist
                    asks once whether to switch (never a silent hijack). */}
                {installedChatModels.value.length > 0 && (
                  <>
                    <h4 class="text-base font-semibold text-[var(--text-primary)]">
                      Health questions
                    </h4>
                    <p class="text-sm text-[var(--text-secondary)] mt-1 mb-2">
                      Health questions stay on your device. This chooses which
                      model answers them - a medical model gives more grounded
                      health answers when you have one.
                      {onlineEntitled.value &&
                        " Choosing an online model is possible too: each health question then asks before anything leaves your device."}
                    </p>
                    <div class="relative inline-block mb-2">
                      <button
                        type="button"
                        onClick$={() => { medicalPickerOpen.value = !medicalPickerOpen.value; }}
                        class="flex items-center justify-between gap-2 min-w-[16rem] px-3 py-2 rounded-xl text-sm bg-[var(--bg-main)] text-[var(--text-primary)] border border-[var(--border-subtle)] hover:opacity-90 focus:outline-none"
                      >
                        <span class="truncate">
                          {medicalModel.value.startsWith("online:")
                            ? (onlineModelIds.value.find((m) => m.id === medicalModel.value)?.name ??
                              medicalModel.value.replace(/^online:/, "")) + " (online)"
                            : medicalModel.value.replace(/\.gguf$/i, "") +
                              (isMedicalSpecialist(medicalModel.value) ? " (medical)" : "")}
                        </span>
                        <LuChevronDown class="w-4 h-4 text-[var(--text-muted)] flex-shrink-0" />
                      </button>
                      {medicalPickerOpen.value && (
                        <>
                          <div class="fixed inset-0 z-40" onClick$={() => { medicalPickerOpen.value = false; }} />
                          <div class="absolute left-0 top-full mt-1 min-w-[16rem] max-h-64 overflow-y-auto z-50 rounded-lg bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] shadow-xl py-1">
                            <div class="px-3 pt-1.5 pb-1 text-[10px] font-semibold uppercase tracking-wider text-[var(--text-muted)]">
                              On your device
                            </div>
                            {installedChatModels.value.map((name) => (
                              <button
                                key={name}
                                type="button"
                                onClick$={async () => {
                                  medicalModel.value = name;
                                  medicalPickerOpen.value = false;
                                  await setMedicalModel(name);
                                }}
                                class={`block w-full text-left px-3 py-1.5 text-sm hover:bg-[var(--bg-card)] transition-colors ${
                                  medicalModel.value === name
                                    ? "text-[var(--text-primary)] font-medium"
                                    : "text-[var(--text-secondary)]"
                                }`}
                              >
                                {name.replace(/\.gguf$/i, "") + (isMedicalSpecialist(name) ? "  (medical)" : "")}
                              </button>
                            ))}
                            {onlineEntitled.value && onlineModelIds.value.length > 0 && (
                              <>
                                <div class="px-3 pt-2 pb-1 text-[10px] font-semibold uppercase tracking-wider text-[var(--text-muted)] border-t border-[var(--border-subtle)] mt-1">
                                  Online - asks before each question
                                </div>
                                {onlineModelIds.value.map((m) => (
                                  <button
                                    key={m.id}
                                    type="button"
                                    onClick$={async () => {
                                      medicalModel.value = m.id;
                                      medicalPickerOpen.value = false;
                                      await setMedicalModel(m.id);
                                    }}
                                    class={`block w-full text-left px-3 py-1.5 text-sm hover:bg-[var(--bg-card)] transition-colors ${
                                      medicalModel.value === m.id
                                        ? "text-[var(--text-primary)] font-medium"
                                        : "text-[var(--text-secondary)]"
                                    }`}
                                  >
                                    {m.name}
                                  </button>
                                ))}
                              </>
                            )}
                          </div>
                        </>
                      )}
                    </div>
                    {medicalModel.value.startsWith("online:") && (
                      <p class="text-xs text-[var(--text-muted)] mb-5">
                        {medicalOnlineAlwaysSig.value ? (
                          <>
                            Sending health questions online without asking
                            (you chose "always").{" "}
                            <button
                              class="underline"
                              onClick$={() => {
                                setMedicalOnlineAlways(false);
                                medicalOnlineAlwaysSig.value = false;
                              }}
                            >
                              Ask again each time
                            </button>
                          </>
                        ) : (
                          <>
                            Each health question shows a card before it goes
                            online - answer on your device stays one tap away.
                          </>
                        )}
                      </p>
                    )}
                    {!medicalModel.value.startsWith("online:") && <span class="block mb-3" />}
                  </>
                )}

                {buildInstalled.value && (
                  <>
                    <div class="mt-5">
                      <h4 class="text-base font-semibold text-[var(--text-primary)]">Project work and your server</h4>
                      <p class="text-xs text-[var(--text-secondary)] mt-1 mb-2">
                        With a server connected (Engines): let the stronger model win, keep project work
                        here, or send it to your server whenever it answers. Chat keeps the Auto rule.
                      </p>
                      <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
                        {[
                          { id: "auto", label: "Auto", hint: "The stronger model for the job wins" },
                          { id: "device", label: "This computer", hint: "Never the server" },
                          { id: "server", label: "Your server", hint: "Whenever it answers and its window fits the session" },
                        ].map((opt) => (
                          <button
                            key={opt.id}
                            type="button"
                            onClick$={async () => {
                              projectServerPref.value = opt.id;
                              localStorage.setItem("projectServerPref", opt.id);
                              try {
                                const { Store } = await import("@tauri-apps/plugin-store");
                                const store = await Store.load("settings.json");
                                await store.set("projectServerPref", opt.id);
                                await store.save();
                              } catch { /* store mirror is best-effort */ }
                            }}
                            class={`text-left rounded-xl p-3 border transition-colors ${
                              projectServerPref.value === opt.id
                                ? "bg-[var(--bg-button-primary)] text-[var(--text-button-primary)] border-[var(--border-subtle)]"
                                : "bg-[var(--bg-main)] text-[var(--text-primary)] border-[var(--border-subtle)] hover:opacity-90"
                            }`}
                            aria-pressed={projectServerPref.value === opt.id}
                          >
                            <div class="font-semibold text-sm">{opt.label}</div>
                            <div class={`text-xs mt-1 ${projectServerPref.value === opt.id ? "" : "text-[var(--text-secondary)]"}`}>
                              {opt.hint}
                            </div>
                          </button>
                        ))}
                      </div>
                    </div>
                  </>
                )}

                <div class="border-t border-[var(--border-subtle)] my-5" />

                {/* Online routing: only OFFERED with a plan - a door line
                    otherwise (settings already made keep working; billing is
                    enforced per request). */}
                <h3 class="text-lg font-semibold text-[var(--text-primary)]">
                  Online models
                </h3>
                {!onlineEntitled.value ? (
                  <p class="text-sm text-[var(--text-secondary)] mt-1">
                    With a plan, Auto - Online and Offline sends a question
                    online when an online model answers it better, and keeps
                    the rest on your device. Plans are an optional paid
                    service; everything offline stays free.{' '}
                    <a href="/online-models" class="text-[var(--text-link)] hover:underline">See online models</a>
                  </p>
                ) : (
                <>
                <p class="text-sm text-[var(--text-secondary)] mt-1">
                  Only for AIs set to "Auto - Online and Offline". Health
                  questions always stay on your device, and "Offline Only" AIs
                  never go online.
                </p>
                {/* The one online dial. */}
                <h4 class="text-base font-semibold text-[var(--text-primary)] mt-5">
                  How much goes online
                </h4>
                <p class="text-sm text-[var(--text-secondary)] mt-1 mb-3">
                  {shareRecent.value && shareRecent.value.total >= 5
                    ? `About ${Math.round((10 * shareRecent.value.online) / shareRecent.value.total)} in 10 of your recent questions went online.`
                    : "Where an ordinary question is answered. Questions that need the live web always go online; health questions never do."}
                </p>
                <div class="grid grid-cols-1 sm:grid-cols-3 gap-2 mb-5">
                  {[
                    { id: "frontier", label: "Online-first", hint: "Online unless a model here is better for the question" },
                    { id: "balanced", label: "Balanced", hint: "Your device answers when it is nearly as good" },
                    { id: "local", label: "Local-first", hint: "Online only for the live web; hard questions stay home" },
                  ].map((opt) => (
                    <button
                      key={opt.id}
                      onClick$={() => setShare(opt.id as "frontier" | "balanced" | "local")}
                      class={`text-left rounded-xl p-3 border transition-colors ${
                        routingShare.value === opt.id
                          ? "bg-[var(--bg-button-primary)] text-[var(--text-button-primary)] border-[var(--border-subtle)]"
                          : "bg-[var(--bg-main)] text-[var(--text-primary)] border-[var(--border-subtle)] hover:opacity-90"
                      }`}
                      aria-pressed={routingShare.value === opt.id}
                    >
                      <div class="font-semibold text-sm">{opt.label}</div>
                      <div
                        class={`text-xs mt-1 ${
                          routingShare.value === opt.id ? "" : "text-[var(--text-secondary)]"
                        }`}
                      >
                        {opt.hint}
                      </div>
                    </button>
                  ))}
                </div>

                <RoutingBreakdown />

                {/* Per-slot online model picks. Escalation itself has no
                    toggle: choosing online-offline mode IS the consent to go
                    online when it helps (auto:Offline is the never-online
                    choice). Recommended names must match the router's
                    DEFAULT_* ids in router.rs. */}
                <h4 class="text-base font-semibold text-[var(--text-primary)] mt-5">
                  Online models by job
                </h4>
                <p class="text-sm text-[var(--text-secondary)] mt-1 mb-1">
                  When a question goes online, these are the models that take
                  it. Recommended picks are chosen for each job; change them if
                  you'd rather use a different one. Your downloaded models are
                  set under Offline models above.
                </p>
                <OnlineModelPicker
                  label="Everyday questions"
                  hint="Frontier quality at the lowest price - most questions"
                  recommended={recName("everyday")}
                  storageKey="routingOnlineEveryday"
                  selected={onlineEveryday}
                  models={onlineModels}
                />
                <OnlineModelPicker
                  label="Hard questions"
                  hint="Deep reasoning, tricky code, complex math"
                  recommended={
                    recName("hard_code") === recName("hard_general")
                      ? recName("hard_code")
                      : `${recName("hard_code")} for technical, ${recName("hard_general")} otherwise`
                  }
                  storageKey="routingOnlineHard"
                  selected={onlineHard}
                  models={onlineModels}
                />
                <OnlineModelPicker
                  label="Needs current information"
                  hint="Searches the live web and cites sources"
                  recommended={recName("fresh")}
                  storageKey="routingOnlineFresh"
                  selected={onlineFresh}
                  models={onlineModels}
                />
                <AutoRoutingModels />
                {/* Attachments: one control with one meaning - the standing
                    answer to "may my documents and images go to online
                    models?". Off (default): the router keeps attachment turns
                    on your device, and picking an online model by hand asks
                    first. On: the router may route them online when that is
                    better, with no per-turn ask. */}
                <div class="mt-5 mb-5">
                  <SettingToggle
                    title="Send attachments to online models"
                    checked={allowAttachmentsOnline}
                    onToggle$={toggleAttachmentsOnline}
                  >
                    Off: a question with an image or document attached stays on
                    your device, even for an "Auto - Online and Offline" AI, and
                    choosing an online model yourself asks before anything
                    leaves. On: online models may be used for attachments when
                    they'd do a better job, without asking each time. Offline
                    AIs never send anything anywhere.
                  </SettingToggle>
                </div>

                {buildInstalled.value && (
                  <>
                    <div class="border-t border-[var(--border-subtle)] my-5" />
                    <h4 class="text-base font-semibold text-[var(--text-primary)]">
                      Project work online
                    </h4>
                    <p class="text-sm text-[var(--text-secondary)] mt-1 mb-3">
                      Only models that can drive tools are used, and a session
                      never changes model midway. Online, these take it; a
                      helper that searches the project runs on this computer
                      when a capable model fits (below).
                    </p>
                    <OnlineModelPicker
                      label="Agent work on projects"
                      hint="The agent, and the helpers it hands file changes, builds and tests to - only models that can drive tools are listed"
                      recommended={recName("agent")}
                      storageKey="routingOnlineAgent"
                      selected={onlineAgent}
                      models={onlineAgentModels}
                    />
                    <OnlineModelPicker
                      label="Planning"
                      hint="The helper that plans before changes: it reads the project and writes the plan, and changes nothing"
                      recommended={recName("plan")}
                      selected={onlinePlanning}
                      storageKey="routingOnlinePlanning"
                      models={onlineAgentModels}
                    />
                    {/* Cost levers - both mirrored to the Rust-readable
                        store; the router reads them at session start. */}
                    <label class="flex items-start gap-3 mt-4 cursor-pointer select-none">
                      <input
                        type="checkbox"
                        checked={projectDeviceSubagents.value}
                        onChange$={async (_, el) => {
                          projectDeviceSubagents.value = el.checked;
                          localStorage.setItem("routingProjectDeviceSubagents", el.checked ? "1" : "0");
                          try {
                            const { Store } = await import("@tauri-apps/plugin-store");
                            const store = await Store.load("settings.json");
                            await store.set("routingProjectDeviceSubagents", el.checked ? "1" : "0");
                            await store.save();
                          } catch { /* store mirror is best-effort */ }
                        }}
                        class="rounded mt-0.5"
                      />
                      <span>
                        <span class="block text-sm text-[var(--text-primary)]">
                          Do simple project side-work on this device
                        </span>
                        <span class="block text-xs text-[var(--text-muted)]">
                          Searching and reading fan-outs run on your device when a
                          capable model runs comfortably on your hardware - free
                          and private. Otherwise they use the session's online
                          model. Takes effect next project open.
                        </span>
                      </span>
                    </label>
                    <label class="flex items-start gap-3 mt-3 cursor-pointer select-none">
                      <input
                        type="checkbox"
                        checked={projectThrifty.value}
                        onChange$={async (_, el) => {
                          projectThrifty.value = el.checked;
                          localStorage.setItem("routingProjectThrifty", el.checked ? "1" : "0");
                          try {
                            const { Store } = await import("@tauri-apps/plugin-store");
                            const store = await Store.load("settings.json");
                            await store.set("routingProjectThrifty", el.checked ? "1" : "0");
                            await store.save();
                          } catch { /* store mirror is best-effort */ }
                        }}
                        class="rounded mt-0.5"
                      />
                      <span>
                        <span class="block text-sm text-[var(--text-primary)]">
                          Keep whole project sessions on this device when possible
                        </span>
                        <span class="block text-xs text-[var(--text-muted)]">
                          When a capable model fits your hardware, project
                          sessions stay fully on-device - slower, but free and
                          private. Otherwise they go online as usual.
                        </span>
                      </span>
                    </label>
                  </>
                )}
                </>
                )}

                <div class="border-t border-[var(--border-subtle)] my-5" />

                {/* How routing decides: the guide, what it has learned here,
                    and the data (collapsed). */}
                <h3 class="text-lg font-semibold text-[var(--text-primary)] mb-1">
                  How routing decides
                </h3>
                <p class="text-sm text-[var(--text-secondary)] mb-2">
                  Routing learns from what you do with answers - Redo on your
                  device, Try this answer online, regenerate - and nudges its
                  choices by at most a point, never for health questions.
                </p>
                <p class="text-xs text-[var(--text-muted)] mb-4">
                  {feedbackReset.value ? (
                    "What routing had learned on this computer has been reset."
                  ) : (
                    <button
                      type="button"
                      onClick$={async () => {
                        const { invoke } = await import("@tauri-apps/api/core");
                        await invoke("routing_feedback_reset").catch(() => {});
                        feedbackReset.value = true;
                      }}
                      class="underline underline-offset-2 bg-transparent border-none p-0 cursor-pointer text-[var(--text-muted)] hover:text-[var(--text-secondary)]"
                    >
                      Reset what routing has learned on this computer
                    </button>
                  )}
                </p>
                {/* The rules live in the public guide, not in a settings
                    dropdown: one link. The data - how routing sees your models
                    and its recent decisions - stays here, collapsed. */}
                <p class="text-sm text-[var(--text-secondary)] mb-4">
                  The rules - the modes, health questions, attachments - are
                  written up in the guide:{" "}
                  <button
                    type="button"
                    onClick$={async () => {
                      const { openUrl } = await import("@tauri-apps/plugin-opener");
                      await openUrl("https://docs.yourownai.net/routing/");
                    }}
                    class="underline underline-offset-2 text-[var(--text-primary)] bg-transparent border-none p-0 cursor-pointer"
                  >
                    docs.yourownai.net/routing
                  </button>
                </p>
                <div class="rounded-xl border border-[var(--border-subtle)] bg-[var(--bg-main)] mb-5">
                  <button
                    onClick$={() => (routingExplainerOpen.value = !routingExplainerOpen.value)}
                    class="flex w-full items-center justify-between px-4 py-3 text-left"
                  >
                    <span class="text-sm font-semibold text-[var(--text-primary)]">
                      Your models as routing sees them, and its recent decisions
                    </span>
                    <LuChevronDown
                      class={`w-4 h-4 text-[var(--text-muted)] transition-transform ${routingExplainerOpen.value ? "rotate-180" : ""}`}
                    />
                  </button>
                  {routingExplainerOpen.value && (
                    <div class="px-4 pb-4 text-sm text-[var(--text-secondary)] space-y-2">
                      {routingOverview.value.length > 0 && (
                        <div class="pt-2 border-t border-[var(--border-subtle)]">
                          <div class="text-xs font-semibold text-[var(--text-primary)] mb-1.5">
                            Your models, as routing sees them
                          </div>
                          <div class="overflow-x-auto">
                            <table class="w-full text-xs text-[var(--text-muted)]">
                              <thead>
                                <tr class="text-left text-[var(--text-secondary)]">
                                  <th class="pr-3 py-1 font-medium">Model</th>
                                  <th class="pr-3 py-1 font-medium">Runs</th>
                                  <th class="pr-3 py-1 font-medium">Speed</th>
                                  <th class="pr-3 py-1 font-medium">Loads in</th>
                                  <th class="pr-3 py-1 font-medium">Reads</th>
                                  <th class="pr-3 py-1 font-medium">Code · Reason · Math</th>
                                  <th class="py-1 font-medium">Projects</th>
                                </tr>
                              </thead>
                              <tbody>
                                {routingOverview.value.map((r) => (
                                  <tr key={r.name} class="border-t border-[var(--border-subtle)]">
                                    <td class="pr-3 py-1 text-[var(--text-secondary)] truncate max-w-[220px]" title={r.name}>
                                      {r.name.replace(/\.gguf$/i, "")}
                                    </td>
                                    <td class="pr-3 py-1 whitespace-nowrap">
                                      {r.fit === "green"
                                        ? "Full speed"
                                        : r.fit === "split"
                                          ? `GPU + RAM${r.moe_cpu_layers != null && r.n_layers ? ` (${r.moe_cpu_layers} of ${r.n_layers} in RAM)` : ""}`
                                          : r.fit === "yellow"
                                            ? "Slower"
                                            : "Too large"}
                                    </td>
                                    <td class="pr-3 py-1 whitespace-nowrap">
                                      {r.measured_tps ? `~${Math.round(r.measured_tps)} tok/s` : "-"}
                                    </td>
                                    <td class="pr-3 py-1 whitespace-nowrap">
                                      {r.load_secs ? `${r.load_secs < 10 ? r.load_secs.toFixed(1) : Math.round(r.load_secs)} s` : "-"}
                                    </td>
                                    <td class="pr-3 py-1 whitespace-nowrap">
                                      {r.context_runtime >= 1024 ? `${Math.round(r.context_runtime / 1024)}K` : "-"}
                                    </td>
                                    <td class="pr-3 py-1 whitespace-nowrap" title={r.caps?.known ? "From the capability registry (0-10)" : "Unknown family - middling defaults"}>
                                      {r.caps ? `${r.caps.coding} · ${r.caps.reasoning} · ${r.caps.math}${r.caps.known ? "" : " (est.)"}` : "-"}
                                    </td>
                                    <td class="py-1 whitespace-nowrap">
                                      {r.agent_template_ok && (r.caps?.agent ?? 0) >= 6 ? "Yes" : "-"}
                                    </td>
                                  </tr>
                                ))}
                              </tbody>
                            </table>
                          </div>
                          <p class="text-[11px] text-[var(--text-muted)] mt-1.5">
                            Speed and load time are measured on this computer from your own use; they fill in as you use each model.
                          </p>
                        </div>
                      )}
                      {routingDecisions.value.length > 0 && (
                        <div class="pt-2 border-t border-[var(--border-subtle)]">
                          <div class="text-xs font-semibold text-[var(--text-primary)] mb-1.5">
                            Recent decisions
                          </div>
                          <div class="space-y-1">
                            {routingDecisions.value.slice(0, 8).map((d, i) => (
                              <div key={i} class="text-xs text-[var(--text-muted)] truncate">
                                <span class="text-[var(--text-secondary)]">
                                  {d.model.replace("online:", "").replace(/\.gguf$/i, "")}
                                </span>
                                {" - "}
                                {d.reason}
                                {d.think === true ? " · thinking on" : d.think === false ? " · direct answer" : ""}
                                {d.adjusted ? " · adjusted from your feedback" : ""}
                              </div>
                            ))}
                          </div>
                        </div>
                      )}
                    </div>
                  )}
                </div>

              </section>

              {/* Agent - how the coding/project agent asks before it acts.
                  Both switches are OFF unless the user turns them on: the
                  cautious default. Per-project choice lives on the project
                  chip in the header and wins over the default here. */}
              <section
                id="settings-agent"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-2">
                  Agent
                </h2>
                <p class="text-sm text-[var(--text-secondary)] mb-4">
                  The default for projects you open from now on. Each project
                  can choose its own from the project name in the header - and
                  a project that has chosen keeps its choice, whatever changes
                  here.
                </p>
                <div class="grid grid-cols-1 sm:grid-cols-3 gap-2">
                  {(["ask", "auto", "all"] as const).map((mode) => (
                    <button
                      key={mode}
                      onClick$={() => setAgentPermMode(mode)}
                      class={`text-left rounded-xl p-3 border transition-colors ${
                        agentPermMode.value === mode
                          ? "bg-[var(--bg-button-primary)] text-[var(--text-button-primary)] border-[var(--border-subtle)]"
                          : "bg-[var(--bg-main)] text-[var(--text-primary)] border-[var(--border-subtle)] hover:opacity-90"
                      }`}
                      aria-pressed={agentPermMode.value === mode}
                    >
                      <div class="font-semibold text-sm">{PERMISSION_MODE_COPY[mode].label}</div>
                      <div
                        class={`text-xs mt-1 ${
                          agentPermMode.value === mode ? "" : "text-[var(--text-secondary)]"
                        }`}
                      >
                        {PERMISSION_MODE_COPY[mode].hint}
                      </div>
                    </button>
                  ))}
                </div>
                <p class="text-xs text-[var(--text-muted)] mt-2">
                  Whatever you choose, every action goes in your records.
                </p>
              </section>

              {/* Storage: location + what is installed (get more in Add-ons > Components) */}
              <div id="settings-components" class="scroll-mt-[9.5rem]">
                <ComponentsSettings />
              </div>

              {/* Inference engines (bundled + optional hardware-specific) */}
              <div id="settings-engines" class="scroll-mt-[9.5rem]">
                {cameFrom.value?.at === "settings-engines" && (
                  <button type="button" onClick$={goBack} class="mb-2 inline-flex items-center gap-1 text-sm text-[var(--text-muted)] hover:text-[var(--text-secondary)]">
                    <LuChevronLeft class="h-4 w-4" /> {cameFrom.value.label}
                  </button>
                )}
                <EnginesSettings />
              </div>

              {/* External app access (local OpenAI-compatible inference endpoint) */}
              <div id="settings-external" class="scroll-mt-[9.5rem]">
                <ExternalAccess />
              </div>

              {/* Appearance */}
              <section
                id="settings-appearance"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-4">
                  Appearance
                </h2>
                <div class="space-y-4">
                  <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                    <div>
                      <h3 class="text-lg font-semibold text-[var(--text-primary)]">Theme</h3>
                      <p class="text-sm text-[var(--text-secondary)] mt-1">
                        Auto is light or dark, whichever your computer is set to
                      </p>
                    </div>
                    <div class="flex items-center gap-2" role="group" aria-label="Theme">
                      {(["light", "dark", "auto"] as const).map((choice) => (
                        <LiquidMetalButton
                          key={choice}
                          variant={themeChoice.value === choice ? "primary" : "secondary"}
                          class="px-4 py-1.5 text-sm"
                          testId={`theme-${choice}`}
                          onClick$={() => { themeChoice.value = choice; }}
                        >
                          {choice === "light" ? "Light" : choice === "dark" ? "Dark" : "Auto"}
                        </LiquidMetalButton>
                      ))}
                    </div>
                  </div>
                  <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
                    <div>
                      <h3 class="text-lg font-semibold text-[var(--text-primary)]">Highlight color</h3>
                      <p class="text-sm text-[var(--text-secondary)] mt-1">
                        The color a button or field takes under the pointer, and of the sliders
                      </p>
                    </div>
                    <div class="flex items-center gap-2" role="group" aria-label="Highlight color">
                      {HIGHLIGHTS.map((h) => (
                        <button
                          key={h.id}
                          type="button"
                          title={h.label}
                          aria-label={h.label}
                          aria-pressed={highlight.value === h.id}
                          data-testid={`highlight-${h.id}`}
                          onClick$={() => { highlight.value = h.id; setHighlight(h.id); }}
                          class={`h-7 w-7 rounded-full transition-transform hover:scale-110 ${
                            highlight.value === h.id
                              ? "ring-2 ring-[var(--text-primary)] ring-offset-2 ring-offset-[var(--bg-card)]"
                              : ""
                          }`}
                          style={{ background: h.swatch }}
                        />
                      ))}
                    </div>
                  </div>
                  <SettingToggle
                    title="Offline Model Loading Widget in Header"
                    checked={showModelWidget}
                    onToggle$={toggleModelWidget}
                  >
                    Show the current model name and loading status in the header
                  </SettingToggle>
                  <SettingToggle
                    title="Model name in chat"
                    checked={showChatModelChip}
                    onToggle$={toggleChatModelChip}
                  >
                    The small model name beside the Ask row - shows which model
                    arrangement the current AI uses, tap to change it. Turn off
                    for a cleaner chat; you can always switch models from the
                    Your AIs page.
                  </SettingToggle>
                  <SettingToggle
                    title="Tools and skills in chat"
                    checked={showChatCarryChip}
                    onToggle$={toggleChatCarryChip}
                  >
                    The small button beside the model name - what the current AI
                    carries, each tool and skill on or off, and approvals for
                    tools. Turn off for a cleaner chat; tools and skills stay
                    on and can be changed from the AI's form.
                  </SettingToggle>
                  <SettingToggle
                    title="Continue link on the home page"
                    checked={showContinueLast}
                    onToggle$={toggleContinueLast}
                  >
                    The "Continue: ..." link under the ask box that reopens
                    your last conversation. Turn off for a cleaner home page;
                    the conversations drawer still has every conversation.
                  </SettingToggle>
                  <SettingToggle
                    title="Show help tips"
                    checked={showHelpTips}
                    onToggle$={toggleHelpTips}
                  >
                    The short "what this does" info boxes around the app.{" "}
                    <button
                      type="button"
                      onClick$={resetTips}
                      class="text-[var(--text-link)] hover:underline"
                    >
                      Show dismissed tips again
                    </button>
                  </SettingToggle>
                  <SettingToggle
                    title="Automatic updates"
                    testId="auto-updates"
                    checked={checkUpdates}
                    onToggle$={toggleCheckUpdates}
                  >
                    A few times a day the app looks for a new release signed
                    by Flowsta, downloads it in the background and checks it.
                    It installs when you choose Restart to update, or when you
                    quit on Windows and macOS. The check reads two public files
                    and carries nothing about you or this device.
                    {updateOutWhileOff.value && !checkUpdates.value && (
                      <span class="mt-2 block text-[var(--text-primary)]" data-testid="update-out-while-off">
                        Your Own AI {updateOutWhileOff.value} is out. Automatic
                        updates are off: switch them on to get it, or download
                        it from yourownai.net.
                      </span>
                    )}
                    {updateWaiting.value && (
                      <span class="mt-2 block text-[var(--text-primary)]" data-testid="update-waiting">
                        Your Own AI {updateWaiting.value.version} is out. It has
                        not been downloaded yet: {updateWaiting.value.why}.{" "}
                        {updateAsked.value ? (
                          <span class="text-[var(--text-secondary)]">Downloading now.</span>
                        ) : (
                          <button
                            type="button"
                            data-testid="update-download-now"
                            class="text-[var(--text-link)] hover:underline"
                            onClick$={async () => {
                              updateAsked.value = await downloadUpdateNow().catch(() => false);
                            }}
                          >
                            Download now
                          </button>
                        )}
                      </span>
                    )}
                  </SettingToggle>
                  <SettingToggle
                    title="Do background work only when my computer is idle"
                    checked={backgroundOnlyIdle}
                    onToggle$={toggleBackgroundOnlyIdle}
                  >
                    Memory upkeep, document indexing and other work nobody is
                    waiting on run only when your other programs leave the
                    processor free, the computer is plugged in, and you have
                    been away from the keyboard for a few minutes. Turned off,
                    that work runs whenever Your Own AI itself is idle.
                    {waitingNow.value && (
                      <span class="block mt-1 text-xs text-[var(--text-muted)]">
                        Waiting now: {waitingNow.value}
                      </span>
                    )}
                  </SettingToggle>
                </div>
              </section>

              {/* Help & diagnostics */}
              <section
                id="settings-diagnostics"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-2">
                  Help &amp; diagnostics
                </h2>
                <p class="text-sm text-[var(--text-secondary)] mb-4">
                  <span class="font-semibold text-[var(--text-primary)]">
                    Save diagnostic report
                  </span>{" "}
                  - bundles the app's own logs, your system details, and{" "}
                  {crashRecordsName.value} into one readable text file. It never
                  includes your conversations, memories, or keys - open it in
                  any text editor and see exactly what you're sharing. Nothing
                  is sent anywhere; you choose who gets the file.
                </p>
                <div class="flex flex-wrap items-center gap-3">
                  <LiquidMetalButton
                    variant="secondary"
                    onClick$={copyDiagnostics}
                    class="px-4 py-2 text-sm"
                  >
                    {diagCopied.value ? "Copied" : "Copy to clipboard"}
                  </LiquidMetalButton>
                  <LiquidMetalButton
                    onClick$={saveDiagnostics}
                    class="px-4 py-2 text-sm"
                  >
                    {diagBusy.value ? "Gathering…" : "Save diagnostic report"}
                  </LiquidMetalButton>
                  {diagSavedPath.value && !diagBusy.value && (
                    <button
                      type="button"
                      onClick$={revealDiagnostics}
                      class="text-sm text-[var(--text-link)] hover:underline"
                    >
                      Show in folder
                    </button>
                  )}
                </div>
                {diagCopied.value && !diagBusy.value && (
                  <p class="mt-3 text-xs text-[var(--text-muted)]">
                    Report copied - paste it into your reply.
                  </p>
                )}
                {diagSavedPath.value && !diagBusy.value && (
                  <p class="mt-3 text-xs text-[var(--text-muted)]">
                    Saved to {diagSavedPath.value} - attach this file when
                    asking for help.
                  </p>
                )}
                {diagError.value && (
                  <p class="mt-3 text-xs text-red-400">{diagError.value}</p>
                )}
                {(appVersion.value.includes("beta") || import.meta.env.DEV) && (
                <>
                <p class="mt-5 text-sm text-[var(--text-secondary)] mb-3">
                  <span class="font-semibold text-[var(--text-primary)]">
                    Records cell census
                  </span>{" "}
                  - counts the storage cells behind your AIs and how much
                  history each one holds, straight from disk. Reads only,
                  changes nothing; writes a report file you can review or
                  send to support.
                </p>
                <LiquidMetalButton
                  variant="secondary"
                  onClick$={runCellCensus}
                  class="px-4 py-2 text-sm"
                >
                  {censusBusy.value ? "Counting…" : "Run cell census"}
                </LiquidMetalButton>
                {censusResult.value && (
                  <p class="mt-3 text-xs text-[var(--text-muted)] break-all">
                    {censusResult.value}
                  </p>
                )}
                {censusWouldDisable.value > 0 && !censusBusy.value && (
                  <div class="mt-3">
                    <LiquidMetalButton
                      variant="secondary"
                      onClick$={() => (tidyModalOpen.value = true)}
                      class="px-4 py-2 text-sm"
                    >
                      {tidyBusy.value
                        ? "Tidying…"
                        : `Quiet ${censusWouldDisable.value} verified-empty cells`}
                    </LiquidMetalButton>
                    <p class="mt-2 text-xs text-[var(--text-muted)]">
                      Turns off only cells the census verified as never
                      written to. Reversible; nothing is deleted, and your
                      history stays fully readable.
                    </p>
                  </div>
                )}
                {tidyResult.value && (
                  <p class="mt-3 text-xs text-[var(--text-muted)]">{tidyResult.value}</p>
                )}
                {censusError.value && (
                  <p class="mt-3 text-xs text-red-400">{censusError.value}</p>
                )}
                </>
                )}
                <p class="mt-5 text-sm text-[var(--text-secondary)] mb-3">
                  <span class="font-semibold text-[var(--text-primary)]">
                    Truth matrix
                  </span>{" "}
                  - tests how your models run on this computer. Sending us
                  the report helps us make the app better. It holds no
                  private data. Takes 10 to 20 minutes with a few models,
                  longer with more. Grading your offline
                  models is a separate, longer run: about half an hour a
                  model, and its results help the app pick the best model
                  for everyone.
                </p>
                <div class="flex flex-wrap items-center gap-3">
                  <LiquidMetalButton
                    variant="secondary"
                    onClick$={() => runMatrix()}
                    disabled={matrixBusy.value}
                    class="px-4 py-2 text-sm"
                  >
                    {matrixBusy.value ? "Running…" : "Run truth matrix"}
                  </LiquidMetalButton>
                  {!matrixBusy.value && (
                    <LiquidMetalButton
                      variant="secondary"
                      onClick$={() => runMatrix(["grade"])}
                      class="px-4 py-2 text-sm"
                      testId="matrix-grade-models"
                      title="Asks each offline model our harder questions and runs the memory check, one model at a time. About half an hour a model. Models already graded in this release are skipped."
                    >
                      Grade my models
                    </LiquidMetalButton>
                  )}
                  {matrixBusy.value && (
                    <LiquidMetalButton
                      variant="secondary"
                      onClick$={cancelMatrix}
                      class="px-4 py-2 text-sm"
                    >
                      Stop
                    </LiquidMetalButton>
                  )}
                  {matrixPath.value && !matrixBusy.value && (
                    <button
                      type="button"
                      onClick$={revealMatrix}
                      class="text-sm text-[var(--text-link)] hover:underline"
                    >
                      Show in folder
                    </button>
                  )}
                </div>
                {matrixLines.value.length > 0 && (
                  <pre class="mt-3 max-h-64 overflow-auto rounded-lg border border-[var(--border-subtle)] bg-black/20 p-3 text-[11px] leading-relaxed text-[var(--text-muted)]">
                    {matrixLines.value.join("\n")}
                  </pre>
                )}
                {matrixPath.value && !matrixBusy.value && (
                  <p class="mt-3 text-xs text-[var(--text-muted)] break-all">
                    Report saved to {matrixPath.value}. Send us this file to
                    help make the app better.
                  </p>
                )}
                {matrixError.value && (
                  <p class="mt-3 text-xs text-red-400">{matrixError.value}</p>
                )}
              </section>

              {/* Reset to defaults */}
              <section
                id="settings-reset"
                class="scroll-mt-[9.5rem] bg-[var(--bg-card)] rounded-2xl p-6 border border-[var(--border-subtle)]"
              >
                <h2 class="text-2xl font-bold text-[var(--text-primary)] font-varela mb-2">
                  Reset
                </h2>
                <p class="text-sm text-[var(--text-secondary)] mb-4">
                  Restore the app to a fresh start: removes all your AIs,
                  conversations, and learned memory, and brings back the default
                  AIs. Your Flowsta identity and downloaded models are kept. This
                  can't be undone.
                </p>
                <LiquidMetalButton
                  variant="danger"
                  onClick$={() => (resetModalOpen.value = true)}
                  class="px-4 py-2 text-sm"
                >
                  Reset to defaults
                </LiquidMetalButton>
              </section>
            </div>
          </div>
        </div>
      </div>

      <ConfirmModal
        isOpen={tidyModalOpen.value}
        title="Quiet the verified-empty cells?"
        message={`This turns off ${censusWouldDisable.value} storage cells the census verified as never written to. Nothing is deleted, history stays readable, and any cell is turned back on automatically if it's ever needed. You can re-run the census afterwards to confirm.`}
        confirmLabel="Quiet them"
        cancelLabel="Cancel"
        busy={tidyBusy.value}
        onConfirm$={runTidy}
        onCancel$={() => (tidyModalOpen.value = false)}
      />

      <ConfirmModal
        isOpen={resetModalOpen.value}
        title="Reset to defaults?"
        message="This permanently deletes all your AIs, conversations, and learned memory, and restores the default AIs. Your Flowsta identity and downloaded models are kept. This can't be undone, and the app will restart."
        confirmLabel="Reset everything"
        cancelLabel="Cancel"
        variant="danger"
        busy={resetting.value}
        onConfirm$={doReset}
        onCancel$={() => (resetModalOpen.value = false)}
      />

      {/* Version number in bottom right corner */}
      <div class="fixed bottom-4 right-4 text-xs text-[var(--text-secondary)] opacity-50 hover:opacity-100 transition-opacity">
        v{appVersion.value}
      </div>
    </div>
  );
});

export const head: DocumentHead = {
  title: "Settings - Your Own AI",
};
