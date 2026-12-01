import { test } from "node:test";
import assert from "node:assert/strict";
import { setDefinition, setRules, editRules, restoreRules, taxonomyDraftChanged } from "../src/lib/taxonomy-draft.ts";
import { categoryExplanations, stageExplanations, ruleExplanations } from "../src/lib/taxonomy-ar.ts";
test("an empty or default text restores the default instead of storing it",()=>{
  let d=setDefinition({},"categories","mobile","Use for phones.","Default mobile.");
  assert.deepEqual(d.categories,{mobile:"Use for phones."});
  assert.deepEqual(setDefinition(d,"categories","mobile","","Default mobile.").categories,{});
  assert.deepEqual(setDefinition(d,"categories","mobile","Default mobile.","Default mobile.").categories,{});
  assert.deepEqual(setDefinition({},"stacks","react","Use when hooks matter.",null).stacks,{react:"Use when hooks matter."});
});
test("rules equal to the defaults are not stored; an empty box sends none",()=>{
  const defaults=["a","b"];
  assert.equal("rules" in setRules({},"a\n b \n",defaults),false);
  assert.deepEqual(setRules({},"c",defaults).rules,["c"]);
  assert.deepEqual(setRules({},"",defaults).rules,[]);
  assert.equal("rules" in restoreRules({rules:["c"]}),false);
});
test("every default value has an Arabic explanation",()=>{
  for(const c of ["mobile","web-frontend","backend-api","data-db","devops","testing-qa","planning-specs","design-ui","docs-writing","content-media","automation-agents","security","other"])assert.ok(categoryExplanations[c],c);
  for(const s of ["plan","design","build","test","review","ship"])assert.ok(stageExplanations[s],s);
  assert.equal(ruleExplanations.length,6);
});

test("classification waits for changes to categories, definition values or ordered rules", () => {
  const categories = ["mobile", "other"];
  const config = {categories, definitions: {stacks: {swift: "Swift.", react: "React."}}};
  const changed = draft => taxonomyDraftChanged(categories, draft, config);
  assert.equal(changed({stacks: {react: "React.", swift: "Swift."}, stages: {}, rules: null}), false);
  assert.equal(taxonomyDraftChanged(["other", "mobile"], config.definitions, config), true);
  for (const kind of ["categories", "stacks", "stages"]) {
    assert.equal(changed(setDefinition(config.definitions, kind, "new", "Different.", null)), true);
  }
  assert.equal(changed({stacks: {swift: "Swift."}}), true);
  assert.equal(changed({...config.definitions, rules: []}), true);
  const rulesConfig = {...config, definitions: {rules: ["First", "Second"]}};
  assert.equal(taxonomyDraftChanged(categories, {rules: ["Second", "First"]}, rulesConfig), true);
  assert.equal(taxonomyDraftChanged(categories, {rules: ["First", "Second"]}, rulesConfig), false);
});

test("rule edits preserve typed whitespace until the normalized rules are displayed", () => {
  const defaults = ["Default one.", "Default two."];
  const original = {categories: {mobile: "Mobile."}};
  for (const text of [defaults.join("\n") + "\n\n", "  Default one.\nDefault two."]) {
    assert.deepEqual(editRules(original, text, defaults), {definitions: original, rulesText: text});
  }
  assert.deepEqual(editRules(original, defaults.join("\n"), defaults), {definitions: original, rulesText: null});
  const custom = {...original, rules: ["First.", "Second."]};
  assert.deepEqual(editRules(original, "First.\nSecond.\n", defaults), {definitions: custom, rulesText: "First.\nSecond.\n"});
  assert.deepEqual(editRules(custom, "First.\nSecond.", defaults), {definitions: custom, rulesText: null});
  assert.deepEqual(editRules(custom, "", defaults), {definitions: {...original, rules: []}, rulesText: null});
});
