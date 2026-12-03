// What the skill panel beside the vault list shows.
export type DetailPane = "empty" | "loading" | "error" | "detail";

/** `failedFor` is the skill whose detail read failed last, if any. Its
 * error replaces the loading placeholder, which would otherwise stay. */
export function detailPane(selected: string | null, detail: unknown, failedFor: string | null): DetailPane {
  if (!selected) return "empty";
  if (detail) return "detail";
  return failedFor === selected ? "error" : "loading";
}

/** Whether choosing `clicked` again should read its detail again: only the
 * chosen skill whose read failed. Choosing it once more is how the panel
 * recovers, for example after its disk is back, without a new button. */
export function retriesDetail(selected: string | null, clicked: string, failedFor: string | null): boolean {
  return clicked === selected && failedFor === selected;
}
