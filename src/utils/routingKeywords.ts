/**
 * Keyword lists shared by the free pre-gates: the report/code turn-mode
 * hint (turnModeClassifier) and the routing task/difficulty gate
 * (routingTaskClassifier). One list, so the hint and the gate can never
 * disagree on what code looks like.
 */
export const CODE_KW = [
  "code", "function", "bug", "debug", "error", "exception", "compile", "script",
  "program", "implement", "refactor", "snippet", "fix this", "rewrite this",
  "api", "regex", "algorithm", "stack trace", "syntax", "variable",
  "python", "javascript", "typescript", "rust", "java", "c++", "sql", "html",
  "css", "git", "terminal", "shell", "npm", "docker", "class ", "def ", "import ",
];
export const MATH_KW = [
  "calculate", "equation", "integral", "derivative", "solve for", "math",
  "probability", "matrix", "algebra", "geometry", "theorem", "factor", "prime",
  "percentage", "compute ",
];
export const REASONING_KW = [
  "step by step", "step-by-step", "reason", "analyze", "analyse", "plan ",
  "strategy", "logic", "prove", "deduce", "trade-off", "tradeoff", "compare ",
  "pros and cons", "figure out", "work out", "puzzle", "design ", "architect",
  "optimize", "optimise",
];

/**
 * Whether the message holds one of the list's words, at the START of a word.
 * A bare substring test read "capital" as "api", "digit" as "git" and
 * "trust" as "rust": a plain question about a capital city went to the
 * report/code judge and was given the code task for routing (2026-12-09).
 * The end is left open, so "bugs", "debugging" and "github" still count.
 */
export function hasKeyword(message: string, list: readonly string[]): boolean {
  const m = ` ${message.toLowerCase()} `;
  return list.some((k) => {
    for (let i = m.indexOf(k); i !== -1; i = m.indexOf(k, i + 1)) {
      if (!/[a-z0-9]/.test(m[i - 1] ?? " ")) return true;
    }
    return false;
  });
}

/** Words by which a message leans on the reply before it. */
const LEANS_BACK = [
  "it", "its", "that", "this", "these", "those", "them", "they", "more", "further", "deeper", "expand", "continue",
  "elaborate", "section", "part", "above", "report", "again", "shorter", "longer", "rewrite", "redo",
  "same", "also", "another", "next", "previous", "first", "second", "third", "last", "summar", "detail", "example",
  "you wrote", "you said", "you mention", "why", "how so", "what about",
];

/**
 * A short one-line question that leans on nothing said before: after a
 * report it is a new, plain question, and is not put to the report/code
 * judge. A small model asked whether "Who wrote Pride and Prejudice?"
 * continues the report before it answered yes five times of five
 * (2026-12-09). Anything that could lean back still goes to the judge.
 */
export function isNewPlainQuestion(message: string): boolean {
  const m = message.trim();
  if (!m.endsWith("?") || m.includes("\n") || m.split(/\s+/).length > 20) return false;
  // Opening with "And ...", "So ..." or "But ..." carries on from the reply too.
  if (/^(and|so|but|then|or)\b/i.test(m)) return false;
  return !hasKeyword(m, LEANS_BACK);
}
