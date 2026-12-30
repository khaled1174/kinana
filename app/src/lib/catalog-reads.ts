import type {Catalog, Filter} from "../bridge";

// Which catalog the vault screen asks the core for, and which reply answers
// the filters it shows. The core decides every fact about a skill (`pinned`,
// `audit_level`, `state`, `auto_approved_unreviewed`); favorites, audit and
// state only choose rows by them, as the categories do. Text search and the
// agent filter are always answered by the core.

/** A reply of the core: what was asked, after which edit, and in which order. */
export type CatalogRead = {catalog: Catalog; asked: Filter; revision: number; order: number};
/** The last reply for every skill, and the last one for a search or an agent. */
export type HeldReads = {whole?: CatalogRead; narrow?: CatalogRead};

const AUTO_UNREVIEWED = "auto_unreviewed";
const HISTORY_UNAVAILABLE = "AUTO_APPROVAL_HISTORY_UNAVAILABLE";

export function isWhole(asked: Filter): boolean {
  return !asked.query && !asked.category && !asked.agent && !asked.audit && !asked.state && !asked.pinned;
}

function sameAsk(a: Filter, b: Filter): boolean {
  return a.query === b.query && a.category === b.category && a.agent === b.agent && a.state === b.state;
}

/** The filter to send for `filter`: without the parts the rows answer. When
 * the approval history cannot be read, a plain list only leaves every skill
 * unmarked, while a list of the automatic approvals is an error. That state
 * is therefore left to the core unless the list of every skill has the marks. */
export function askedOfCore(filter: Filter, whole: Catalog | undefined): Filter {
  const asked = {...filter, audit: null, state: null, pinned: false};
  if (filter.state !== AUTO_UNREVIEWED) return asked;
  const marked = isWhole(asked) && whole && !whole.warnings.some(warning => warning.startsWith(HISTORY_UNAVAILABLE));
  return marked ? asked : {...asked, state: filter.state};
}

/** The requests for one filter or edit. The totals need every skill once per
 * edit; when that is what the list asks for too, it is a single request. */
export function catalogRequests(asked: Filter, revision: number, wholeAskedAt: number | undefined, whole: Filter): Filter[] {
  return isWhole(asked) || wholeAskedAt === revision ? [asked] : [asked, whole];
}

/** The replies to keep once `read` arrives. One asked before the last edit or
 * vault change, for an earlier search, or before the reply held is dropped. */
export function takeRead(held: HeldReads, read: CatalogRead, wanted: {asked: Filter; revision: number}): HeldReads {
  if (read.revision !== wanted.revision) return held;
  const slot = isWhole(read.asked) ? "whole" : "narrow";
  if (slot === "narrow" && !sameAsk(read.asked, wanted.asked)) return held;
  const previous = held[slot];
  return previous && previous.order > read.order ? held : {...held, [slot]: read};
}

/** The reply that answers `asked` since the last edit, if one has arrived. */
export function answerFor(held: HeldReads, asked: Filter, revision: number): CatalogRead | undefined {
  const read = isWhole(asked) ? held.whole : held.narrow;
  return read && read.revision === revision && sameAsk(read.asked, asked) ? read : undefined;
}

/** The rows with the facts that favorites, audit and state ask for, in the
 * core's order; the same array when none is set. */
export function withFacts(items: Catalog["items"], filter: Filter): Catalog["items"] {
  if (!filter.pinned && !filter.audit && !filter.state) return items;
  return items.filter(({skill, state, auto_approved_unreviewed}) =>
    (!filter.pinned || skill.pinned)
    && (!filter.audit || skill.audit_level === filter.audit)
    && (!filter.state || (filter.state === AUTO_UNREVIEWED ? auto_approved_unreviewed === true : state === filter.state)));
}
