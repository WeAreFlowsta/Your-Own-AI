/**
 * Settings > Routing, "Where each job runs": the jobs, and how one choice
 * for a job is kept. A job's choice is "" (Recommended), "device" (this
 * computer), "server" (the person's own server), "lead" (a project
 * helper uses the lead's model) or an online model's id.
 *
 * Two settings hold it, both mirrored to the store the router reads
 * (src-tauri/src/router.rs, `Job` and `OnlinePicks`): the job's place key
 * ("device", "server", "lead") and its online pick key (a model id).
 */
export type JobId = "everyday" | "hard" | "fresh" | "lead" | "reading" | "hands" | "plan" | "review";

export interface JobDef {
  id: JobId;
  group: "chat" | "projects";
  label: string;
  hint: string;
  /** Holds "device", "server" or "lead". Absent: the job only runs online. */
  placeKey?: string;
  /** Holds an online model's id. Absent: the job has no online pick of its own. */
  onlineKey?: string;
  /** Which online models are offered. */
  models: "chat" | "search" | "tools" | "none";
  /** A project helper: "The lead's model" is offered. */
  helper?: boolean;
}

export const JOBS: JobDef[] = [
  { id: "everyday", group: "chat", label: "Everyday questions", hint: "Most questions", placeKey: "routingPlaceEveryday", onlineKey: "routingOnlineEveryday", models: "chat" },
  { id: "hard", group: "chat", label: "Hard questions", hint: "Deep reasoning, tricky code, complex math", placeKey: "routingPlaceHard", onlineKey: "routingOnlineHard", models: "chat" },
  { id: "fresh", group: "chat", label: "Needs current information", hint: "Searches the live web and cites its sources", onlineKey: "routingOnlineFresh", models: "search" },
  { id: "lead", group: "projects", label: "Leading the work", hint: "Plans, decides each step and checks the result", placeKey: "routingPlaceLead", onlineKey: "routingOnlineAgent", models: "tools" },
  { id: "reading", group: "projects", label: "Reading and searching", hint: "Finds and reads files for the lead", placeKey: "routingPlaceReading", models: "none", helper: true },
  { id: "hands", group: "projects", label: "Changing files, builds and tests", hint: "Does the steps the lead hands over", placeKey: "routingPlaceHands", models: "none", helper: true },
  { id: "plan", group: "projects", label: "Writing a plan first", hint: "When you ask for a plan before any change", onlineKey: "routingOnlinePlanning", models: "tools" },
  { id: "review", group: "projects", label: "Reviewing changes", hint: "Another model checks finished work, when you ask. Nothing goes online unless you choose an online model", placeKey: "routingPlaceReview", onlineKey: "routingOnlineReview", models: "chat" },
];

export const PLACES = ["device", "server", "lead"];

/** Every setting the job list writes. */
export const JOB_KEYS: string[] = JOBS.flatMap((j) => [j.placeKey, j.onlineKey].filter((k): k is string => !!k));

/** A job's choice from its two settings: a place wins over an online pick. */
export function choiceOf(place: string | null | undefined, online: string | null | undefined): string {
  if (place && PLACES.includes(place)) return place;
  return online || "";
}

/** What choosing `choice` for a job writes: setting → value ("" clears it). */
export function writesFor(job: JobDef, choice: string): Record<string, string> {
  const out: Record<string, string> = {};
  const isPlace = PLACES.includes(choice);
  if (job.placeKey) out[job.placeKey] = isPlace ? choice : "";
  // Recommended clears the online pick too; a place leaves it as it was.
  if (job.onlineKey && !isPlace) out[job.onlineKey] = choice;
  return out;
}

/**
 * The two switches from before the job list, carried into it once:
 * "Keep whole project sessions on this device" becomes the lead on this
 * computer, and "Do project work on this device" turned off becomes the
 * helpers on the lead's model. A job the person already chose for is left.
 */
export function carriedOver(old: { thrifty: string | null; helpers: string | null; lead: string | null; reading: string | null; hands: string | null }): Record<string, string> {
  const out: Record<string, string> = {};
  if (old.thrifty === "1") {
    if (!old.lead) out.routingPlaceLead = "device";
    out.routingProjectThrifty = "0";
  }
  if (old.helpers === "0") {
    if (!old.reading) out.routingPlaceReading = "lead";
    if (!old.hands) out.routingPlaceHands = "lead";
    out.routingProjectDeviceSubagents = "1";
  }
  return out;
}

/** How many of the shown jobs are not on Recommended. */
export function changedJobs(choices: Record<string, string>, shown: JobId[]): number {
  return shown.filter((id) => !!choices[id]).length;
}

/** The line under a job that is on Recommended. */
export function recommendedLine(
  job: JobId,
  v: { entitled: boolean; dial: string; rec: (slot: string) => string; server: boolean },
): string {
  switch (job) {
    case "everyday":
      if (!v.entitled) return "The best model here for each question";
      if (v.dial === "hard" || v.dial === "local") return "Your own hardware";
      return `${v.rec("everyday")} online, or your own hardware when it is ${v.dial === "balanced" ? "as good" : "better"}`;
    case "hard":
      if (!v.entitled) return "The best model here for each question";
      return v.dial === "local" ? "Your own hardware" : `${v.rec("hard_general")}, online`;
    case "fresh":
      return `${v.rec("fresh")}. Only models that can search are listed`;
    case "lead":
      if (v.entitled) return `${v.rec("agent")}, online`;
      return v.server ? "The stronger of this computer and your server" : "The best model here for agent work";
    case "reading":
    case "hands":
      return v.entitled ? "Your own hardware when a model there can, else the lead's model" : "The best model here for it";
    case "plan":
      return "The model that leads";
    case "review":
      return "Another model on this computer when one is able, else the same one afresh";
  }
}

/** The line under a job the person put somewhere. */
export function chosenLine(job: JobDef, choice: string): string {
  if (choice === "device") return "Free and private";
  if (choice === "server") {
    if (job.helper) return "If the server stops answering, the lead takes over";
    if (job.id === "review") return "Your server checks the work, wherever it was done";
    if (job.id === "lead") return "If the server stops answering, this computer leads when it can";
    return "If the server stops answering, this computer answers";
  }
  if (choice === "lead") return "The same model as the lead";
  if (job.id === "review") return "Online: the changed lines are sent to it";
  return job.id === "fresh" ? "Searches the live web" : "Online";
}
