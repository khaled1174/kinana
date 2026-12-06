import { test } from "node:test";
import assert from "node:assert/strict";
import { STATE_FILTERS } from "../src/lib/vault-filter.ts";
// KIN-27 item 5 (owner, 2026-12-04): a filter «اعتُمد تلقائيًا ولم يُراجع»,
// so the owner can review the old descriptions himself.
test("the state filter offers the automatic approvals not reviewed",()=>{
 assert.deepEqual(STATE_FILTERS,["pending","proposal","approved","original","auto_unreviewed"]);
});
test("its label and the keep action are written in both languages",async()=>{
 const {messages}=await import("../src/i18n.ts");
 const {labelFor}=await import("../src/lib/presentation.ts");
 assert.equal(labelFor(messages.ar,"auto_unreviewed"),"اعتُمد تلقائيًا ولم يُراجع");
 assert.equal(labelFor(messages.en,"auto_unreviewed"),"Approved automatically, not reviewed");
 assert.equal(messages.ar.keepDescription,"أبقِ هذا الوصف");
 assert.equal(messages.en.keepDescription,"Keep this description");
});
