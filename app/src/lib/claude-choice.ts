// The Claude model and effort fields under "classification agent" (rc3,
// owner 2026-11-29). Pi never receives them: a Pi run builds its arguments
// from the Pi settings alone (crates/core/src/agent_runner/pi.rs, `arguments`)
// and classify.rs loads the Claude settings only for `claude` and `auto`. So
// with Pi chosen the fields are hidden, replaced by Pi's own provider and
// model pickers (0.7 item 2, lib/pi-choice.ts) and a button to the Pi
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

/** The line under Pi's provider and model pickers when Pi is the agent
 * (0.7 item 2: the pickers are here now; the other Pi settings are not). */
export const piModelNote = {
  ar: {text: "باقي إعدادات Pi في قسم «Pi — تجريبي».", link: "انتقل إلى القسم"},
  en: {text: "Pi's other settings are in the “Pi — experimental” section.", link: "Go to the section"},
} as const;

/** The id of the Pi section, the target of the note's button. */
export const PI_SECTION_ID = "pi-settings";

// 0.7 item 1 (owner, 2026-11-30): "Go to the section" is a native
// <button type="button"> styled as a link, so Enter and Space work. The
// browser turns Enter and Space on a button into a click, but WebDriver's
// Enter on the rc3 link sent a keydown and no click; the keydown is handled
// here too, and its default is prevented so the browser neither adds a
// second click nor scrolls the page on Space. Going twice lands in the same
// place, so a browser that still clicks changes nothing. No href: the URL
// hash never changes.

/** The part of the Pi section the button needs: scroll it, focus its heading. */
export type SectionLike = {
  scrollIntoView(options: {block: "start"; behavior: "auto" | "smooth"}): void;
  querySelector(selector: "h2"): {focus(options: {preventScroll: boolean}): void} | null;
};

/** The keys that press a button: Enter and Space ("Spacebar" in old engines). */
export function isActivationKey(key: string | undefined): boolean {
  return key === "Enter" || key === " " || key === "Spacebar";
}

/** Scrolls the section into view and moves focus to its heading. */
export function goToSection(section: SectionLike | null, reducedMotion: boolean): boolean {
  if (!section) return false;
  section.scrollIntoView({block: "start", behavior: reducedMotion ? "auto" : "smooth"});
  section.querySelector("h2")?.focus({preventScroll: true});
  return true;
}

type SectionEvent = {preventDefault(): void};
type SectionKeyEvent = SectionEvent & {key?: string};

/** onClick and onKeyDown for the button: click, Enter and Space go to the
 * section; every other key keeps its default and does nothing here. */
export function sectionButtonHandlers(find: () => SectionLike | null, reducedMotion: () => boolean) {
  const go = (event: SectionEvent) => {
    event.preventDefault();
    goToSection(find(), reducedMotion());
  };
  return {
    onClick: go,
    onKeyDown: (event: SectionKeyEvent) => {
      if (isActivationKey(event.key)) go(event);
    },
  };
}
