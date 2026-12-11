import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { importSession, lfsNotes, lfsText } from "../src/lib/import-flow.ts";
import { importMessages } from "../src/import-i18n.ts";

// Review xr1 of 0.11 (cross review). Each test here fails on 6e457b7 and
// names the finding of docs/0.11-review-xr1.md it shows. In test:unit (agent F2).
const dialog = readFileSync(new URL("../src/components/ImportDialog.tsx", import.meta.url), "utf8");
const url = "https://github.com/owner/repo/tree/main/skills/demo";

// Finding X1 (owner, 0.11 item 1: «الإلغاء من الواجهة يوقف الـ clone»).
// «معاينة» runs cancel_import, preview_import (no network), then
// prepare_import (the clone). The dialog's «إلغاء» (also its close button
// and Escape) while preview_import is still running called cancel_import and
// closed the dialog; nothing stopped previewSource, so prepare_import started
// the clone after the cancel, with no dialog left to follow or cancel it.
// The dialog's calls now go through importSession (import-flow.ts): its
// `cancel` is what ImportDialog's cancel() calls before it closes.
function fakeApi(calls, holds = {}) {
  return {
    cancelImport: async () => { calls.push("cancel_import"); return true; },
    previewImport: async input => {
      calls.push(`preview_import ${input}`);
      await holds.preview;
      return {source: input, dry_run: true, requires_preparation: true, items: [], imported: [], duplicates: [], variants: [], committed: false, warnings: []};
    },
    prepareImport: async input => { calls.push(`prepare_import ${input}`); await holds.prepare; },
  };
}
function held() {
  let release;
  const promise = new Promise(resolve => { release = resolve; });
  return {promise, release};
}
const settle = () => new Promise(resolve => setImmediate(resolve));

test("X1: a cancel while «معاينة» is still checking does not start the download afterwards", async () => {
  const calls = [];
  const checking = held();
  const session = importSession(fakeApi(calls, {preview: checking.promise}));
  const running = session.preview(url);
  await settle();
  assert.deepEqual(calls, ["cancel_import", `preview_import ${url}`]);
  // ImportDialog's cancel(): `if(await session.cancel()){…;if(close)onClose();}`
  assert.equal(await session.cancel(), true, "the dialog closes");
  checking.release();
  assert.equal(await running, false, "no preparation to follow");
  assert.ok(!calls.includes(`prepare_import ${url}`), `the clone started after the cancel: ${JSON.stringify(calls)}`);
  assert.deepEqual(calls, ["cancel_import", `preview_import ${url}`, "cancel_import"]);
});

test("X1: a cancel during the first step (dropping an earlier session) stops before the check", async () => {
  const calls = [];
  const first = held();
  let call = 0;
  const api = {...fakeApi(calls), cancelImport: async () => { calls.push("cancel_import"); if (call++ === 0) await first.promise; return true; }};
  const session = importSession(api);
  const running = session.preview(url);
  await settle();
  await session.cancel();
  first.release();
  assert.equal(await running, false);
  assert.deepEqual(calls, ["cancel_import", "cancel_import"]);
});

test("X1: a cancel that comes while prepare_import is being sent stops the clone it started", async () => {
  for (const step of ["preview", "prepare"]) {
    const calls = [];
    const sending = held();
    const session = importSession(fakeApi(calls, {prepare: sending.promise}));
    const running = step === "preview" ? session.preview(url) : session.prepare(url);
    await settle();
    assert.equal(calls.at(-1), `prepare_import ${url}`, step);
    await session.cancel();
    sending.release();
    assert.equal(await running, false, step);
    // The started job is stopped through the existing cancel path, and again
    // after prepare_import returned, in case the first cancel reached core
    // before the job it was meant to stop.
    assert.deepEqual(calls.slice(calls.indexOf(`prepare_import ${url}`)), [`prepare_import ${url}`, "cancel_import", "cancel_import"], step);
  }
});

test("X1: without a cancel, «معاينة» and the add mode's prepare start the preparation once", async () => {
  const calls = [];
  const session = importSession(fakeApi(calls));
  assert.deepEqual(calls, [], "making the session calls nothing");
  assert.equal(await session.preview(url), true);
  assert.deepEqual(calls, ["cancel_import", `preview_import ${url}`, `prepare_import ${url}`]);
  calls.length = 0;
  assert.equal(await session.prepare(url), true);
  assert.deepEqual(calls, [`prepare_import ${url}`]);
  // A cancel made before a later preview does not stop that preview.
  calls.length = 0;
  await session.cancel();
  assert.equal(await session.preview(url), true);
  assert.deepEqual(calls, ["cancel_import", "cancel_import", `preview_import ${url}`, `prepare_import ${url}`]);
});

// Finding X4 (owner, 0.11 item 6: «تنبيه في المعاينة»). Core sends, per
// skill, the files that arrived as LFS pointers (`lfs_pointers`), and the
// warning that names them; the dialog showed neither, only the general
// SOURCE_LFS_POINTER notice, so with several skills the user could not tell
// which one is affected. A preview of two skills where only one has pointers
// (the shape core's `lfs_pointers_are_named_in_the_preview` asserts).
const audit = {level: "safe", findings: []};
const skill = (name, over = {}) => ({id: name, name, path: `/Users/me/.kinana/imports/source-1/checkout/skills/${name}`, status: "new", content_hash: null, review_token: null, audit, selected: true, error: null, reason_code: null, ...over});
const lfsPreview = {source: url, dry_run: true, requires_preparation: false, imported: [], duplicates: [], variants: [], committed: false,
  items: [skill("demo", {lfs_pointers: ["data/weights.bin", "model.bin"]}), skill("other")],
  warnings: ["demo: Git LFS pointer files: data/weights.bin, model.bin"], diagnostic_codes: ["SOURCE_LFS_POINTER"]};

test("X4: the preview names the skill and files that arrived as Git LFS pointers", () => {
  const notes = lfsNotes(lfsPreview);
  assert.deepEqual(notes, [{path: lfsPreview.items[0].path, name: "demo", count: 2, files: ["data/weights.bin", "model.bin"], more: 0}]);
  assert.equal(lfsText(importMessages.ar, notes[0]), "ملفات Git LFS التي وصلت كمؤشر نصي في «demo»: 2 (data/weights.bin, model.bin)");
  assert.equal(lfsText(importMessages.en, notes[0]), "Git LFS files that arrived as text pointers in “demo”: 2 (data/weights.bin, model.bin)");
  // The general notice stays: its code is still in the preview's codes.
  assert.ok(lfsPreview.diagnostic_codes.includes("SOURCE_LFS_POINTER"));
  // The dialog shows the line in the card of the skill it names.
  assert.match(dialog, /lfsNotes\(report\)/);
});

test("X4: a skill without pointers, or a preview without any, gets no line", () => {
  assert.deepEqual(lfsNotes({...lfsPreview, items: [skill("other"), skill("empty", {lfs_pointers: []})]}), []);
  assert.deepEqual(lfsNotes(undefined), []);
});

test("X4: many pointer files show the first five and how many more; names are shown escaped", () => {
  const files = Array.from({length: 8}, (_, i) => `f${i}.bin`);
  const [note] = lfsNotes({...lfsPreview, items: [skill("big", {name: null, lfs_pointers: files}), skill("other")]});
  // Without a name the skill is named by its folder, as in its card.
  assert.equal(note.name, lfsPreview.items[0].path.replace("demo", "big"));
  assert.deepEqual([note.count, note.files, note.more], [8, files.slice(0, 5), 3]);
  assert.match(lfsText(importMessages.ar, note), /: 8 \(f0\.bin, f1\.bin, f2\.bin, f3\.bin, f4\.bin و3 غيرها\)$/);
  assert.match(lfsText(importMessages.en, note), /: 8 \(f0\.bin, f1\.bin, f2\.bin, f3\.bin, f4\.bin and 3 more\)$/);
  const [hidden] = lfsNotes({...lfsPreview, items: [skill("a\u202eb", {lfs_pointers: ["x\u200b.bin"]})]});
  assert.deepEqual([hidden.name, hidden.files], ["a\\u{202e}b", ["x\\u{200b}.bin"]]);
});
