// The search box applies its text to the catalog filter after a pause. When
// the text already matches, the filter object must stay the same: a new but
// equal object reloaded the catalog 180 ms after the vault appeared and after
// each language switch, briefly dimming its buttons (Mac gallery review,
// 2026-11-27).
export function withQuery<T extends {query: string}>(filter: T, query: string): T {
  return filter.query === query ? filter : {...filter, query};
}

// V1 (0.6): the vault filters by several categories at once, as a union.
// The catalog command keeps its single `category` field (no new JSON field),
// so the screen asks it for every category and applies the chosen ones here,
// after the agent, audit, state, favorite and search filters the core applied.
export type CategoryOption = {name: string; count: number};

/** How many skills of `items` each category holds. */
export function categoryCounts(items: readonly {skill: {category: string}}[]): Map<string, number> {
  const counts = new Map<string, number>();
  for (const {skill} of items) counts.set(skill.category, (counts.get(skill.category) ?? 0) + 1);
  return counts;
}

/** The configured categories in their order, then any other category a skill
 * holds, by name; each with its number of skills in the vault. */
export function categoryOptions(configured: readonly string[], counts: ReadonlyMap<string, number>): CategoryOption[] {
  const known = new Set(configured);
  const extra = [...counts.keys()].filter(name => !known.has(name)).sort();
  return [...configured, ...extra].map(name => ({name, count: counts.get(name) ?? 0}));
}

/** The chosen categories with `name` added, or removed when it was chosen. */
export function toggleCategory(selected: readonly string[], name: string): string[] {
  return selected.includes(name) ? selected.filter(item => item !== name) : [...selected, name];
}

/** The items in any of the chosen categories; every item when none is chosen.
 * The same array comes back when nothing is chosen, so nothing re-renders. */
export function withCategories<T extends {skill: {category: string}}>(items: readonly T[], selected: readonly string[]): readonly T[] {
  if (!selected.length) return items;
  const chosen = new Set(selected);
  return items.filter(item => chosen.has(item.skill.category));
}

type ActiveFilter = {query: string; category: string | null; audit: string | null; agent: string | null; state: string | null; pinned: boolean};

/** Whether the rows of the whole catalog already answer `filter`: it holds only
 * favorites, an audit level or a state, each a value the core puts on every row.
 * Search and agent are matched by the core, and so are automatic approvals, whose
 * history it can fail to read. */
export function answeredByFacts(filter: ActiveFilter): boolean {
  return !filter.query && !filter.category && !filter.agent && filter.state !== "auto_unreviewed";
}

/** The rows whose own values are the chosen ones, in the core's order. */
export function withFacts<T extends {skill: {pinned: boolean; audit_level: string}; state: string}>(items: readonly T[], filter: ActiveFilter): T[] {
  return items.filter(({skill, state}) => (!filter.pinned || skill.pinned)
    && (!filter.audit || skill.audit_level === filter.audit) && (!filter.state || state === filter.state));
}

/** Whether any filter or search narrows the list. */
export function filtersActive(filter: ActiveFilter, query: string, selected: readonly string[]): boolean {
  return selected.length > 0 || !!query || !!filter.query || !!filter.category || !!filter.audit || !!filter.agent || !!filter.state || filter.pinned;
}

/** What an empty list says: an empty vault, or no match for the filters, with
 * the chosen categories named and a way to remove every filter. */
export function emptyListState(total: number, filter: ActiveFilter, query: string, selected: readonly string[]):
  {kind: "empty-vault"} | {kind: "no-results"; categories: readonly string[]; clearable: boolean} {
  if (!total) return {kind: "empty-vault"};
  return {kind: "no-results", categories: selected, clearable: filtersActive(filter, query, selected)};
}

/** The catalog rows to list for `filter`, given the filter the catalog was
 * last read for. While a read runs the earlier rows stay (the screen disables
 * them). Once a read for a new search or filter has failed they no longer
 * match what the toolbar shows, so none is listed and none can be chosen. */
const noItems: readonly never[] = [];
export function listedItems<T>(items: readonly T[], readFor: unknown, filter: unknown, loading: boolean): readonly T[] {
  return loading || readFor === filter ? items : noItems;
}

// The catalog state filter. `auto_unreviewed` (KIN-27, owner 2026-12-04):
// descriptions approved automatically and not reviewed since, whatever the
// other state.
export const STATE_FILTERS = ["pending", "proposal", "approved", "original", "auto_unreviewed"];
