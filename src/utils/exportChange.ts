/** One change as a file to hand to somebody: who, which AI and model, which
 *  files with their fingerprints, what was given, allowed and checked. It
 *  says what the app recorded, and no more. The question's words are in it
 *  only when the person says so; a path is never the computer's full one. */
import { saveExport, slug, type ExportResult } from "./exportConversation.ts";
import { markdownToPlainText } from "./plainText.ts";
import { allowedBy, checkAfter, workedBy, type FileChanged, type TurnShown } from "./projectHistory.ts";
import { keptReview, reviewLines } from "./review.ts";

export interface ChangeExport {
  includeAsked?: boolean;
  format?: "md" | "txt";
}

/** A command with the person's own folder in it does not carry their name. */
const withoutName = (command: string) => command.replace(/(\/(home|Users)\/|[A-Za-z]:\\Users\\)[^/\\\s"']+/g, "~");

const WAYS = { edited: "edited", during: "changed while the AI worked" } as const;

export function changeToMarkdown(c: FileChanged, turn: TurnShown, project: string, nameOf: (file: string) => string, options: ChangeExport = {}, signed = false): string {
  const r = turn.record;
  const print = (p: string | null, none: string) => (p ? (p.startsWith("size:") ? `${p.slice(5)} bytes, too large to fingerprint` : `\`${p}\``) : none);
  const out = [
    `# A change in ${project}`,
    "",
    `- **When:** ${new Date(c.at / 1000).toISOString()} (this computer's clock)`,
    `- **Done by:** ${c.aiName}${r?.ai ? `, AI key \`${r.ai}\`` : ""}`,
    `- **Done for:** ${r?.person ? `identity \`${r.person}\`` : "a person without a connected identity"}`,
    `- **Model:** ${workedBy(turn.model, nameOf)}${turn.modelHash ? `, model file SHA-256 \`${turn.modelHash}\`` : ""}`,
    `- **Record:** \`${c.reply}\` in conversation \`${c.conversation}\``,
    ...(c.undone ? ["- **Afterward:** the person undid it"] : []),
    "",
    options.includeAsked ? `**Asked:** ${turn.asked || "not known"}` : "_What was asked is left out of this file._",
    "",
    "## Files",
    "",
  ];
  for (const f of r?.files ?? []) {
    const allowed = allowedBy(turn, f.path);
    const was = r!.start === false && !f.was ? "not known" : print(f.was, "the file was not there");
    out.push(`### ${f.path}`, "", `- **How:** ${WAYS[f.how] ?? f.how}${f.lines ? `, +${f.lines[0]} -${f.lines[1]} lines` : ""}`, `- **SHA-256 before:** ${was}`, `- **SHA-256 after:** ${print(f.now, "the file was deleted")}`);
    if (allowed) out.push(`- **Allowed by:** ${allowed.replace(/\bYou\b/g, "The person")}`);
    out.push("");
  }
  if (r && !r.complete) out.push("_The list is not complete: there were more files than are looked at, or some could not be read._", "");
  if (r?.copy) out.push("_Done in a copy of the project and brought in afterward. A file the person had changed too can differ from the fingerprint above._", "");
  out.push("## Instructions given", "", ...(r?.instructions?.length ? r.instructions.map((i) => `- ${i.name}: ${i.count} ${i.count === 1 ? "instruction" : "instructions"}, SHA-256 \`${i.print}\``) : ["None."]), "");
  const check = checkAfter(turn.steps);
  if (check) out.push("## Check afterward", "", `\`${withoutName(check.command)}\` ${check.passed ? "passed" : "did not pass"}.`, "");
  const review = keptReview(turn.review);
  if (review) out.push(...reviewLines(review), "");
  out.push(
    "---",
    "",
    `_This is what Your Own AI recorded when the work was done. A file can be compared with it by its SHA-256. It does not say that the instructions were followed.${signed ? " This exact file is signed with the owner's Flowsta identity on the Sign It network: check it at flowsta.com/sign-it." : ""}_`,
    "",
  );
  return out.join("\n");
}

export function exportChange(c: FileChanged, turn: TurnShown, project: string, nameOf: (file: string) => string, options: ChangeExport, sign: boolean): Promise<ExportResult> {
  const txt = options.format === "txt";
  const when = new Date(c.at / 1000).toISOString().slice(0, 16).replace(/[T:]/g, "-");
  const file = (signed?: boolean) => {
    const md = changeToMarkdown(c, turn, project, nameOf, options, signed);
    return txt ? markdownToPlainText(md) : md;
  };
  return saveExport(`yoai-change-${slug(project)}-${when}.${txt ? "txt" : "md"}`, file, sign ? "Your Own AI change record" : null);
}
