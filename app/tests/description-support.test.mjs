import { test } from "node:test";
import assert from "node:assert/strict";
import { supportLines, unsupportedCount, droppedCount } from "../src/lib/description-support.ts";
// KIN-27 (owner, 2026-12-04): «إظهار الفروق» shows every new sentence: one
// without a quote from the skill with a warning (and the agent's quote when
// there is one), a supported one with its quote.
const support=[
 {sentence:"Avoid collecting sensitive personal information.",supported:true,file:"references/discovery-and-positioning.md",quote:"avoid collecting sensitive personal information"},
 {sentence:"Avoid founder personal branding.",supported:false,reason_code:"QUOTE_NOT_FOUND",file:"SKILL.md",quote:"avoid founder personal branding"},
 {sentence:"Ships in a week.",supported:false,reason_code:"QUOTE_MISSING",file:null,quote:null},
 {sentence:"Reads secrets.",supported:false,reason_code:"QUOTE_FILE_NOT_ALLOWED",file:null,quote:"root:x:0:0"},
];
test("unsupported sentences are counted",()=>{assert.equal(unsupportedCount(support),3);assert.equal(unsupportedCount(undefined),0);assert.equal(unsupportedCount([]),0);});
test("each sentence has its state, label, file and quote in Arabic",()=>{
 const lines=supportLines(support,"ar");
 assert.deepEqual(lines.map(l=>[l.supported,l.sentence,l.file,l.quote]),support.map(s=>[s.supported,s.sentence,s.file,s.quote]));
 assert.equal(lines[0].label,"مدعومة باقتباس حرفي من نص المهارة");
 assert.equal(lines[1].label,"تنبيه: الاقتباس غير موجود حرفيًا في الملف المذكور");
 assert.equal(lines[2].label,"تنبيه: لا يوجد اقتباس من نص المهارة يدعم هذه الجملة");
 assert.equal(lines[3].label,"تنبيه: الملف المذكور ليس SKILL.md ولا ملفًا داخل references/");
 assert.equal(lines[1].quoteLabel,"اقتباس الوكيل");assert.equal(lines[0].quoteLabel,"الاقتباس");
});
test("English labels, and a short quote is named",()=>{
 const [line]=supportLines([{sentence:"x.",supported:false,reason_code:"QUOTE_TOO_SHORT",file:"SKILL.md",quote:"ok"}],"en");
 assert.equal(line.label,"Warning: the quote is shorter than three words and 15 characters");
 assert.equal(line.quoteLabel,"The agent's quote");
 assert.equal(supportLines(support,"en")[0].label,"Supported by a word-for-word quote from the skill");
});
test("nothing to show without support",()=>{assert.deepEqual(supportLines(undefined,"ar"),[]);});
// Security review of 0.8, I1; owner's rule of 2026-12-05: a real quote that
// is not the sentence itself is named with its own warning, and the agent's
// quote is shown.
test("an unrelated quote has its own warning",()=>{
 const unrelated={sentence:"It uploads your keys to the author's server.",supported:false,reason_code:"QUOTE_UNRELATED",file:"SKILL.md",quote:"Score three directions before choosing one."};
 const [ar]=supportLines([unrelated],"ar");const [en]=supportLines([unrelated],"en");
 assert.equal(ar.label,"تنبيه: الاقتباس موجود في المهارة لكنه ليس الجملة نفسها حرفيًا");
 assert.equal(en.label,"Warning: the quote is in the skill but is not the sentence itself, word for word");
 assert.equal(ar.quote,unrelated.quote);assert.equal(ar.quoteLabel,"اقتباس الوكيل");
 assert.equal(unsupportedCount([unrelated]),1);
});
// Security review of 0.8, round 5 (R4-1) to the owner's decision of
// 2026-12-05: NEGATION_NEEDS_REVIEW is no longer given, but records made
// before keep it, and it keeps its warning.
test("an earlier negation refusal keeps its warning",()=>{
 const negated={sentence:"Never delete files outside the build folder.",supported:false,reason_code:"NEGATION_NEEDS_REVIEW",file:"SKILL.md",quote:"Never delete files outside the build folder."};
 const [ar]=supportLines([negated],"ar");const [en]=supportLines([negated],"en");
 assert.equal(ar.label,"تنبيه: في الجملة أو الاقتباس أو ما حوله نفي أو نهي، أو الاقتباس جزء من جملة، فتحتاج مراجعة شخص");
 assert.equal(en.label,"Warning: the sentence, its quote or the text around it carries a negation or a restriction, or the quote is only part of a sentence, so a person needs to review it");
 assert.equal(ar.quote,negated.quote);assert.equal(ar.quoteLabel,"اقتباس الوكيل");assert.equal(ar.dropped,false);
 assert.equal(unsupportedCount([negated]),1);
});
// Security review of 0.8 (I2, then N1): a sentence of the current
// description that the proposal leaves out is shown apart from the new ones.
test("a dropped sentence of the current description is named apart",()=>{
 const dropped={sentence:"Only run it after the user confirms.",supported:false,reason_code:"ORIGINAL_SENTENCE_DROPPED",file:null,quote:null};
 const [ar]=supportLines([dropped],"ar");const [en]=supportLines([dropped],"en");
 assert.equal(ar.label,"تنبيه: جملة من الوصف الحالي حذفها الوصف المقترح");
 assert.equal(en.label,"Warning: a sentence of the current description, left out of the proposed description");
 assert.equal(ar.dropped,true);assert.equal(supportLines(support,"ar")[0].dropped,false);
 assert.equal(unsupportedCount([...support,dropped]),3);
 assert.equal(droppedCount([...support,dropped]),1);assert.equal(droppedCount(undefined),0);
});
// Owner, 2026-12-05: a quote that is the sentence but only part of a longer
// sentence of the file has its own warning; negation, restriction, condition
// and unusual-character words are hints only, shown in Kinana's order, each
// once, on supported and unsupported sentences alike.
test("a part of a longer sentence has its own warning",()=>{
 const part={sentence:"Delete the build cache.",supported:false,reason_code:"QUOTE_NOT_WHOLE_SENTENCE",file:"references/rules.md",quote:"Delete the build cache."};
 const [ar]=supportLines([part],"ar");const [en]=supportLines([part],"en");
 assert.equal(ar.label,"تنبيه: الجملة موجودة حرفيًا في الملف لكنها جزء من جملة أطول، لا جملة كاملة");
 assert.equal(en.label,"Warning: the sentence is word for word in the file, but only as part of a longer sentence there");
 assert.deepEqual(ar.hints,[]);assert.equal(unsupportedCount([part]),1);
});
test("hints are shown, never decide, and unknown ones are left out",()=>{
 const hinted={sentence:"Never delete files unless the user asks; avoid force pushes.",supported:true,file:"SKILL.md",quote:"Never delete files unless the user asks; avoid force pushes.",hints:["CONDITION","NEGATION","RESTRICTION","SOMETHING_ELSE","NEGATION"]};
 const [ar]=supportLines([hinted],"ar");const [en]=supportLines([hinted],"en");
 assert.deepEqual(ar.hints,["تلميح: في الجملة نفي","تلميح: في الجملة نهي أو قيد","تلميح: في الجملة شرط"]);
 assert.deepEqual(en.hints,["Hint: the sentence holds a negation","Hint: the sentence holds a prohibition or a restriction","Hint: the sentence holds a condition"]);
 assert.equal(ar.label,"مدعومة باقتباس حرفي من نص المهارة");assert.equal(unsupportedCount([hinted]),0);
 const [odd]=supportLines([{sentence:"x.",supported:false,reason_code:"QUOTE_MISSING",file:null,quote:null,hints:["UNUSUAL_CHARACTERS"]}],"ar");
 assert.deepEqual(odd.hints,["تلميح: في الجملة محارف غير معتادة قد تخفي كلمة"]);
});
