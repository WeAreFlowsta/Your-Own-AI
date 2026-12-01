// What was measured for a model file, in the words a model card's details
// show. The figures ship with the app (the same ones routing goes by);
// a model nobody measured has no lines.

export interface Measured {
  file: string;
  /** The harder questions of our own set. */
  questions: { right: number; of: number } | null;
  /** Questions about a made-up history, answered from what memory found. */
  answers: { asked: number; right: number; wrong: number; missed: number } | null;
  /** Project tasks where it called the tool the task needs. */
  project: { right: number; of: number } | null;
  /** The memory work it is trusted with. */
  memory: { keep: boolean; close: boolean; tidy: boolean } | null;
}

export function measuredLines(m: Measured | undefined): { label: string; value: string }[] {
  if (!m) return [];
  const lines: { label: string; value: string }[] = [];
  if (m.questions) lines.push({ label: "Harder questions", value: `${m.questions.right} of ${m.questions.of} right` });
  if (m.answers) {
    const wrong = m.answers.wrong === 0 ? "none wrong" : `${m.answers.wrong} wrong`;
    lines.push({ label: "Answers from your conversations", value: `${m.answers.right} of ${m.answers.asked} right, ${wrong}` });
  }
  if (m.project) lines.push({ label: "Project tasks", value: `${m.project.right} of ${m.project.of}` });
  if (m.memory) {
    const does = [m.memory.keep && "keeping", m.memory.close && "closing conversations", m.memory.tidy && "tidying"].filter(Boolean) as string[];
    lines.push({ label: "Memory work it does", value: does.length ? does.join(", ") : "left to another model" });
  }
  return lines;
}
