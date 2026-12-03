import type { ProviderStatus } from "../bridge";

/** Stop codes after which the user picks the next step (Claude or keywords);
 * the same list as `STOPS_THAT_ASK` in crates/core/src/classify.rs. */
export const STOPS_THAT_ASK = ["AGENT_AUTO_UNAVAILABLE", "AGENT_PI_UNAVAILABLE", "AGENT_CLAUDE_UNAVAILABLE", "PI_CONFIRMATION_REQUIRED", "AGENT_USAGE_LIMIT", "AGENT_CREDIT_EXHAUSTED", "AGENT_NOT_LOGGED_IN", "AGENT_MODEL_UNAVAILABLE"];

/** What a finished classification report tells the user about fallbacks. */
export type ReportItem = { id: string; classified_by: string; proposal_created: boolean; reason_code?: string; searched_locations?: string[] };

export type Outcome = {
  /** At least one skill got the keyword classification. */
  fallback: boolean;
  /** Every item fell back to keywords. */
  allFallback: boolean;
  /** The one cause shared by every fallback, shown once instead of per skill. */
  sharedReason?: string;
};

export function classificationOutcome(items: ReportItem[]): Outcome {
  const fallbacks = items.filter(item => item.classified_by === "keywords" && !item.proposal_created);
  const codes = new Set(fallbacks.map(item => item.reason_code));
  const [only] = codes;
  return {
    fallback: fallbacks.length > 0,
    allFallback: fallbacks.length > 0 && fallbacks.length === items.length,
    sharedReason: codes.size === 1 && only ? only : undefined,
  };
}

/** The cause to show next to one skill; empty when it is shown once above. */
export function itemReason(item: ReportItem, outcome: Outcome): string | undefined {
  if (item.classified_by !== "keywords" || item.proposal_created || outcome.sharedReason) return undefined;
  return item.reason_code;
}

/**
 * 02 (owner, 2026-12-02): «وافق وصنّف عبر Pi» after PI_CONFIRMATION_REQUIRED
 * resumes the remaining skills through Pi alone (core `pi_resume`; the
 * window sends a Pi confirmation only from that box). From then on the
 * window names Pi, not the `auto` order of the preview it reloads.
 */
export function windowAgent(previewAgent: string | undefined, piToken: string | undefined): string | undefined {
  return previewAgent === "auto" && piToken ? "pi" : previewAgent;
}

/** The approved resume starts by itself once its preview is loaded: the
 * approval box already named Pi, its provider and model, so there is no
 * second confirmation. Core still refuses a confirmation that changed. */
export function piResumeStarts(state: {approved: boolean; preview: boolean; loading: boolean; running: boolean}): boolean {
  return state.approved && state.preview && !state.loading && !state.running;
}

/** 03 (owner, 2026-12-02): whether the window says the descriptions are
 * approved after the run. It follows the setting core read for this preview
 * (`estimated_tokens.auto_approve`), which the start must still match, never
 * a value read when the window opened. */
export function approvesAfterRun(preview?: {agent?: string; estimated_tokens?: {auto_approve?: boolean}}): boolean {
  return preview?.agent !== "keywords" && preview?.estimated_tokens?.auto_approve === true;
}

/** A stop with one failed provider still has a reason to show. */
export function showProviderDetails(providers: ProviderStatus[], stopped: boolean): boolean {
  return providers.length > 1 || (stopped && providers.some(provider => provider.status === "failed" && !!provider.reason_code));
}

/**
 * 0.7 (owner, 2026-11-29): an unreviewed Pi on macOS may run isolated after
 * the user's confirmation. Core stops with PI_UNREVIEWED_CONFIRMATION_REQUIRED
 * and its fixed warning, which names the version; the window confirms that
 * exact version and nothing else.
 */
export function isolatedPiAsk(message: string, providers: ProviderStatus[]) {
  if (!providers.some(provider => provider.agent === "pi" && provider.reason_code === "PI_UNREVIEWED_CONFIRMATION_REQUIRED")) return;
  return isolatedPiVersion(message);
}

/** The version named by core's warning, for the Pi model list's own refusal
 * (an error with the code itself, not a classification stop). */
export function isolatedPiVersion(message: string) {
  const found = message.match(/\bPi (\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.+-]+)?) was not reviewed\. It runs isolated: /);
  return found ? {version: found[1]} : undefined;
}

/** The warning shown before an unreviewed Pi runs isolated (the proposal's wording). */
export const isolatedPiWarning = {
  ar: "هذا الإصدار لم يُراجع. يعمل معزولًا: لا يشغّل أوامر، ولا يكتب، ولا يقرأ خارج ملفاته. لكنه يقرأ بيانات دخولك إلى Pi ويستطيع إرسالها إلى عنوان المزوّد.",
  en: "This version was not reviewed. It runs isolated: it cannot run commands, write, or read outside its own files. But it reads your Pi sign-in data and can send it to the provider's address.",
} as const;

export function unreviewedPiVersion(message: string, providers: ProviderStatus[]) {
  if (!providers.some(provider => provider.agent === "pi" && provider.reason_code === "AGENT_VERSION_UNVERIFIED")) return;
  const versions = message.match(/\bPi (\d+\.\d+\.\d+(?:[-+][0-9A-Za-z.+-]+)?) is pending review; accepted versions: (\d+\.\d+\.\d+(?:, \d+\.\d+\.\d+)*)\./);
  if (versions) return {installed: versions[1], accepted: versions[2]};
}

/** What the vault screen does after a finished classification report:
 * "refresh" when the vault changed (a commit or an automatic approval), with
 * the saved notice and Undo; "reload" when the run only changed local skip
 * history, so the open skill panel shows the latest skip reason and time (or
 * none) while Undo stays as it was; otherwise "none". A run records each
 * skip, and removes the skip record of every skill in its items (core
 * classification_history::save), so a run with skips or items reloads.
 * "undone" after the user undid the run's automatic approval in the dialog:
 * core reverted that commit with a new one at HEAD, so the vault reloads and
 * Undo is no longer offered (it reverts HEAD, the revert itself). */
export function afterClassification(report: {committed: boolean; dry_run?: boolean; auto_approved?: unknown; skipped?: unknown[]; items?: unknown[]}, approvalUndone = false): "refresh" | "reload" | "undone" | "none" {
  if (approvalUndone) return "undone";
  if (report.committed || report.auto_approved) return "refresh";
  return report.skipped?.length || (!report.dry_run && report.items?.length) ? "reload" : "none";
}
