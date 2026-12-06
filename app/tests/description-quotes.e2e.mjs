// KIN-27 (owner, 2026-12-04), phase 4 cross-review of 0.8: the window side of
// the quotes and of the filter «اعتُمد تلقائيًا ولم يُراجع». The unit tests
// cover app/src/lib only; these run the real native app on the isolated .e2e
// identity (scripts/run-isolated-ui.py, suite "ui", wdio.conf.mjs fixture).
// Every proposal comes from the fake provider (support/classification-fixture.mjs)
// through the CLI; no live model is called.
import assert from 'node:assert/strict';
import {mkdirSync, readFileSync, writeFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import path from 'node:path';
import {selectClosed} from './support/select-settled.mjs';
import {syntheticSkill, describedLine} from './support/synthetic-skill.mjs';
const home=process.env.KINANA_UI_HOME,base=process.env.KINANA_UI_BASE,evidence=process.env.KINANA_UI_EVIDENCE;
const vault=path.join(home,'SkillsBox'),sources=path.join(base,'kin27-sources');
// The fake provider of the app's fixture (wdio.conf.mjs: classificationFixture(base)).
const provider=path.join(base,'classification-bin');
function cli(args){const r=spawnSync(process.env.KINANA_TEST_CLI,['--vault',vault,'--json',...args],{env:{...process.env,HOME:home,PATH:provider+path.delimiter+process.env.PATH},encoding:'utf8'});assert.equal(r.status,0,r.stdout+r.stderr);return JSON.parse(r.stdout);}
function git(args){const r=spawnSync('/usr/bin/git',['-C',vault,'-c','user.name=Kinana Test','-c','user.email=test@example.invalid',...args],{encoding:'utf8'});assert.equal(r.status,0,r.stdout+r.stderr);return r.stdout.trim();}
// The seed vault reviews descriptions by hand (wdio.conf.mjs); item 5 needs the automatic approval on.
// Owner, 2026-12-05: off unless the user turns it on, so "on" is written too.
const MANUAL='auto_approve_descriptions = false\n',AUTOMATIC='auto_approve_descriptions = true\n';
function automaticApproval(on){const box=path.join(vault,'box.toml'),text=readFileSync(box,'utf8');const next=(on?AUTOMATIC:MANUAL)+text.split('\n').filter(line=>!line.startsWith('auto_approve_descriptions')).join('\n');if(next===text)return;writeFileSync(box,next);git(['commit','-qam',on?'Turn on the automatic approval of descriptions (KIN-27 e2e)':'Review descriptions by hand (KIN-27 e2e)']);}
async function invoke(cmd,args={}){return browser.tauri.execute(async({core},command,params)=>core.invoke(command,params),cmd,args);}
async function chooseOption(testId,label){await $(`[data-testid="${testId}"]`).click();const choices=await $$('[role="option"]');for(const choice of choices){if((await choice.getText())===label){await choice.click();await selectClosed(testId);return;}}throw new Error(`Missing option: ${label}`);}
async function undoUI(){await $('[data-testid="undo"]').waitForEnabled();await $('[data-testid="undo"]').click();await $('[data-testid="confirm-undo"]').waitForDisplayed();await $('[data-testid="confirm-undo"]').click();}
async function openSkill(id){await $('[data-testid="nav-vault"]').click();const row=$(`[data-testid="skill-${id}"] .skill-select`);await row.waitForDisplayed();await row.waitForEnabled();await row.click();}
const count=async()=>await $('[data-testid="result-count"]').getAttribute('data-count');
const shownRows=()=>browser.execute(()=>[...document.querySelectorAll('.skill-row')].map(row=>row.dataset.testid.replace(/^skill-/,'')).sort());
// The sentences of «إظهار الفروق», as the window shows them.
const shownSupport=()=>browser.execute(()=>[...document.querySelectorAll('[data-testid="support-sentence"]')].map(li=>({supported:li.dataset.supported,sentence:li.querySelector('.support-sentence').textContent,label:li.querySelector('.support-label').textContent,quote:li.querySelector('[data-testid="support-quote"]')?.textContent??null,quoteLine:li.querySelector('.support-quote')?.textContent??null})));
const SUPPORTED={ar:'مدعومة باقتباس حرفي من نص المهارة',en:'Supported by a word-for-word quote from the skill'};
const WARNING={ar:/^تنبيه: /,en:/^Warning: /};
const QUOTE_LABEL={ar:{true:'الاقتباس',false:'اقتباس الوكيل'},en:{true:'The quote',false:"The agent's quote"}};

describe('KIN-27 in the window: quotes under «إظهار الفروق» and the filter «اعتُمد تلقائيًا ولم يُراجع»',()=>{
 before(()=>{mkdirSync(sources,{recursive:true});mkdirSync(evidence,{recursive:true});});

 it('KIN-27 item 4: «إظهار الفروق» shows each new sentence with its quote, and a warning on a sentence without a valid quote',async()=>{
  // The skill's text holds the first sentence of the fake provider's
  // description word for word, and not the second: one sentence is supported,
  // the other has the agent's quote but not all of its words.
  const id='quoted-review',first=describedLine.slice(0,describedLine.indexOf('.')+1);
  syntheticSkill(path.join(sources,id),id,undefined,[first]);
  assert.ok(readFileSync(path.join(vault,'box.toml'),'utf8').includes(MANUAL),'the seed vault reviews descriptions by hand');
  cli(['add',path.join(sources,id)]);cli(['classify',id,'--agent','claude','--yes']);
  const meta=cli(['show',id]).metadata;assert.ok(meta.proposal,JSON.stringify(meta));assert.equal(meta.description.active,'original');
  // What core says: the CLI review preview and the window's own detail agree.
  const expected=cli(['review',id]).support;
  assert.equal(expected.length,2,JSON.stringify(expected));
  assert.deepEqual(expected.map(s=>s.supported),[true,false],JSON.stringify(expected));
  assert.equal(expected[0].sentence,first);
  assert.ok(expected[1].reason_code&&expected[1].reason_code!=='ORIGINAL_SENTENCE_DROPPED',JSON.stringify(expected));
  await browser.refresh();await openSkill(id);
  assert.deepEqual((await invoke('skill_detail',{id})).description_support,expected);
  if(await $('html').getAttribute('lang')!=='ar')await $('[data-testid="language"]').click();
  const card=$('[data-testid="pending-proposal"]');await card.waitForDisplayed();
  // Before «إظهار الفروق»: the warning names how many sentences have no quote, and where they are.
  const warning=$('[data-testid="pending-proposal"] [data-testid="support-warning"]');await warning.waitForDisplayed();
  assert.equal(await warning.getAttribute('data-count'),'1');
  assert.match(await warning.getText(),/من الجمل الجديدة بلا اقتباس حرفي من نص المهارة؛ تظهر في «إظهار الفروق»/);
  assert.equal(await $('[data-testid="pending-proposal"] [data-testid="description-support"]').isExisting(),false);
  const toggle=$('[data-testid="pending-proposal"] [data-testid="toggle-description-diff"]');
  await toggle.scrollIntoView({block:'center'});await toggle.click();
  await $('[data-testid="pending-proposal"] [data-testid="description-support"]').waitForDisplayed();
  assert.doesNotMatch(await warning.getText(),/تظهر في «إظهار الفروق»/);
  const shown={};
  for(const locale of ['ar','en']){
   assert.equal(await $('html').getAttribute('lang'),locale);
   if(!await $('[data-testid="pending-proposal"] [data-testid="description-support"]').isExisting()){await toggle.scrollIntoView({block:'center'});await toggle.click();}
   await browser.waitUntil(async()=>{const lines=await shownSupport();return lines.length===expected.length&&lines.every(line=>line.supported==='true'?line.label===SUPPORTED[locale]:WARNING[locale].test(line.label));},{timeoutMsg:`support labels in ${locale}`});
   const lines=await shownSupport();shown[locale]=lines;
   assert.equal(lines.length,expected.length,JSON.stringify(lines));
   expected.forEach((item,i)=>{
    const line=lines[i];
    assert.equal(line.sentence,item.sentence);assert.equal(line.supported,String(item.supported));
    if(item.supported)assert.equal(line.label,SUPPORTED[locale]);else assert.match(line.label,WARNING[locale]);
    // The quote is shown as text, with the file core allowed and the right label.
    assert.equal(line.quote,item.quote);
    if(item.quote!==null){assert.ok(line.quoteLine.startsWith(QUOTE_LABEL[locale][item.supported]),line.quoteLine);if(item.file!==null)assert.ok(line.quoteLine.includes(`(${item.file})`),line.quoteLine);}
   });
   assert.equal(lines[0].quote,first,'the supported sentence shows the line it quotes');
   assert.ok(lines[1].quote,'the sentence without a valid quote still shows the agent\'s quote');
   const markup=await browser.execute(()=>document.querySelector('[data-testid="description-support"]').querySelectorAll('a,img,button,script,iframe').length);
   assert.equal(markup,0);
   await card.scrollIntoView({block:'start'});await browser.execute(()=>document.activeElement?.blur());
   await browser.saveScreenshot(path.join(evidence,`kin27-quotes-${locale}.png`));
   await $('[data-testid="language"]').click();
  }
  writeFileSync(path.join(evidence,'kin27-quotes.json'),JSON.stringify({id,core:expected,window:shown,fixture_provider:true,paid_calls:0},null,2)+'\n');
 });

 it('KIN-27 item 5: the filter «اعتُمد تلقائيًا ولم يُراجع» lists an automatically approved description, and «أبقِ هذا الوصف» takes it out',async()=>{
  const id='auto-kept';
  syntheticSkill(path.join(sources,id),id,undefined,[describedLine]);
  cli(['add',path.join(sources,id)]);
  automaticApproval(true);
  try{
   const report=cli(['classify',id,'--agent','claude','--yes']);
   assert.deepEqual(report.auto_approved?.ids,[id],JSON.stringify(report));
  }finally{automaticApproval(false);}
  assert.match(git(['log','-3','--format=%s']),/^Approve descriptions automatically for /m);
  const before=cli(['show',id]).metadata.description;assert.equal(before.active,'improved');
  const listed=()=>cli(['list','--state','auto_unreviewed']).map(skill=>skill.id).sort();
  const expected=listed();assert.ok(expected.includes(id),JSON.stringify(expected));
  assert.ok(!expected.includes('quoted-review'),'a description waiting for review is not in the filter');
  assert.deepEqual((await invoke('catalog',{filter:{state:'auto_unreviewed'}})).items.map(item=>item.skill.id).sort(),expected);
  await browser.refresh();await $(`[data-testid="skill-${id}"]`).waitForDisplayed();
  if(await $('html').getAttribute('lang')!=='ar')await $('[data-testid="language"]').click();
  // The row says so; a row approved by hand or waiting does not.
  const badge=$(`[data-testid="auto-unreviewed-${id}"]`);await badge.waitForDisplayed();
  assert.equal(await badge.getText(),'اعتُمد تلقائيًا ولم يُراجع');
  assert.equal(await $('[data-testid="auto-unreviewed-quoted-review"]').isExisting(),false);
  const total=await count();
  await $('[data-testid="toggle-filters"]').click();await chooseOption('filter-state','اعتُمد تلقائيًا ولم يُراجع');
  await browser.waitUntil(async()=>await count()===String(expected.length),{timeoutMsg:'the filter did not list the automatic approvals'});
  assert.deepEqual(await shownRows(),expected);
  await browser.saveScreenshot(path.join(evidence,'kin27-auto-unreviewed-filter-ar.png'));
  // Close the filter panel, as vault.e2e does, before using the list.
  await $('[data-testid="toggle-filters"]').click();await $('[data-filter="state"]').waitForDisplayed();
  await $(`[data-testid="skill-${id}"] .skill-select`).click();
  await $('[data-testid="detail-auto-unreviewed"]').waitForDisplayed();
  assert.equal(await $('[data-testid="detail-auto-unreviewed"]').getText(),'اعتُمد تلقائيًا ولم يُراجع');
  assert.match(await $('[data-testid="keep-description-help"]').getText(),/اعتمده النظام تلقائيًا بعد التصنيف/);
  const keep=$('[data-testid="keep-description"]');await keep.waitForEnabled();
  assert.equal(await keep.getText(),'أبقِ هذا الوصف');
  await keep.scrollIntoView({block:'center'});await browser.saveScreenshot(path.join(evidence,'kin27-keep-description-ar.png'));
  await keep.click();
  // Keep: the same text, a new approval time, its own commit, out of the filter.
  // The keep is done once its commit is there: the list can drop the skill a moment before.
  await browser.waitUntil(async()=>git(['log','-1','--format=%s'])===`Review description for ${id}: keep`,{timeout:15000,timeoutMsg:'«أبقِ هذا الوصف» made no commit of its own'});
  assert.ok(!listed().includes(id),'«أبقِ هذا الوصف» did not take the skill out of the filter');
  const after=cli(['show',id]).metadata.description;
  assert.equal(after.active,'improved');assert.equal(after.improved,before.improved);assert.notEqual(after.approved_at,before.approved_at);
  await browser.waitUntil(async()=>await count()===String(expected.length-1),{timeoutMsg:'the window still lists the kept description'});
  assert.ok(!(await shownRows()).includes(id));
  assert.equal(await $(`[data-testid="auto-unreviewed-${id}"]`).isExisting(),false);
  // Undo of the keep brings it back into the filter.
  await undoUI();
  await browser.waitUntil(async()=>listed().includes(id),{timeoutMsg:'undo did not bring the skill back'});
  await browser.waitUntil(async()=>await count()===String(expected.length),{timeoutMsg:'the window did not list the skill again after undo'});
  assert.deepEqual(await shownRows(),expected);
  // Remove the filter: the whole list again.
  await $('[data-filter="state"]').click();
  await browser.waitUntil(async()=>await count()===total,{timeoutMsg:'removing the filter did not restore the list'});
  writeFileSync(path.join(evidence,'kin27-auto-unreviewed.json'),JSON.stringify({id,listed:expected,kept:{before:before.approved_at,after:after.approved_at},undo_restored:true,fixture_provider:true,paid_calls:0},null,2)+'\n');
 });
});
