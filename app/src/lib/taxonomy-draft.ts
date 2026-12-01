import type { Config, Definitions } from "../bridge";
// One edit of a definition. An empty text or the default text means "use the default".
export function setDefinition(draft:Definitions, kind:"categories"|"stacks"|"stages", value:string, text:string, fallback:string|null):Definitions {
  const table={...(draft[kind]??{})};
  if(!text.trim()||text===fallback)delete table[value];else table[value]=text;
  return {...draft,[kind]:table};
}
// The rules text area holds one rule per line; the defaults are sent as "no change".
export function setRules(draft:Definitions, text:string, defaults:string[]):Definitions {
  const rules=text.split("\n").map(line=>line.trim()).filter(Boolean);
  const same=rules.length===defaults.length&&rules.every((rule,i)=>rule===defaults[i]);
  const next={...draft};
  if(same)delete next.rules;else next.rules=rules;
  return next;
}
// Keep the exact input while its whitespace differs from the one-rule-per-line display.
export function editRules(draft: Definitions, text: string, defaults: string[]) {
  const definitions = setRules(draft, text, defaults);
  const canonical = (definitions.rules ?? defaults).join("\n");
  return {definitions, rulesText: text === canonical ? null : text};
}

export function restoreRules(draft:Definitions):Definitions {const next={...draft};delete next.rules;return next;}

export function taxonomyDraftChanged(categories: string[], draft: Definitions, config: Pick<Config, "categories" | "definitions">): boolean {
  const saved = config.definitions ?? {};
  if (JSON.stringify(categories) !== JSON.stringify(config.categories) ||
      JSON.stringify(draft.rules ?? null) !== JSON.stringify(saved.rules ?? null)) return true;

  return (["categories", "stacks", "stages"] as const).some(kind => {
    const current = draft[kind] ?? {};
    const original = saved[kind] ?? {};
    const entries = Object.entries(current);
    return entries.length !== Object.keys(original).length ||
      entries.some(([key, text]) => !Object.hasOwn(original, key) || original[key] !== text);
  });
}
