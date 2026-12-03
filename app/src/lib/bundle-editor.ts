import type {Bundle} from "../bridge";

type SaveReport = {committed: boolean; warnings: string[]; diagnostic_codes?: string[]};

// The fields the bridge sends for a bundle (bridge.ts saveBundle).
function sentForm(bundle: Bundle) {
  return JSON.stringify([bundle.name, bundle.title, bundle.agents, bundle.skills.map(({id, role, group}) => [id, role, group ?? null])]);
}

/** Whether a preview answer still describes the bundle the editor holds now.
 * The confirm sends the bundle as it is then, with nothing binding it to the
 * preview, so a bundle changed while its preview was on its way stays
 * unpreviewed. */
export function previewMatches(sent: Bundle, current: Bundle): boolean {
  return sentForm(sent) === sentForm(current);
}

/** What the editor does once the confirmed save has answered. A commit with
 * warnings (its index refresh failed) keeps the dialog open with the notice
 * the bridge sent for it, instead of closing without a word. */
export function afterConfirm(report: SaveReport): {saved: boolean; close: boolean; codes: string[]} {
  const warned = report.committed && report.warnings.length > 0;
  return {saved: report.committed, close: !warned, codes: warned ? report.diagnostic_codes ?? [] : []};
}
