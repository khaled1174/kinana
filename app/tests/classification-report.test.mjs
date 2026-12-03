import assert from 'node:assert/strict';
import {test} from 'node:test';
import {readFileSync,readdirSync,statSync} from 'node:fs';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {approvesAfterRun,classificationOutcome,itemReason,piResumeStarts,showProviderDetails,STOPS_THAT_ASK,windowAgent} from '../src/lib/classification.ts';
import {reasonText} from '../src/reasons.ts';

const app=fileURLToPath(new URL('..',import.meta.url));
const skill=(id,reason_code,classified_by='keywords',proposal_created=false)=>({id,classified_by,proposal_created,reason_code});

test('a stopped run shows the translated cause from its only provider', () => {
 const failed = {agent: 'claude', status: 'failed', reason_code: 'AGENT_TOOLS_NOT_ISOLATED', planned_calls: 0};
 const stop = {reason_code: 'AGENT_CLAUDE_UNAVAILABLE', providers: [failed]};
 const planned = {agent: 'claude', status: 'planned', planned_calls: 1};
 assert.equal(showProviderDetails(stop.providers, true), true);
 for (const locale of ['ar', 'en']) {
  const detail = reasonText(failed.reason_code, locale);
  assert.notEqual(detail, reasonText(stop.reason_code, locale));
  assert.notEqual(detail, reasonText('UNKNOWN_REASON', locale));
 }
 assert.equal(showProviderDetails([planned], false), false);
 assert.equal(showProviderDetails([planned], true), false);
 assert.equal(showProviderDetails([], true), false);
 assert.equal(showProviderDetails([planned, {agent: 'codex', status: 'unsupported', planned_calls: 0}], false), true);
});

test('one cause shared by every fallback is shown once, not as a generic failure',()=>{
 const items=Array.from({length:45},(_,i)=>skill(`s${i}`,'AGENT_EXECUTABLE_NOT_FOUND'));
 const outcome=classificationOutcome(items);
 assert.deepEqual(outcome,{fallback:true,allFallback:true,sharedReason:'AGENT_EXECUTABLE_NOT_FOUND'});
 assert.equal(itemReason(items[0],outcome),undefined);
 assert.match(reasonText(outcome.sharedReason,'ar'),/~\/\.local\/bin/);
 assert.match(reasonText(outcome.sharedReason,'ar'),/لم يُشغَّل Claude/);
});

test('mixed causes are named next to each skill; proposals carry none',()=>{
 const items=[skill('a','AGENT_TOOLS_NOT_ISOLATED'),skill('b','AGENT_TIMEOUT'),skill('c',undefined,'claude',true)];
 const outcome=classificationOutcome(items);
 assert.deepEqual(outcome,{fallback:true,allFallback:false,sharedReason:undefined});
 assert.deepEqual(items.map(item=>itemReason(item,outcome)),['AGENT_TOOLS_NOT_ISOLATED','AGENT_TIMEOUT',undefined]);
 assert.match(reasonText('AGENT_TOOLS_NOT_ISOLATED','ar'),/إضافات Claude Code/);
 assert.match(reasonText('AGENT_TOOLS_NOT_ISOLATED','ar'),/العزل/);
});

test('every fallback code the core emits has its own translated reason',()=>{
 const core=['agent_runner.rs','agent_runner/pi.rs','executables.rs'].map(file=>readFileSync(path.join(app,'../crates/core/src',file),'utf8')).join('\n');
 const codes=new Set([...core.matchAll(/"((?:AGENT_[A-Z_]+)|INVALID_AGENT_PROPOSAL)"/g)].map(m=>m[1]));
 codes.delete('AGENT_USAGE_LIMIT');// a stop, reported by the stopped banner, never a per-skill fallback
 assert.ok(codes.has('AGENT_EXECUTABLE_NOT_FOUND')&&codes.has('AGENT_TOOLS_NOT_ISOLATED'),[...codes].join());
 const unknown=reasonText('NO_SUCH_CODE','ar');
 for(const code of codes)for(const language of ['ar','en']){
  const text=reasonText(code,language);
  assert.notEqual(text,reasonText('NO_SUCH_CODE',language),code);
  assert.doesNotMatch(text,/تعذّر التصنيف عبر الوكيل|Agent classification failed/,code);
 }
 assert.ok(unknown);
});

test('the interface never shows development paths such as docs/ or the calibration log',()=>{
 const files=[];
 const walk=directory=>{for(const name of readdirSync(directory)){const file=path.join(directory,name);if(statSync(file).isDirectory())walk(file);else if(/\.(tsx?|css|html)$/.test(name))files.push(file);}};
 walk(path.join(app,'src'));
 assert.ok(files.length>10);
 for(const file of files){
  const text=readFileSync(file,'utf8'),name=path.relative(app,file);
  assert.doesNotMatch(text,/["'`/]docs\//,`${name} contains a docs/ path`);
  // bridge.ts only declares the field so the estimate can be sent back unchanged.
  if(!name.endsWith('bridge.ts'))assert.doesNotMatch(text,/source_log/,`${name} reads the calibration source log`);
 }
});

test('the window offers the choice after exactly the stops the CLI exits 2 for',()=>{
 const core=readFileSync(path.join(app,'../crates/core/src/classify.rs'),'utf8');
 const list=core.match(/pub const STOPS_THAT_ASK: \[&str; \d+\] = \[([^\]]*)\]/);
 assert.ok(list,'STOPS_THAT_ASK not found in classify.rs');
 assert.deepEqual([...list[1].matchAll(/"([A-Z_]+)"/g)].map(m=>m[1]),STOPS_THAT_ASK);
 // A named agent at a limit, out of credit or signed out asks too (owner, 2026-11-18).
 for(const code of ['AGENT_USAGE_LIMIT','AGENT_CREDIT_EXHAUSTED','AGENT_NOT_LOGGED_IN'])assert.ok(STOPS_THAT_ASK.includes(code),code);
 for(const code of STOPS_THAT_ASK)for(const language of ['ar','en'])assert.notEqual(reasonText(code,language),reasonText('NO_SUCH_CODE',language),code);
});


test('the Pi review notice uses only versions from the named Pi refusal', async()=>{
 const {unreviewedPiVersion}=await import('../src/lib/classification.ts');
 const pending='Pi 1.6.1 is pending review; accepted versions: 1.5.2. Pi was given no prompt.';
 const pi={agent:'pi',status:'failed',reason_code:'AGENT_VERSION_UNVERIFIED',planned_calls:0};
 assert.deepEqual(unreviewedPiVersion(pending,[pi]),{installed:'1.6.1',accepted:'1.5.2'});
 assert.equal(unreviewedPiVersion(pending,[{...pi,agent:'claude'}]),undefined);
 assert.equal(unreviewedPiVersion(pending.replace('1.6.1','unrecognized'),[pi]),undefined);
});

test('0.7: an unreviewed Pi asks to run isolated only from its own stop, for its exact version',async()=>{
 const {isolatedPiAsk,isolatedPiWarning}=await import('../src/lib/classification.ts');
 const pi={agent:'pi',status:'failed',reason_code:'PI_UNREVIEWED_CONFIRMATION_REQUIRED'};
 const message="No requested provider could classify 'ui'. (pi: PI_UNREVIEWED_CONFIRMATION_REQUIRED: Pi 1.8.0 was not reviewed. It runs isolated: it cannot run commands, write, or read outside its own files. But it reads your Pi sign-in data and can send it to the provider's address. Confirm to run it isolated (CLI: --pi-unreviewed 1.8.0). Pi was not started and was sent no text.)";
 assert.deepEqual(isolatedPiAsk(message,[pi]),{version:'1.8.0'});
 // Another provider's stop, another code, or text without the warning: no ask.
 assert.equal(isolatedPiAsk(message,[{...pi,agent:'claude'}]),undefined);
 assert.equal(isolatedPiAsk(message,[{...pi,reason_code:'PI_SANDBOX_CHECK_FAILED'}]),undefined);
 assert.equal(isolatedPiAsk(message,[{...pi,reason_code:'PI_PROVIDER_NOT_IN_TABLE'}]),undefined);
 assert.equal(isolatedPiAsk('Pi 1.8.0 is pending review; accepted versions: 1.7.0.',[pi]),undefined);
 // The warning names what the sandbox stops and what it cannot.
 assert.match(isolatedPiWarning.ar,/لا يشغّل أوامر، ولا يكتب، ولا يقرأ خارج ملفاته/);
 assert.match(isolatedPiWarning.ar,/يقرأ بيانات دخولك إلى Pi ويستطيع إرسالها إلى عنوان المزوّد/);
 assert.match(isolatedPiWarning.en,/can send it to the provider's address/);
});

test('0.7: the Pi model list reads the version from its own isolated-run refusal',async()=>{
 const {isolatedPiVersion}=await import('../src/lib/classification.ts');
 const message="Pi 1.8.0 was not reviewed. It runs isolated: it cannot run commands, write, or read outside its own files. But it reads your Pi sign-in data and can send it to the provider's address. Confirm to run it isolated (CLI: --pi-unreviewed 1.8.0). Pi was not started and was sent no text.";
 assert.deepEqual(isolatedPiVersion(message),{version:'1.8.0'});
 assert.equal(isolatedPiVersion('Pi 1.8.0 is pending review; accepted versions: 1.7.0.'),undefined);
 assert.equal(isolatedPiVersion('Pi `rm -rf` was not reviewed. It runs isolated: '),undefined);
});

test('a run that only skipped reloads the open panel without offering Undo', async () => {
 const {afterClassification} = await import('../src/lib/classification.ts');
 const skipped = [{id: 'a', agent: 'claude', reason_code: 'AGENT_TIMEOUT', skipped_at: '2026-12-01T10:00:00Z'}];
 assert.equal(afterClassification({committed: true}), 'refresh');
 assert.equal(afterClassification({committed: false, auto_approved: {commit: 'c'}}), 'refresh');
 assert.equal(afterClassification({committed: true, skipped}), 'refresh');
 assert.equal(afterClassification({committed: false, skipped}), 'reload');
 assert.equal(afterClassification({committed: false, skipped: []}), 'none');
 assert.equal(afterClassification({committed: false}), 'none');
});

test('after the automatic approval is undone in the dialog, the run no longer offers Undo (N1)', async () => {
 const {afterClassification} = await import('../src/lib/classification.ts');
 const {undoOfferAfter} = await import('../src/lib/undo-offer.ts');
 const report = {committed: true, auto_approved: {commit: 'approval', ids: ['a']}};
 assert.equal(afterClassification(report), 'refresh');
 // Core reverted the approval commit with a new commit at HEAD; the vault
 // Undo reverts HEAD, so offering it would revert the revert.
 assert.equal(afterClassification(report, true), 'undone');
 assert.equal(afterClassification({committed: false, auto_approved: {commit: 'approval', ids: ['a']}}, true), 'undone');
 assert.equal(undoOfferAfter(true, afterClassification(report, true)), false);
});

// Cross-review of 63: the report shape of crates/core/tests/classify.rs
// xr_hole_63 (classified again without a commit; its skip record removed).
test('xr hole 63: a run that cleared a skip record reloads the open panel', async () => {
 const {afterClassification} = await import('../src/lib/classification.ts');
 const report = {committed: false, items: [{id: 'api-review', classified_by: 'keywords', proposal_created: false}], skipped: []};
 assert.equal(afterClassification(report), 'reload');
});

// 02 (owner, 2026-12-02): «وافق وصنّف عبر Pi» resumes the remaining skills
// through Pi at once. The window names Pi from then on, never the `auto`
// order of its preview, and starts by itself once that preview is loaded.
test('a resume approved for Pi names Pi and starts without a second confirmation', () => {
 assert.equal(windowAgent('auto','pc3.x'),'pi');
 assert.equal(windowAgent('auto',undefined),'auto');
 assert.equal(windowAgent('claude',undefined),'claude');
 assert.equal(windowAgent(undefined,'pc3.x'),undefined);
 const ready={approved:true,preview:true,loading:false,running:false};
 assert.equal(piResumeStarts(ready),true);
 for(const not of [{approved:false},{preview:false},{loading:true},{running:true}])
  assert.equal(piResumeStarts({...ready,...not}),false,JSON.stringify(not));
 // The window keeps the approval box's own wording and the engine's resume.
 const dialog=readFileSync(path.join(app,'src/components/ClassifyDialog.tsx'),'utf8');
 assert.match(dialog,/piResumeStarts\(/);
 assert.match(readFileSync(path.join(app,'src-tauri/src/bridge.rs'),'utf8'),/options\.pi_resume = pi_confirmation\.is_some\(\);/);
});

// 03 (owner, 2026-12-02): the note on automatic approval follows the setting
// core read for this preview, which the start must still match; the window
// no longer keeps the value it read when it opened.
test('the automatic approval note follows the preview, not the setting read at open', () => {
 assert.equal(approvesAfterRun({agent:'auto',estimated_tokens:{auto_approve:true}}),true);
 assert.equal(approvesAfterRun({agent:'claude',estimated_tokens:{auto_approve:false}}),false);
 assert.equal(approvesAfterRun({agent:'keywords',estimated_tokens:{}}),false);
 assert.equal(approvesAfterRun({agent:'pi',estimated_tokens:{}}),false);
 assert.equal(approvesAfterRun(undefined),false);
 const dialog=readFileSync(path.join(app,'src/components/ClassifyDialog.tsx'),'utf8');
 assert.doesNotMatch(dialog,/auto_approve_descriptions/);
 assert.match(dialog,/approvesAfterRun\(preview\)/);
});
