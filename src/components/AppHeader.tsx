/**
 * App Header - Qwik version (migrated from React)
 * Simplified for local-first app (no authentication)
 */

import {
  component$,
  useContext,
  useSignal,
  useVisibleTask$,
  $,
  type QRL,
} from "@builder.io/qwik";
import { useNavigate } from "@builder.io/qwik-city";
import {
  LuSettings2,
  LuSettings,
  LuSun,
  LuMoon,
  LuSunMoon,
  LuCheck,
  LuBot,
  LuFolderOpen,
  LuFolderPlus,
  LuMessagesSquare,
  LuBrain,
  LuDownload,
  LuCloud,
  LuPuzzle,
} from "@qwikest/icons/lucide";

import { ThemeContext, type AppTheme } from "../routes/layout";
import type { ThemeChoice } from "../utils/appearance";
import { displayPath, leafName } from "../utils/projectOverview";
import {
  fetchUsage,
  formatUsage,
  resetsLine,
  usageTickerEnabled,
  type UsageSummary,
} from "../utils/usagePrefs";

import LiquidMetalButton from "./LiquidMetalButton";
import ProjectMenu from "./ProjectMenu";
import { Callout } from "./Callout";
import logoLight from "../assets/logo-light.svg";
import logo from "../assets/logo.svg";
import logoSymbolLight from "../assets/logo-symbol-light.svg";
import logoSymbol from "../assets/logo-symbol.svg";

/**
 * Logo sub-component.
 * React.memo is not needed in Qwik — fine-grained reactivity handles it.
 */
const Logo = component$<{ theme: AppTheme }>(({ theme }) => {
  const useLightLogo = theme === "dark";
  const fullLogo = useLightLogo ? logoLight : logo;
  const symbolLogo = useLightLogo ? logoSymbolLight : logoSymbol;

  return (
    <>
      <img
        src={fullLogo}
        alt="Your Own AI"
        class="h-9 hidden sm:block"
        style={{ width: "auto" }}
      />
      <img
        src={symbolLogo}
        alt="Your Own AI"
        class="h-9 w-auto block sm:hidden"
      />
    </>
  );
});

interface AppHeaderProps {
  handleNewQuestion$: QRL<() => void>;
  handleModelsClick$: QRL<() => void>;
  currentModel: string | null;
  isModelLoading?: boolean;
  modelTooBig?: boolean;
  /// Why the chip is red when it is: "too big" | "not loaded" | "can't be read" | "engine crashed" | "engine can't start".
  modelIssue?: string;
  showModelWidget?: boolean;
  /** The app-wide workspace folder - null = none open. */
  folderPath?: string | null;
  /** Agent session status while a folder is open. */
  folderStatus?: 'starting' | 'ready' | 'working' | 'stopped';
  /** The pending permission request's id, when a card waits for the person. */
  folderPendingPermission?: string | number | null;
  /** When the last turn finished cleanly, null once the next one is sent. */
  folderLastFinishedAt?: number | null;
  /** Close the workspace (the route confirms first if the agent is mid-task). */
  onCloseFolder$?: QRL<() => void>;
  /** The rules file the project's AI reads, when it has one (shown in the project's menu). */
  rulesFile?: string;
  /** Build is installed - the workspace slot only exists then. */
  buildInstalled?: boolean;
  /** Recent workspaces, most-recent-first, for the slot's menu. */
  recentFolders?: string[];
  /** Open a workspace (from the recents menu). */
  onOpenFolder$?: QRL<(path: string) => void>;
  /** Open the folder picker. */
  onBrowseFolder$?: QRL<() => void>;
  /** Open the Conversations drawer (pick a conversation back up). */
  onOpenConversations$?: QRL<() => void>;
}



export default component$<AppHeaderProps>(
  ({
    handleNewQuestion$,
    handleModelsClick$,
    currentModel,
    isModelLoading = false,
    modelTooBig = false,
    modelIssue = "",
    showModelWidget = false,
    folderPath = null,
    folderStatus,
    folderPendingPermission = null,
    folderLastFinishedAt = null,
    onCloseFolder$,
    rulesFile,
    buildInstalled = false,
    recentFolders = [],
    onOpenFolder$,
    onBrowseFolder$,
    onOpenConversations$,
  }) => {
    const nav = useNavigate();
    const { theme, themeChoice } = useContext(ThemeContext);

    // Controls visibility of the custom dropdown menu
    const menuOpen = useSignal(false);
    /** Changes memory made by itself since the person last looked at them. */
    const memoryUnseen = useSignal(0);
    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(async ({ track }) => {
      track(() => menuOpen.value);
      if (!menuOpen.value) return;
      try {
        const { unseenChanges } = await import("../utils/memoryKeep");
        memoryUnseen.value = await unseenChanges();
      } catch {
        memoryUnseen.value = 0;
      }
    });
    // The workspace slot's recents menu.
    const folderMenuOpen = useSignal(false);
    /** Project folders the person's other tools have worked in (Add-ons,
     *  Imports), read when the menu opens: listed after the recent ones. */
    const toolFolders = useSignal<string[]>([]);
    const workspaceMenuOpen = useSignal(false);
    // Skills the open project folder carries itself (.claude/.agents/.grok
    // skills dirs) - shown on the pill so a repo's own know-how is visible.
    const projectSkills = useSignal<string[]>([]);
    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(async ({ track }) => {
      const p = track(() => folderPath);
      if (!p) {
        projectSkills.value = [];
        return;
      }
      try {
        const { invoke } = await import('@tauri-apps/api/core');
        projectSkills.value = await invoke<string[]>('skills_in_folder', { path: p });
      } catch {
        projectSkills.value = [];
      }
    });
    // The project-memory modal lives at the layout root (route stacking
    // contexts would bury it here) - this signal opens it.

    // Optional online-usage ticker (Settings -> Your Flowsta Account, OFF by
    // default). Polls only while enabled; hides itself signed-out or on free.
    const usageTicker = useSignal<UsageSummary | null>(null);
    const usageTickerOn = useSignal(false);

    // A second model can be kept ready beside the one that answers. The
    // chip names the one answering; its tooltip names the other too.
    const alsoReady = useSignal<string | null>(null);
    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(({ track, cleanup }) => {
      const shown = track(() => currentModel);
      let stop: (() => void) | undefined;
      let gone = false;
      const read = async () => {
        const { alsoReadyBeside } = await import("../utils/loadedModel");
        const other = shown ? await alsoReadyBeside(shown) : null;
        if (!gone) alsoReady.value = other;
      };
      void read();
      void import("@tauri-apps/api/event").then(({ listen }) => listen("model-load", () => void read())).then((un) => {
        if (gone) un();
        else stop = un;
      });
      cleanup(() => {
        gone = true;
        stop?.();
      });
    });

    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(({ cleanup }) => {
      let timer: ReturnType<typeof setTimeout> | null = null;
      // On by default now, so pace the poll by what it finds: a plan is
      // read every 90 s; nothing (signed out costs no request at all - the
      // backend returns before any call; free tier costs one) is re-read
      // every 30 min, and again on the next toggle or sign-in.
      const schedule = (ms: number) => {
        if (timer) clearTimeout(timer);
        timer = setTimeout(poll, ms);
      };
      const poll = () =>
        fetchUsage().then((u) => {
          usageTicker.value = u;
          if (usageTickerOn.value) schedule(u ? 90_000 : 30 * 60_000);
        });
      const apply = () => {
        usageTickerOn.value = usageTickerEnabled();
        if (timer) {
          clearTimeout(timer);
          timer = null;
        }
        if (usageTickerOn.value) {
          poll();
        } else {
          usageTicker.value = null;
        }
      };
      apply();
      window.addEventListener("usagePrefsChanged", apply);
      cleanup(() => {
        window.removeEventListener("usagePrefsChanged", apply);
        if (timer) clearTimeout(timer);
      });
    });
    // Install-on-demand: the projects surface shows for EVERYONE; the
    // agent add-on downloads from here. The download runs in the Rust
    // runtime - navigating away never interrupts it.
    const buildReady = useSignal(buildInstalled);
    const buildDownloading = useSignal(false);
    const buildProgress = useSignal(0);
    const buildError = useSignal<string | null>(null);
  const buildUpdateAvailable = useSignal(false);
  const buildInstalledVersion = useSignal<string | null>(null);
  const buildPinnedVersion = useSignal<string>("");

    // eslint-disable-next-line qwik/no-use-visible-task
    useVisibleTask$(async ({ cleanup }) => {
      const { listen } = await import("@tauri-apps/api/event");
      const unProgress = await listen<any>("model-download-progress", (e) => {
        const f = e.payload?.filename;
        if (typeof f === "string" && f.startsWith("your-own-ai-build-")) {
          buildDownloading.value = true;
          buildProgress.value = Math.round(e.payload?.percent ?? 0);
        }
      });
      const unDone = await listen<any>("build-install-done", (e) => {
        buildDownloading.value = false;
        buildReady.value = true;
        buildError.value = null;
        const path = e.payload?.path;
        if (typeof path === "string" && path) {
          try {
            localStorage.setItem("build-binary-path", path);
          } catch {
            /* resolver falls back */
          }
        }
      });
      const unFail = await listen<any>("build-install-failed", (e) => {
        buildDownloading.value = false;
        buildError.value = String(e.payload?.error ?? "download failed");
      });
      cleanup(() => {
        unProgress();
        unDone();
        unFail();
      });
    });

    const setTheme = $((t: ThemeChoice) => {
      themeChoice.value = t;
      menuOpen.value = false;
    });

    const handleClick = $(() => {
      handleNewQuestion$();
    });

    const closeMenu = $(() => {
      menuOpen.value = false;
    });

    const toggleMenu = $(() => {
      menuOpen.value = !menuOpen.value;
    });

    // Folders from the other tools that are not among the recent ones shown.
    const otherFolders = toolFolders.value.filter((p) => !recentFolders.slice(0, 5).includes(p));

    return (
      <>
      <section
        class="relative z-30 bg-[var(--bg-header-footer)]"
      >
        <div class="px-4 py-3 sm:py-4 flex items-center justify-between">
          <div class="flex items-center flex-shrink-0">
            <button
              type="button"
              onClick$={handleClick}
              class="focus:outline-none inline-block cursor-pointer bg-transparent border-none p-0"
            >
              <Logo theme={theme.value} />
            </button>
          </div>

          <div class="flex items-center gap-4">
            {/* Online-usage ticker - opt-in, paid plans only */}
            {usageTickerOn.value && usageTicker.value && (
              <a
                href="/settings/"
                title={`Online usage this period: the allowance ${resetsLine(usageTicker.value)}. Click for details.`}
                class="text-xs text-[var(--btn-secondary-text)] hidden lg:flex items-center gap-2 px-3 h-9 bg-[var(--bg-dropdown)] rounded-full border border-[var(--btn-secondary-border)] hover:text-[var(--text-primary)] hover:border-[var(--highlight-solid)] transition-colors"
              >
                <span class="w-2 h-2 rounded-full bg-[var(--highlight-solid)]" />
                {formatUsage(usageTicker.value)}
              </a>
            )}
            {/* Current Model Badge with Status Indicator */}
            {showModelWidget && currentModel && (
              <span
                data-testid="header-model-chip"
                data-state={modelTooBig ? "too-big" : isModelLoading ? "loading" : "loaded"}
                class="text-xs text-[var(--btn-secondary-text)] hidden md:flex items-center gap-2 px-3 h-9 bg-[var(--bg-dropdown)] rounded-full border border-[var(--btn-secondary-border)]"
                data-also-ready={alsoReady.value ?? ""}
                title={alsoReady.value
                  ? `Answering now: ${currentModel.replace(".gguf", "").replace(/-/g, " ")}. Also ready: ${alsoReady.value.replace(".gguf", "").replace(/-/g, " ")}.`
                  : "The model loaded on this device right now"}
              >
                <span
                  class={`w-2 h-2 rounded-full ${
                    modelTooBig
                      ? "bg-red-500"
                      : isModelLoading
                        ? "bg-orange-500 animate-pulse"
                        : "bg-green-500"
                  }`}
                />
                {currentModel.replace(".gguf", "").replace(/-/g, " ")}
                {modelTooBig && (
                  <span class="text-red-500 font-medium">· {modelIssue || "too big"}</span>
                )}
              </span>
            )}

            {/* THE WORKSPACE SLOT - always present once Build is installed.
                Open: status dot + path (the mode is unmistakable).
                Closed: "Open a folder" with recents. Chatters (no Build)
                never see this. */}
            {buildInstalled && folderPath && (
              <span
                data-testid="project-pill"
                class="relative text-xs text-[var(--btn-secondary-text)] flex items-center gap-2 px-3 h-9 bg-[var(--bg-dropdown)] rounded-full border border-[var(--btn-secondary-border)] cursor-pointer hover:text-[var(--text-primary)] hover:border-[var(--highlight-solid)] transition-colors"
                onClick$={() => (workspaceMenuOpen.value = !workspaceMenuOpen.value)}
                title={
                  folderStatus === 'starting'
                    ? `Getting this project ready - your AI is connecting to ${folderPath}. Ready in a few seconds.`
                    : folderStatus === 'stopped'
                      ? `The project's helper stopped - reopen ${folderPath} to keep working.`
                      : folderStatus === 'working'
                        ? `Your AI is working in ${folderPath} right now.`
                        : `This conversation's project: ${folderPath}. Your AI can read and change files here.`
                }
              >
                <span
                  class={`w-2 h-2 rounded-full shrink-0 ${
                    folderStatus === 'stopped'
                      ? 'bg-red-500'
                      : folderPendingPermission
                        ? 'bg-orange-500'
                        : folderStatus === 'starting'
                          ? 'bg-orange-500 animate-pulse'
                          : folderStatus === 'working'
                            ? 'bg-green-500 animate-pulse'
                            : 'bg-green-500'
                  }`}
                />
                {/* The word for the dot: what the project is doing right now,
                    readable from across the room. Nothing while idle. */}
                {(!!folderPendingPermission || folderStatus === 'working' || folderStatus === 'starting' || folderStatus === 'stopped' || (folderStatus === 'ready' && !!folderLastFinishedAt)) && (
                  <span
                    class={`shrink-0 text-[10px] uppercase tracking-wide ${
                      folderPendingPermission ? 'text-[var(--text-link)]' : 'text-[var(--text-muted)]'
                    }`}
                  >
                    {folderPendingPermission
                      ? 'waiting for you'
                      : folderStatus === 'working'
                        ? 'running'
                        : folderStatus === 'starting'
                          ? 'starting'
                          : folderStatus === 'stopped'
                            ? 'stopped'
                            : 'done'}
                  </span>
                )}
                {/* The project's name. Where it is, what it brings and how to
                    close it are in its menu: the path was the long part,
                    and it was on screen twice once the menu opened. */}
                <span class="truncate max-w-[130px] sm:max-w-[200px] xl:max-w-[260px] font-medium" data-testid="project-pill-name">
                  {leafName(folderPath)}
                </span>
                {workspaceMenuOpen.value && (
                  <>
                    <span
                      class="fixed inset-0 z-[45] cursor-default"
                      onClick$={(e) => {
                        e.stopPropagation();
                        workspaceMenuOpen.value = false;
                      }}
                    />
                    <ProjectMenu
                      folderPath={folderPath}
                      status={folderStatus}
                      skills={projectSkills.value}
                      rulesFile={rulesFile}
                      onReopen$={onOpenFolder$}
                      onClose$={onCloseFolder$}
                      onDone$={$(() => {
                        workspaceMenuOpen.value = false;
                      })}
                    />
                  </>
                )}
              </span>
            )}
            {!folderPath && (
              <span class="relative">
                <LiquidMetalButton
                  onClick$={async () => {
                    folderMenuOpen.value = !folderMenuOpen.value;
                    if (folderMenuOpen.value) {
                      try {
                        const { invoke } = await import("@tauri-apps/api/core");
                        const s = (await invoke("build_install_status")) as {
                          installed: boolean;
                          downloading: boolean;
                          error: string | null;
                          update_available: boolean;
                          installed_version: string | null;
                          pinned_version: string;
                        };
                        buildReady.value = s.installed || buildInstalled;
                        buildDownloading.value = s.downloading;
                        buildError.value = s.error;
                        buildUpdateAvailable.value = s.installed && s.update_available;
                        buildInstalledVersion.value = s.installed_version;
                        buildPinnedVersion.value = s.pinned_version.replace(/^v/, "");
                        toolFolders.value = await invoke<string[]>("tool_projects").catch(() => []);
                      } catch {
                        buildReady.value = buildInstalled;
                      }
                    }
                  }}
                  variant="secondary"
                  testId="projects-button"
                  class="flex items-center justify-center w-9 h-9 cursor-pointer relative"
                  title={
                    buildDownloading.value
                      ? `Downloading Your Own AI Build - ${buildProgress.value}%`
                      : "Projects - your AI working in a folder with you"
                  }
                >
                  <LuFolderOpen class="h-[18px] w-[18px]" />
                  {buildDownloading.value && (
                    <span class="absolute -top-0.5 -right-0.5 w-2.5 h-2.5 rounded-full bg-orange-500 animate-pulse" />
                  )}
                </LiquidMetalButton>
                {folderMenuOpen.value && (
                  <>
                    <span
                      class="fixed inset-0 z-[45]"
                      onClick$={() => (folderMenuOpen.value = false)}
                    />
                    <span class="absolute right-0 top-full mt-2 w-[26rem] max-w-[94vw] rounded-2xl bg-[var(--bg-dropdown)] border border-[var(--border-subtle)] p-4 shadow-xl z-50 block" data-testid="projects-menu">
                      {/* Starting a project is the one button, named for
                          what it starts (the system's own window then asks
                          for the folder). Until a first project exists, one
                          line says what a project is; after that the recent
                          ones say it, each by its name with where it is. */}
                      <LiquidMetalButton
                        disabled={!buildReady.value}
                        testId="choose-project-folder"
                        title={
                          buildReady.value
                            ? "Choose the folder your AI will work in with you"
                            : "Download Your Own AI Build below to activate projects"
                        }
                        class="flex w-full items-center justify-center gap-2 px-4 py-2.5 text-sm"
                        onClick$={() => {
                          if (!buildReady.value) return;
                          folderMenuOpen.value = false;
                          onBrowseFolder$?.();
                        }}
                      >
                        <LuFolderPlus class="h-4 w-4" />
                        New project
                      </LiquidMetalButton>
                      {buildReady.value && recentFolders.length === 0 && otherFolders.length === 0 && (
                        <span class="block px-2 pt-3 text-center text-xs text-[var(--text-muted)]" data-testid="projects-what">
                          A project is a folder your AI works in with you.
                        </span>
                      )}
                      {buildReady.value && recentFolders.length + otherFolders.length > 0 && (
                        <span class="block max-h-[22rem] overflow-y-auto pt-4" data-testid="recent-projects">
                          <span class="block px-2 pb-2 text-sm font-semibold text-[var(--text-primary)]">{recentFolders.length > 0 ? 'Recent projects' : 'Projects'}</span>
                          {[...recentFolders.slice(0, 5), ...otherFolders].map((p) => (
                            <button
                              key={p}
                              type="button"
                              data-testid="recent-project"
                              onClick$={() => {
                                folderMenuOpen.value = false;
                                onOpenFolder$?.(p);
                              }}
                              title={p}
                              class="flex w-full items-center gap-3.5 px-2 py-2.5 rounded-xl text-left hover:bg-[var(--bg-dropdown-hover)] min-w-0 cursor-pointer border-none bg-transparent"
                            >
                              <span class="w-9 h-9 shrink-0 rounded-lg bg-[var(--bg-card)] border border-[var(--border-subtle)] flex items-center justify-center">
                                <LuFolderOpen class="h-4 w-4 text-[var(--text-secondary)]" />
                              </span>
                              <span class="block min-w-0 flex-1">
                                <span class="block truncate text-sm text-[var(--text-primary)]">{leafName(p)}</span>
                                <span dir="rtl" class="block truncate text-left text-xs text-[var(--text-muted)]">
                                  {'\u200e' + displayPath(p)}
                                </span>
                              </span>
                            </button>
                          ))}
                        </span>
                      )}

                      {/* Installed but behind the version this app ships:
                          the update lives HERE too - the folder menu is where
                          project users look, same alert treatment as the
                          original install message. Same downloader; it
                          replaces the old binary with the pinned release. */}
                      {buildReady.value && buildUpdateAvailable.value && !buildDownloading.value && (
                        <span class="block mt-3">
                          <Callout intent="info" title="Update available">
                            A newer Your Own AI Build is ready
                            {buildPinnedVersion.value ? ` - version ${buildPinnedVersion.value}` : ''}
                            {buildInstalledVersion.value ? ` (you have ${buildInstalledVersion.value})` : ''}.
                            It brings auto permissions and the newest agent
                            improvements. Update below.
                          </Callout>
                          <span class="block mt-2">
                            {buildError.value && (
                              <span class="block px-1 pb-1 text-xs text-red-500 dark:text-red-400">
                                The download hit a problem: {buildError.value}
                              </span>
                            )}
                            <LiquidMetalButton
                              class="w-full px-4 py-2 text-sm"
                              onClick$={async () => {
                                buildError.value = null;
                                buildDownloading.value = true;
                                buildProgress.value = 0;
                                buildUpdateAvailable.value = false;
                                try {
                                  const { invoke } = await import("@tauri-apps/api/core");
                                  invoke("download_build_agent").catch(() => {
                                    /* failure arrives via its event */
                                  });
                                } catch {
                                  buildDownloading.value = false;
                                }
                              }}
                            >
                              {buildError.value
                                ? "Try the update again"
                                : `Update Your Own AI Build${buildPinnedVersion.value ? ` to ${buildPinnedVersion.value}` : ''}`}
                            </LiquidMetalButton>
                          </span>
                        </span>
                      )}
                      {buildReady.value && buildDownloading.value && (
                        <span class="block mt-3 px-1">
                          <span class="flex items-center justify-between text-xs text-[var(--text-secondary)] mb-1">
                            <span>Updating Your Own AI Build..</span>
                            <span>{buildProgress.value}%</span>
                          </span>
                          <span class="block h-1.5 rounded-full bg-[var(--border-subtle)] overflow-hidden">
                            <span
                              class="block h-full rounded-full bg-[var(--text-link)] transition-all"
                              style={{ width: `${buildProgress.value}%` }}
                            />
                          </span>
                          <span class="block mt-1 text-[11px] text-[var(--text-muted)]">
                            Keep using the app - this continues in the
                            background.
                          </span>
                        </span>
                      )}
                      {/* Not installed yet: what projects are + the one step. */}
                      {!buildReady.value && (
                        <span class="block mt-3">
                          <Callout intent="info" title="Projects">
                            Open a project folder for agentic coding - Read
                            files, make edits, and run commands, always with
                            your permission. Every step recorded in your
                            private transcripts. Projects need Your Own AI
                            Build, a free add-on. Download below.
                          </Callout>
                          {buildDownloading.value ? (
                            <span class="block mt-2 px-1">
                              <span class="flex items-center justify-between text-xs text-[var(--text-secondary)] mb-1">
                                <span>Downloading Your Own AI Build..</span>
                                <span>{buildProgress.value}%</span>
                              </span>
                              <span class="block h-1.5 rounded-full bg-[var(--border-subtle)] overflow-hidden">
                                <span
                                  class="block h-full rounded-full bg-[var(--text-link)] transition-all"
                                  style={{ width: `${buildProgress.value}%` }}
                                />
                              </span>
                              <span class="block mt-1 text-[11px] text-[var(--text-muted)]">
                                Keep using the app - this continues in the
                                background.
                              </span>
                            </span>
                          ) : (
                            <span class="block mt-2">
                              {buildError.value && (
                                <span class="block px-1 pb-1 text-xs text-red-500 dark:text-red-400">
                                  The download hit a problem: {buildError.value}
                                </span>
                              )}
                              <LiquidMetalButton
                                class="w-full px-4 py-2 text-sm"
                                onClick$={async () => {
                                  buildError.value = null;
                                  buildDownloading.value = true;
                                  buildProgress.value = 0;
                                  try {
                                    const { invoke } = await import("@tauri-apps/api/core");
                                    invoke("download_build_agent").catch(() => {
                                      /* failure arrives via its event */
                                    });
                                  } catch {
                                    buildDownloading.value = false;
                                  }
                                }}
                              >
                                {buildError.value
                                  ? "Try the download again"
                                  : "Download Your Own AI Build (about 70 MB)"}
                              </LiquidMetalButton>
                            </span>
                          )}
                        </span>
                      )}
                    </span>
                  </>
                )}
              </span>
            )}

            {/* Conversations - pick any conversation back up. */}
            {onOpenConversations$ && (
              <LiquidMetalButton
                onClick$={onOpenConversations$}
                testId="conversations-open"
                variant="secondary"
                class="flex items-center justify-center w-9 h-9 cursor-pointer"
                title="Conversations - pick up any conversation where you left off"
              >
                <LuMessagesSquare class="h-[18px] w-[18px]" />
              </LiquidMetalButton>
            )}

            {/* New Chat Button — Liquid Metal shader */}
            <LiquidMetalButton
              onClick$={handleClick}
              testId="new-chat"
              class="flex items-center gap-2.5 px-4 sm:px-5 h-9 text-[0.9375rem] cursor-pointer"
              title="Start a fresh conversation"
            >
              <svg
                width="18"
                height="18"
                viewBox="0 0 16 16"
                fill="currentColor"
                aria-hidden="true"
              >
                <path d="M2.678 11.894a1 1 0 0 1 .287.801 10.97 10.97 0 0 1-.398 2c1.395-.323 2.247-.697 2.634-.893a1 1 0 0 1 .71-.074A8.06 8.06 0 0 0 8 14c3.996 0 7-2.807 7-6s-3.004-6-7-6-7 2.808-7 6c0 1.468.617 2.83 1.678 3.894zm-.493 3.905a21.682 21.682 0 0 1-.713.129c-.2.032-.352-.176-.273-.362a9.68 9.68 0 0 0 .244-.637l.003-.01c.248-.72.45-1.548.524-2.319C.743 11.37 0 9.76 0 8c0-3.866 3.582-7 8-7s8 3.134 8 7-3.582 7-8 7a9.06 9.06 0 0 1-2.347-.306c-.52.263-1.639.742-3.468 1.105z" />
              </svg>
              <span class="hidden sm:inline">New</span>
            </LiquidMetalButton>

            {/* Settings Menu — custom dropdown replacing @headlessui/react Menu */}
            <div class="relative inline-block text-left">
              <LiquidMetalButton
                onClick$={toggleMenu}
                testId="header-menu"
                class="flex items-center justify-center h-9 w-9 cursor-pointer"
                title="Menu - Your AIs, memory, settings, and theme"
              >
                <LuSettings2 class="w-[18px] h-[18px]" />
              </LiquidMetalButton>

              {/*
                Backdrop overlay — closes menu when clicking outside.
                Only rendered when menu is open.
              */}
              {menuOpen.value && (
                <div
                  class="fixed inset-0 z-40"
                  onClick$={closeMenu}
                  aria-hidden="true"
                />
              )}

              {/*
                Dropdown panel.
                CSS transition classes handle the open/close animation.
              */}
              <div
                class={[
                  "absolute right-0 mt-2 w-56 origin-top-right divide-y divide-[var(--border-divider)] rounded-2xl bg-[var(--bg-card)] shadow-lg ring-1 ring-black ring-opacity-5 focus:outline-none z-50 overflow-hidden",
                  // a touch of word/letter spacing so multi-word items breathe
                  "tracking-wide [word-spacing:0.12em]",
                  "transition-all duration-100 ease-out",
                  menuOpen.value
                    ? "opacity-100 scale-100 pointer-events-auto"
                    : "opacity-0 scale-95 pointer-events-none",
                ]}
                role="menu"
              >
                {/* Theme Selector */}
                <div class="py-1">
                  <div class="px-3 py-2 text-xs font-semibold text-[var(--text-secondary)]">
                    Theme
                  </div>
                  <button
                    onClick$={() => setTheme("light")}
                    class="group flex w-full items-center justify-between pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <div class="flex items-center">
                      <LuSun class="mr-2 h-5 w-5" aria-hidden="true" />
                      Light
                    </div>
                    {themeChoice.value === "light" && (
                      <LuCheck class="w-4 h-4 text-[var(--text-link)]" />
                    )}
                  </button>
                  <button
                    onClick$={() => setTheme("dark")}
                    class="group flex w-full items-center justify-between pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <div class="flex items-center">
                      <LuMoon
                        class="mr-2 h-5 w-5"
                        aria-hidden="true"
                      />
                      Dark
                    </div>
                    {themeChoice.value === "dark" && (
                      <LuCheck class="w-4 h-4 text-[var(--text-link)]" />
                    )}
                  </button>
                  <button
                    onClick$={() => setTheme("auto")}
                    class="group flex w-full items-center justify-between pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                    title="Light or dark, whichever your computer is set to"
                  >
                    <div class="flex items-center">
                      <LuSunMoon class="mr-2 h-5 w-5" aria-hidden="true" />
                      Auto
                    </div>
                    {themeChoice.value === "auto" && (
                      <LuCheck class="w-4 h-4 text-[var(--text-link)]" />
                    )}
                  </button>
                </div>

                {/* Navigation — grouped: identity/memory · models · settings.
                    Each group is its own div so the menu's divide-y draws a
                    line + spacing between them (matching the Theme divider). */}
                <div class="py-1">
                  <button
                    onClick$={async () => {
                      menuOpen.value = false;
                      await nav("/your-ais");
                    }}
                    class="group flex w-full items-center pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <LuBot class="mr-2 h-5 w-5" aria-hidden="true" />
                    Your AIs
                  </button>
                  <button
                    onClick$={async () => {
                      menuOpen.value = false;
                      await nav("/your-memory/");
                    }}
                    class="group flex w-full items-center pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <LuBrain class="mr-2 h-5 w-5" aria-hidden="true" />
                    Your Memory
                    {memoryUnseen.value > 0 && (
                      <span class="ml-auto rounded-full bg-[var(--bg-dropdown-hover)] px-2 py-0.5 text-xs text-[var(--text-dropdown)]" data-testid="menu-memory-unseen" title="Changes memory made by itself that you have not looked at">
                        {memoryUnseen.value}
                      </span>
                    )}
                  </button>
                </div>
                <div class="py-1">
                  <button
                    data-testid="menu-offline-models"
                    onClick$={() => {
                      menuOpen.value = false;
                      handleModelsClick$();
                    }}
                    class="group flex w-full items-center pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <LuDownload
                      class="mr-2 h-5 w-5"
                      aria-hidden="true"
                    />
                    Offline Models
                  </button>
                  <button
                    onClick$={async () => {
                      menuOpen.value = false;
                      await nav("/online-models");
                    }}
                    class="group flex w-full items-center pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <LuCloud class="mr-2 h-5 w-5" aria-hidden="true" />
                    Online Models
                  </button>
                </div>
                <div class="py-1">
                  <button
                    onClick$={async () => {
                      menuOpen.value = false;
                      await nav("/add-ons");
                    }}
                    class="group flex w-full items-center pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)] hover:text-[var(--text-primary)] transition-colors"
                    role="menuitem"
                  >
                    <LuPuzzle class="mr-2 h-5 w-5" aria-hidden="true" />
                    Add-ons
                  </button>
                </div>
                <div class="py-1">
                  <button
                    onClick$={async () => {
                      menuOpen.value = false;
                      await nav("/settings");
                    }}
                    class="group flex w-full items-center pl-3 pr-2 py-2 text-sm text-[var(--text-dropdown)] hover:bg-[var(--bg-dropdown-hover)]"
                    role="menuitem"
                  >
                    <LuSettings
                      class="mr-2 h-5 w-5"
                      aria-hidden="true"
                    />
                    Settings
                  </button>
                </div>
              </div>
            </div>
          </div>
        </div>

      </section>
      </>
    );
  }
);
