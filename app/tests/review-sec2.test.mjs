import { test } from "node:test";
import assert from "node:assert/strict";
import { importSession } from "../src/lib/import-flow.ts";

// Review sec2 of 0.11 (round 2): X1, a cancel at every await point of the
// dialog's «معاينة» (GitHub mode) and «تحضير المصدر ومعاينته» (add mode).
// Rule checked after each cancel: no prepare_import starts after the cancel,
// and a prepare_import that was already sent is followed by a cancel_import.
// Not in test:unit; run with `node --experimental-strip-types --test`.
const url = "https://github.com/owner/repo/tree/main/skills/demo";
const report = {source: url, dry_run: true, requires_preparation: true, items: [], imported: [], duplicates: [], variants: [], committed: false, warnings: []};
const settle = () => new Promise(resolve => setImmediate(resolve));

/** A fake core whose `hold`-th call (0-based, over all calls) stays pending
 * until released; `failCancel` makes the dialog's own cancel reject. */
function fakeApi(calls, hold, failCancel = false) {
  let count = 0;
  let release;
  const pending = new Promise(resolve => { release = resolve; });
  const step = async name => {
    const index = count++;
    calls.push(name);
    if (index === hold) await pending;
  };
  return {
    release: () => release(),
    api: {
      cancelImport: async () => { await step("cancel_import"); if (failCancel && calls.includes("cancel (dialog)")) throw new Error("BUSY"); return true; },
      previewImport: async input => { await step(`preview_import ${input}`); return report; },
      prepareImport: async input => { await step(`prepare_import ${input}`); },
    },
  };
}

function checkAfterCancel(calls, label) {
  const cancelAt = calls.indexOf("cancel (dialog)");
  assert.ok(cancelAt >= 0, label);
  const prepareAt = calls.indexOf(`prepare_import ${url}`);
  if (prepareAt > cancelAt) assert.fail(`${label}: the clone started after the cancel: ${JSON.stringify(calls)}`);
  if (prepareAt >= 0) {
    assert.ok(calls.slice(prepareAt + 1).includes("cancel_import"), `${label}: the started clone was never cancelled: ${JSON.stringify(calls)}`);
  }
}

for (const [flow, steps] of [["preview", ["cancel_import", "preview_import", "prepare_import"]], ["prepare", ["prepare_import"]]]) {
  steps.forEach((name, hold) => {
    test(`X1 (sec2): «${flow}» cancelled while ${name} is pending starts nothing after the cancel`, async () => {
      const calls = [];
      const fake = fakeApi(calls, hold);
      const session = importSession(fake.api);
      const running = flow === "preview" ? session.preview(url) : session.prepare(url);
      await settle();
      assert.equal(calls.at(-1).split(" ")[0], name);
      calls.push("cancel (dialog)");
      const cancelled = session.cancel();
      fake.release();
      assert.equal(await cancelled, true);
      assert.equal(await running, false, "the dialog must not follow a cancelled preparation");
      checkAfterCancel(calls, `${flow}/${name}`);
    });
  });
}

test("X1 (sec2): a cancel that core refuses with an error still starts nothing afterwards", async () => {
  const calls = [];
  const fake = fakeApi(calls, 1, true);
  const session = importSession(fake.api);
  const running = session.preview(url);
  await settle();
  calls.push("cancel (dialog)");
  await assert.rejects(session.cancel());
  fake.release();
  assert.equal(await running, false);
  checkAfterCancel(calls, "cancel rejected");
});

test("X1 (sec2): with no cancel the preparation starts once, in order", async () => {
  const calls = [];
  const fake = fakeApi(calls, -1);
  const session = importSession(fake.api);
  assert.equal(await session.preview(url), true);
  assert.deepEqual(calls, ["cancel_import", `preview_import ${url}`, `prepare_import ${url}`]);
});
