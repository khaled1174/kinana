// The Claude model and effort fields under "classification agent" (rc3,
// owner 2026-11-29). Pi never receives them: a Pi run builds its arguments
// from the Pi settings alone (crates/core/src/agent_runner/pi.rs, `arguments`)
// and classify.rs loads the Claude settings only for `claude` and `auto`. So
// with Pi chosen the fields are hidden, replaced by a line pointing to the Pi
// section, and the hidden fields neither block a classification nor change
// the saved Claude choice. Every other agent keeps the fields as before.

export type ClaudeChoice = {model: string; effort: string};

export type ClaudeFieldsState = {
  /** The Claude model and effort fields are on screen. */
  shown: boolean;
  /** "Full model name" is chosen and still empty: the save buttons wait. */
  incomplete: boolean;
  /** The screen differs from box.toml: the classify buttons wait for a save. */
  unsaved: boolean;
  /** What a save writes to `classification_claude`. */
  save: ClaudeChoice;
};

export function claudeFieldsShown(agent: string): boolean {
  return agent !== "pi";
}

export function claudeFieldsState(input: {
  agent: string;
  kind: string;
  claude: ClaudeChoice;
  saved: ClaudeChoice;
  configured: boolean;
}): ClaudeFieldsState {
  const {agent, kind, claude, saved, configured} = input;
  if (!claudeFieldsShown(agent)) {
    return {shown: false, incomplete: false, unsaved: false, save: {model: saved.model, effort: saved.effort}};
  }
  const model = claude.model.trim();
  const incomplete = kind === "custom" && !model;
  const unsaved = configured && (model !== saved.model || claude.effort !== saved.effort || incomplete);
  return {shown: true, incomplete, unsaved, save: {model, effort: claude.effort}};
}

/** The line that replaces the Claude fields when Pi is the agent. */
export const piModelNote = {
  ar: {text: "موديل Pi يُضبط في قسم «Pi — تجريبي».", link: "انتقل إلى القسم"},
  en: {text: "The Pi model is set in the “Pi — experimental” section.", link: "Go to the section"},
} as const;

/** The id of the Pi section, the target of the note's link. */
export const PI_SECTION_ID = "pi-settings";
