// How the app looks: the theme a person chose (light, dark, or whatever
// their computer is set to) and the highlight color of hovers, active
// fields and slider handles. Both are kept in this browser's storage and
// put on the page's root before the first paint (see root.tsx).

export type ThemeChoice = "light" | "dark" | "auto";
export type ShownTheme = "light" | "dark";

const THEME_KEY = "theme";
const HIGHLIGHT_KEY = "highlight";

/** A stored value, read as a choice. Nothing stored is "auto". */
export function themeChoiceFrom(stored: string | null): ThemeChoice {
  return stored === "light" || stored === "dark" ? stored : "auto";
}

/** The theme to show for a choice, given whether the computer is set to dark. */
export function shownTheme(choice: ThemeChoice, computerIsDark: boolean): ShownTheme {
  if (choice === "auto") return computerIsDark ? "dark" : "light";
  return choice;
}

const DARK_QUERY = "(prefers-color-scheme: dark)";

export function computerIsDark(): boolean {
  try {
    return window.matchMedia(DARK_QUERY).matches;
  } catch {
    return true;
  }
}

/** Calls back when the computer changes between light and dark. Returns the stop. */
export function watchComputerTheme(changed: (dark: boolean) => void): () => void {
  try {
    const q = window.matchMedia(DARK_QUERY);
    const on = (e: MediaQueryListEvent) => changed(e.matches);
    q.addEventListener("change", on);
    return () => q.removeEventListener("change", on);
  } catch {
    return () => {};
  }
}

export function storedThemeChoice(): ThemeChoice {
  try {
    return themeChoiceFrom(localStorage.getItem(THEME_KEY));
  } catch {
    return "auto";
  }
}

export function storeThemeChoice(choice: ThemeChoice) {
  try {
    localStorage.setItem(THEME_KEY, choice);
  } catch {
    /* storage is off: the choice lasts for this run */
  }
}

/** The highlights, in the order shown. `swatch` paints the round sample. */
export const HIGHLIGHTS = [
  { id: "ocean", label: "Ocean blue", swatch: "linear-gradient(135deg, #0284c7, #38bdf8, #a5b4fc)" },
  { id: "blue-purple", label: "Blue purple", swatch: "linear-gradient(135deg, #3b82f6, #818cf8, #c084fc)" },
  { id: "cyan", label: "Cyan", swatch: "linear-gradient(135deg, #0e7490, #22d3ee, #a5f3fc)" },
  { id: "emerald", label: "Emerald", swatch: "linear-gradient(135deg, #059669, #34d399, #6ee7b7)" },
  { id: "sunset", label: "Sunset", swatch: "linear-gradient(135deg, #f97316, #fbbf24, #ec4899)" },
  { id: "cyberpunk", label: "Cyberpunk", swatch: "linear-gradient(135deg, #22d3ee, #a78bfa, #ec4899)" },
  { id: "rainbow", label: "Rainbow", swatch: "linear-gradient(135deg, #f472b6, #fbbf24, #66ce7c, #60a5fa, #c882fa)" },
] as const;

export type HighlightId = (typeof HIGHLIGHTS)[number]["id"];

export function highlightFrom(stored: string | null): HighlightId {
  return HIGHLIGHTS.some((h) => h.id === stored) ? (stored as HighlightId) : "ocean";
}

export function storedHighlight(): HighlightId {
  try {
    return highlightFrom(localStorage.getItem(HIGHLIGHT_KEY));
  } catch {
    return "ocean";
  }
}

/** Shows a highlight now and keeps it for the next start. */
export function setHighlight(id: HighlightId) {
  document.documentElement.dataset.highlight = id;
  try {
    localStorage.setItem(HIGHLIGHT_KEY, id);
  } catch {
    /* storage is off: the pick lasts for this run */
  }
}
