// Which agent a classification runs with, and what the screens say about it
// (rc4, owner 2026-11-30, KIN-19).
//
// The classify buttons and the classify window always run the agent saved in
// box.toml (app/src-tauri/src/bridge.rs, `chosen_agent`), never what the
// settings page shows before a save. In rc3 the page could show Pi chosen and
// enabled, unsaved, while «تصنيف جميع المهارات» ran the saved Claude, and the
// window said "Claude Code limits" whatever the agent. The rules:
//   - no silent switch: while the agent or the Pi settings on screen differ
//     from the saved ones, the classify buttons wait for a save and say which
//     agent is saved;
//   - the window names the agent that will run and where the choice came
//     from; "Claude" appears only when Claude can run;
//   - turning Pi on makes it available only; the agent comes from
//     «وكيل التصنيف», with a button to make Pi the agent.

export type PiChoice = {enabled: boolean; provider: string; model: string; thinking: string; account: string};

export type AgentChoiceState = {
  /** The agent or the Pi settings on screen are not saved yet. */
  unsaved: boolean;
  /** What is unsaved, for the line under the classify buttons. */
  unsavedParts: Array<"agent" | "pi">;
};

function samePi(a: PiChoice, b: PiChoice): boolean {
  return a.enabled === b.enabled && a.provider === b.provider && a.model === b.model && a.thinking === b.thinking && a.account === b.account;
}

export function agentChoiceState(input: {agent: string; savedAgent: string; pi: PiChoice; savedPi: PiChoice; configured: boolean}): AgentChoiceState {
  const {agent, savedAgent, pi, savedPi, configured} = input;
  if (!configured) return {unsaved: false, unsavedParts: []};
  const unsavedParts: Array<"agent" | "pi"> = [];
  if (agent !== savedAgent) unsavedParts.push("agent");
  if (!samePi(pi, savedPi)) unsavedParts.push("pi");
  return {unsaved: unsavedParts.length > 0, unsavedParts};
}

type Locale = "ar" | "en";
const lang = (locale: string): Locale => (locale === "ar" ? "ar" : "en");

/** The agent's name as the settings list shows it. */
export function agentName(agent: string, locale: string): string {
  const ar = lang(locale) === "ar";
  switch (agent) {
    case "claude": return "Claude";
    case "pi": return ar ? "Pi — تجريبي" : "Pi — experimental";
    case "auto": return ar ? "تلقائي" : "Automatic";
    case "keywords": return ar ? "الكلمات المفتاحية" : "Keywords";
    case "codex": return "Codex";
    default: return agent;
  }
}

/** The line under the classify buttons while a choice is unsaved. */
export function unsavedAgentText(savedAgent: string, locale: string): string {
  const name = agentName(savedAgent, locale);
  return lang(locale) === "ar"
    ? `لم يُحفظ اختيار الوكيل أو إعدادات Pi بعد، والتصنيف يستخدم المحفوظ: ${name}. احفظ أولًا ليُستخدم ما تراه.`
    : `The agent or the Pi settings are not saved yet; classification uses the saved agent: ${name}. Save first to use what you see.`;
}

/** Where the window's agent came from. */
export type AgentSource = "settings" | "window";

/**
 * The window's "Agent:" line. `pi` is whether Pi is enabled in the saved
 * settings, which decides what `auto` can fall back to.
 */
export function agentLine(agent: string, source: AgentSource, piEnabled: boolean, locale: string): string {
  const ar = lang(locale) === "ar";
  const from = source === "window"
    ? (ar ? "من اختيارك في هذه النافذة" : "your choice in this window")
    : (ar ? "من إعداد وكيل التصنيف" : "from the classification agent setting");
  let name = agentName(agent, locale);
  if (agent === "auto") name = piEnabled
    ? (ar ? "تلقائي — Claude أولًا، ثم Pi بموافقتك إن لزم" : "Automatic — Claude first, then Pi with your approval if needed")
    : (ar ? "تلقائي — Claude أولًا، ثم الكلمات المفتاحية" : "Automatic — Claude first, then keywords");
  return ar ? `الوكيل: ${name} (${from})` : `Agent: ${name} (${from})`;
}

/** Whether Claude may run with this agent; only then does the window name Claude or its limits. */
export function claudeMayRun(agent: string): boolean {
  return agent === "claude" || agent === "auto";
}

/** What the run uses up, by agent; empty for keywords. */
export function usageText(agent: string, locale: string): string {
  const ar = lang(locale) === "ar";
  switch (agent) {
    case "claude": return ar ? "يستخدم ذلك حدود Claude Code عندك." : "This uses your Claude Code limits.";
    case "auto": return ar ? "يستخدم ذلك حدود Claude Code عندك، وحدود مزوّد Pi إن وافقت على Pi." : "This uses your Claude Code limits, and your Pi provider's if you approve Pi.";
    case "pi": return ar ? "يستخدم ذلك حسابك عند مزوّد Pi المحدد في قسم Pi." : "This uses your account with the provider set in the Pi section.";
    default: return "";
  }
}

/** The Pi section's note while Pi is on but is not the agent. */
export function piAvailableNote(savedAgent: string, locale: string): {text: string; button: string} {
  const name = agentName(savedAgent, locale);
  return lang(locale) === "ar"
    ? {text: `تفعيل Pi يجعله متاحًا فقط. الوكيل الذي يصنّف يُحدَّد من «وكيل التصنيف»، والمحفوظ الآن: ${name}.`, button: "اجعل Pi وكيل التصنيف"}
    : {text: `Turning Pi on only makes it available. The agent that classifies comes from “Classification agent”; saved now: ${name}.`, button: "Make Pi the classification agent"};
}

/** The note shows while Pi is on in the section and the saved agent is not Pi. */
export function showPiAvailableNote(piEnabledOnScreen: boolean, savedAgent: string): boolean {
  return piEnabledOnScreen && savedAgent !== "pi";
}
