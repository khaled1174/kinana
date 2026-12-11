import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { mainAction, previewSource, importSession, dialogStart, installResult, installedView, autoApproveFrom, isRemoteSource, pinnedToCommit, DESCRIPTION_TEXT } from "../src/lib/import-flow.ts";
import { importMessages } from "../src/import-i18n.ts";
import { messages } from "../src/i18n.ts";
import { labelFor } from "../src/lib/presentation.ts";

// 0.11 items 4 and 5 (owner, 2026-12-09). Review xr1 X7: the dialog's
// behaviour is tested on the functions it renders from (import-flow.ts); the
// few source checks left are the JSX wiring between them, which this tooling
// cannot render (the .e2e spec github-install checks it in the app).
const vault = readFileSync(new URL("../src/components/VaultScreen.tsx", import.meta.url), "utf8");
const dialog = readFileSync(new URL("../src/components/ImportDialog.tsx", import.meta.url), "utf8");
const url = "https://github.com/owner/repo/tree/main/skills/demo";
const report = (over = {}) => ({source: url, dry_run: false, requires_preparation: false, items: [], imported: ["demo"], duplicates: [], variants: [], committed: true, warnings: [], ...over});

test("item 4: the vault shows «ثبّت من رابط GitHub», which opens the same add dialog in its GitHub mode", () => {
  assert.equal(importMessages.ar.installGithub, "ثبّت من رابط GitHub");
  assert.equal(importMessages.en.installGithub, "Install from GitHub URL");
  const button = vault.match(/<Button data-testid="install-github"[^\n]*<\/Button>/)?.[0];
  assert.ok(button, "the GitHub button is in the vault toolbar");
  // Pressing it only opens the dialog: no call to the core, so no download.
  assert.match(button, /onClick=\{\(\)=>\{setAddMode\("github"\);setAdd\(""\);\}\}/);
  assert.doesNotMatch(button, /api\./);
  assert.match(vault, /<ImportDialog t=\{t\} initial=\{add\} mode=\{addMode\}/);
  // «إضافة مهارة» and a dropped path keep the add mode.
  assert.match(vault, /data-testid="add-skill" onClick=\{\(\)=>\{setAddMode\("add"\);setAdd\(""\);\}\}/);
  assert.match(vault, /setAddMode\("add"\);setAdd\(event\.payload\.paths\[0\]\)/);
});

test("item 4: in the GitHub mode the field is empty and focused, ready to paste", () => {
  assert.deepEqual(dialogStart("github", ""), {input: "", focusField: true});
  // Whatever it is opened with, the GitHub mode starts empty.
  assert.deepEqual(dialogStart("github", "/Users/me/dropped"), {input: "", focusField: true});
  // The add mode keeps a dropped path and the dialog's usual focus.
  assert.deepEqual(dialogStart("add", "/Users/me/dropped"), {input: "/Users/me/dropped", focusField: false});
  assert.deepEqual(dialogStart("add", ""), {input: "", focusField: false});
  assert.equal(importMessages.ar.githubPlaceholder, "https://github.com/owner/repo");
  // Wiring: the field is the one that takes the focus.
  assert.match(dialog, /onOpenAutoFocus=\{start\.focusField\?e=>\{e\.preventDefault\(\);field\.current\?\.focus\(\);\}:undefined\}/);
  assert.match(dialog, /<Input ref=\{field\} id="import-source"/);
});

test("item 4: nothing is fetched before «معاينة»; the dialog's only effect follows a started preparation", async () => {
  const calls = [];
  const api = {
    cancelImport: async () => { calls.push("cancel_import"); return true; },
    previewImport: async input => { calls.push(`preview_import ${input}`); return report({dry_run: true, requires_preparation: true, imported: [], committed: false}); },
    prepareImport: async input => { calls.push(`prepare_import ${input}`); },
  };
  // Opening: the start state and the session, then a pasted link.
  const session = importSession(api);
  const start = dialogStart("github", "");
  assert.equal(mainAction("github", undefined, false), "preview");
  assert.deepEqual([start.input, calls], ["", []], "opening the dialog called core");
  // Only «معاينة» reaches core, and the clone (prepare_import) comes last.
  assert.equal(await session.preview(url), true);
  assert.deepEqual(calls, ["cancel_import", `preview_import ${url}`, `prepare_import ${url}`]);
  // Wiring: the one effect polls import_status only once a preparation started.
  const effects = dialog.match(/useEffect\(/g) ?? [];
  assert.equal(effects.length, 1);
  assert.match(dialog, /useEffect\(\(\)=>\{if\(!poll\)return;/);
  assert.match(dialog, /const \[poll,setPoll\]=useState\(false\)/);
});

test("item 4: one button «معاينة» before the list in the GitHub mode; the add mode keeps its two steps", () => {
  assert.equal(importMessages.ar.preview, "معاينة");
  assert.equal(importMessages.en.preview, "Preview");
  assert.equal(mainAction("github", undefined, false), "preview");
  assert.equal(mainAction("github", report({requires_preparation: true}), false), "preview");
  assert.equal(mainAction("github", report(), true), "confirm");
  assert.equal(mainAction("add", undefined, false), "inspect");
  assert.equal(mainAction("add", report({requires_preparation: true}), false), "prepare");
  assert.equal(mainAction("add", report(), true), "confirm");
  assert.match(dialog, /action==="preview"\?it\.preview:action==="prepare"\?t\.prepare:t\.inspect/);
  assert.match(dialog, /action==="preview"\?preview\(\):action==="prepare"\?prepare\(\):inspect\(\)/);
});

test("item 4: «معاينة» checks without the network first, and downloads only after that check passes", async () => {
  const calls = [];
  const api = {
    cancelImport: async () => { calls.push("cancel_import"); return true; },
    previewImport: async input => { calls.push(`preview_import ${input}`); return report({dry_run: true, requires_preparation: true, imported: [], committed: false}); },
    prepareImport: async input => { calls.push(`prepare_import ${input}`); },
  };
  await previewSource(api, url);
  assert.deepEqual(calls, ["cancel_import", `preview_import ${url}`, `prepare_import ${url}`]);
  calls.length = 0;
  const refused = {...api, previewImport: async input => { calls.push(`preview_import ${input}`); throw {code: "INVALID_SOURCE", message: "bad"}; }};
  await assert.rejects(previewSource(refused, "https://github.com/owner/repo/tree/a/b"), {code: "INVALID_SOURCE"});
  assert.deepEqual(calls, ["cancel_import", "preview_import https://github.com/owner/repo/tree/a/b"]);
});

test("item 5: after a GitHub install each new skill is «بانتظار التصنيف», with the review line and «تابع التحديثات»", () => {
  assert.equal(labelFor(messages.ar, "pending"), "بانتظار التصنيف");
  assert.equal(labelFor(messages.en, "pending"), "Awaiting classification");
  const result = installResult(report({imported: ["a", "b"]}), false);
  assert.deepEqual(result, {ids: ["a", "b"], description: "review", pinned: false});
  assert.deepEqual(installedView(result, messages.ar, importMessages.ar, true), {
    title: "أُضيفت إلى المخزن",
    intro: "كل مهارة أُضيفت بانتظار التصنيف.",
    skills: [
      {id: "a", name: "a", state: "بانتظار التصنيف", follow: "تابع التحديثات", pinned: null},
      {id: "b", name: "b", state: "بانتظار التصنيف", follow: "تابع التحديثات", pinned: null},
    ],
    description: importMessages.ar.descriptionReview,
    followNote: importMessages.ar.followNote,
    done: "تم",
  });
  assert.match(installedView(result, messages.ar, importMessages.ar, true).description, /^الوصف ينتظر المراجعة \(الاعتماد التلقائي مطفأ\)/);
  const en = installedView(result, messages.en, importMessages.en, true);
  assert.deepEqual([en.skills[0].state, en.skills[0].follow], ["Awaiting classification", "Follow updates"]);
  // Without a way to open the skill there is no «تابع التحديثات» button.
  assert.deepEqual(installedView(result, messages.ar, importMessages.ar, false).skills.map(skill => skill.follow), [null, null]);
  // A skill id is shown escaped, as everywhere in the vault.
  assert.equal(installedView({ids: ["a\u202eb"], description: "review", pinned: false}, messages.ar, importMessages.ar, true).skills[0].name, "a\\u{202e}b");
  // Wiring: the dialog keeps itself open on that result.
  assert.match(dialog, /if\(result\)\{setCommitting\(false\);setPrepared\(false\);setReport\(undefined\);setInstalled\(result\);return;\}/);
});

test("X2 (owner, RC1 decision 3): a skill pinned to a commit shows «مثبّتة على commit محدد، فما لها تحديثات» instead of «تابع التحديثات»", () => {
  const sha = "0123456789abcdef0123456789abcdef01234567";
  const sha256 = "0123456789abcdef".repeat(4);
  // The same rule as core (sources.rs `github`): a ref of 40 or 64 hex digits is a commit.
  for (const link of [`https://github.com/o/r/tree/${sha}`, `https://github.com/o/r/tree/${sha}/skills/x`,
    `https://github.com/o/r/blob/${sha}/skills/x/SKILL.md`, `https://github.com/o/r/tree/${sha.toUpperCase()}/x`,
    `https://github.com/o/r/tree/${sha256}/x`])
    assert.equal(pinnedToCommit(link), true, link);
  for (const link of ["https://github.com/o/r", "https://github.com/o/r.git", "https://github.com/o/r/tree/main/skills/x",
    "https://github.com/o/r/blob/v1.0/skills/x/SKILL.md", `https://github.com/o/r/tree/${sha.slice(1)}/x`,
    `https://github.com/o/r/tree/${sha}0/x`, `https://github.com/o/r/tree/main/${sha}`, "/Users/me/skills/demo", ""])
    assert.equal(pinnedToCommit(link), false, link);
  const pinned = installResult(report({source: `https://github.com/o/r/tree/${sha}/skills/x`, imported: ["a", "b"]}), false);
  assert.equal(pinned.pinned, true);
  for (const locale of ["ar", "en"]) {
    const view = installedView(pinned, messages[locale], importMessages[locale], true);
    assert.deepEqual(view.skills.map(skill => [skill.follow, skill.pinned]), [[null, importMessages[locale].pinned], [null, importMessages[locale].pinned]]);
    // The note about «تابع التحديثات» and «فحص تحديثات المصدر» is about a button that is not there.
    assert.equal(view.followNote, null);
  }
  assert.equal(importMessages.ar.pinned, "مثبّتة على commit محدد، فما لها تحديثات");
  assert.equal(importMessages.en.pinned, "Pinned to a specific commit, so it has no updates");
  // A branch link keeps the button and has no pinned line.
  const branch = installedView(installResult(report({imported: ["a"]}), false), messages.ar, importMessages.ar, true);
  assert.deepEqual([branch.skills[0].follow, branch.skills[0].pinned, branch.followNote], ["تابع التحديثات", null, importMessages.ar.followNote]);
  // Wiring: the line takes the place of the button, and the note shows only when there is one.
  assert.match(dialog, /\{skill\.pinned&&<span className="import-pinned" data-testid=\{`import-pinned-\$\{skill\.id\}`\}>\{skill\.pinned\}<\/span>\}/);
  assert.match(dialog, /\{view\.followNote&&<p className="notice">\{view\.followNote\}<\/p>\}/);
});

test("item 5: folder and ZIP imports, and an install that added no skill, close the dialog as before", () => {
  assert.equal(installResult(report({source: "/Users/me/skills/demo"}), false), null);
  assert.equal(installResult(report({source: "/Users/me/demo.zip"}), false), null);
  assert.equal(installResult(report({imported: []}), false), null);
  assert.equal(installResult(report({committed: false}), false), null);
  assert.equal(isRemoteSource(url), true);
  assert.equal(isRemoteSource("git@github.com:owner/repo"), true);
  assert.equal(isRemoteSource("/tmp/x"), false);
});

test("item 5: the description line follows the real auto_approve_descriptions", () => {
  for (const locale of ["ar", "en"]) {
    const text = note => importMessages[locale][DESCRIPTION_TEXT[installResult(report(), note).description]];
    if (locale === "ar") {
      assert.match(text(false), /الوصف ينتظر المراجعة \(الاعتماد التلقائي مطفأ\)/);
      assert.doesNotMatch(text(true), /ينتظر المراجعة|مطفأ/);
      assert.doesNotMatch(text(undefined), /ينتظر المراجعة|مطفأ|مشغّل/);
    } else {
      assert.match(text(false), /The description waits for review \(automatic approval is off\)/);
      assert.doesNotMatch(text(true), /waits for review|is off/);
      assert.doesNotMatch(text(undefined), /waits for review|is off|is on/);
    }
  }
  assert.equal(installResult(report(), true).description, "automatic");
  assert.equal(installResult(report(), undefined).description, "unknown");
  // The setting is read from the vault's settings, off when the line is absent.
  assert.equal(autoApproveFrom({config: {auto_approve_descriptions: true}}), true);
  assert.equal(autoApproveFrom({config: {auto_approve_descriptions: false}}), false);
  assert.equal(autoApproveFrom({config: {}}), false);
  assert.equal(autoApproveFrom({config: null}), undefined);
  assert.equal(autoApproveFrom(undefined), undefined);
  for (const [setting, line] of [[true, "descriptionAutomatic"], [false, "descriptionReview"], [undefined, "descriptionUnknown"]])
    assert.equal(installedView(installResult(report(), setting), messages.ar, importMessages.ar, true).description, importMessages.ar[line]);
});

test("item 5: «تابع التحديثات» opens the installed skill in the vault, without a new feature or a download", () => {
  assert.equal(importMessages.ar.follow, "تابع التحديثات");
  assert.equal(importMessages.en.follow, "Follow updates");
  assert.match(dialog, /data-testid=\{`import-follow-\$\{skill\.id\}`\} onClick=\{\(\)=>onFollow\(skill\.id\)\}/);
  const follow = vault.match(/const followSkill=[^\n]*/)?.[0];
  assert.ok(follow);
  assert.doesNotMatch(follow, /api\.|sourceApi\./);
  assert.match(vault, /onFollow=\{followSkill\}/);
  assert.match(vault, /if\(follow&&visible\.some\(i=>i\.skill\.id===follow\)\)\{setSelected\(follow\);setFollow\(null\);\}/);
});

test("the new texts are written in both languages", () => {
  assert.deepEqual(Object.keys(importMessages.ar), Object.keys(importMessages.en));
  for (const value of [...Object.values(importMessages.ar), ...Object.values(importMessages.en)]) assert.ok(value.trim());
});
