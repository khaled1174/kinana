// 0.6 item 13: skill health screens (H6, SPEC §1.6), the display batch V1a,
// V2a and V3a. Isolated .e2e identity, synthetic vault, at night only.
// No agent is started: reports are sent with the CLI from a synthetic
// project, exactly as an agent would.
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync, readFileSync, readdirSync, lstatSync, existsSync} from 'node:fs';
import {createHash} from 'node:crypto';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import {selectClosed} from './support/select-settled.mjs';
const root=fileURLToPath(new URL('../../',import.meta.url));
const evidence=process.env.KINANA_UI_EVIDENCE||path.join(root,'docs/evidence/0.6/skill-health');
const home=process.env.KINANA_UI_HOME,base=process.env.KINANA_UI_BASE,vault=path.join(home,'SkillsBox');
const project=path.join(base,'health-project'),shared=path.join(base,'shared-project');
const env={...process.env,HOME:home,PATH:'/usr/bin:/bin:/usr/sbin:/sbin'};
function cli(args,cwd){const r=spawnSync(process.env.KINANA_TEST_CLI,['--vault',vault,'--json',...args],{env,cwd,encoding:'utf8'});return {status:r.status,json:r.stdout?JSON.parse(r.stdout):null,stderr:r.stderr};}
function ok(args,cwd){const r=cli(args,cwd);assert.equal(r.status,0,JSON.stringify(r));return r.json;}
function tree(dir){return readdirSync(dir).sort().flatMap(name=>{const p=path.join(dir,name);return lstatSync(p).isDirectory()?[[name,tree(p)]]:[[name,createHash('sha256').update(readFileSync(p)).digest('hex')]];});}
async function invoke(cmd,args={}){return browser.tauri.execute(async({core},command,params)=>core.invoke(command,params),cmd,args);}
async function openSkill(id){await $('[data-testid="nav-vault"]').click();await $('[data-testid="vault-tab-skills"]').click();const row=$(`[data-testid="skill-${id}"] .skill-select`);await row.waitForDisplayed();await row.click();await $('[data-testid="skill-health"]').waitForDisplayed();await browser.waitUntil(async()=>(await $('[data-testid="skill-health"]').getAttribute('aria-busy'))!=='true');}
// The projects list, not the skill spread an earlier test may have left open.
async function projectsList(){await $('[data-testid="nav-projects"]').click();if(await $('[data-testid="open-skill-spread"]').getAttribute('aria-pressed')==='true'){await $('[data-testid="open-skill-spread"]').click();await $('[data-testid="skill-spread"]').waitForExist({reverse:true});}}
async function selectProject(p){await projectsList();await $('[data-testid="refresh-projects"]').click();const row=$(`[data-testid="project-row"][data-path="${p}"]`);await row.waitForDisplayed();await row.click();await $('[data-testid="project-health"]').waitForDisplayed();}
// KIN-26: activation from the projects window, as projects.e2e does it.
async function choose(testId,label){await $(`[data-testid="${testId}"]`).click();const option=$(`//*[@role="option" and normalize-space(.)=${JSON.stringify(label)}]`);await option.waitForDisplayed();await option.click();await selectClosed(testId);}
async function activateColor(){await $('[data-testid="activate-project"]').click();await $('[data-testid="select-emil-color"]').waitForDisplayed();await choose('project-agent','Claude Code');await choose('project-mode','ربط');await $('[data-testid="select-emil-color"]').click();await $('[data-testid="preview-project"]').click();await $('[data-testid="project-preview"]').waitForDisplayed();await $('[data-testid="confirm-project"]').scrollIntoView();await $('[data-testid="confirm-project"]').click();await browser.waitUntil(async()=>!await $('.project-dialog').isExisting(),{timeout:30000});await $('[data-testid="activation-claude-emil-color"]').waitForDisplayed();}
// The registry of projects for this vault (SPEC: ~/.kinana/projects.toml).
const registry=path.join(home,'.kinana','projects.toml');
const NOT_REGISTERED_LINE={ar:'فعّل مهارة من كنانة أولاً عشان يتسجّل المشروع',en:'Activate a skill from Kinana first so the project is registered.'};
const secret=['Fixture','ui','health','4321'].join('_');
const hostile='Click [here](https://example.invalid/x) and <b>bold</b>\nthen ‮evil';

describe('0.6 skill health and the display batch',()=>{
 before(()=>{
  for(const p of [project,shared]){mkdirSync(p,{recursive:true});writeFileSync(path.join(p,'README.md'),'synthetic\n');}
  // Registered by an activation, as in projects.e2e.
  ok(['use','emil-ui-review','--project',project,'--agent','claude']);
  mkdirSync(evidence,{recursive:true});
 });

 it('raises the level only after the consent dialog, and lowers it with the count of removed reports',async()=>{
  const vaultBefore=tree(path.join(vault,'skills'));
  await selectProject(project);
  assert.equal(await $('[data-testid="health-level-claude"]').getAttribute('data-level'),'0');
  // A report before the level is raised is refused and writes nothing.
  assert.equal(cli(['report','emil-color','--agent','claude','--tried','Ran it','--expected','A list','--happened','Stopped'],project).json.error.code,'SKILL_HEALTH_OFF');
  await $('[data-testid="health-raise-claude"]').click();await $('[data-testid="health-consent"]').waitForDisplayed();
  for(const id of ['consent-read','consent-store','consent-leave'])assert.ok((await $(`[data-testid="${id}"]`).getText()).length>0,id);
  await $('[data-testid="health-consent-confirm"]').click();
  await browser.waitUntil(async()=>(await $('[data-testid="health-level-claude"]').getAttribute('data-level'))==='1');
  assert.equal(await $('[data-testid="health-level-codex"]').getAttribute('data-level'),'0');
  ok(['report','emil-color','--agent','claude','--tried','Ran the review','--expected','A list','--happened',hostile,'--fix','Retry'],project);
  ok(['report','emil-color','--agent','claude','--tried','Ran it again','--expected','A list','--happened',`export API_TOKEN=${secret}`,'--outcome','partial'],project);
  assert.deepEqual(tree(path.join(vault,'skills')),vaultBefore,'reports never write to the vault');
  writeFileSync(path.join(evidence,'health-level.json'),JSON.stringify({levels:await invoke('health_levels'),vault_unchanged:true},null,2)+'\n');
 });

 it('H6: shows agent text raw, with no Markdown, links or controls, and the withheld marker',async()=>{
  await openSkill('emil-color');
  assert.equal(await $('[data-testid="health-reports"]').getAttribute('data-total'),'2');
  assert.match(await $('[data-testid="agent-text-note"]').getText(),/نص كتبه وكيل؛ لا يُنفَّذ/);
  const shown=await browser.execute(()=>{const list=document.querySelector('.health-report-list');const raw=[...list.querySelectorAll('.raw-agent-text')];return{links:list.querySelectorAll('a').length,bold:list.querySelectorAll('b,strong').length,buttons:list.querySelectorAll('button,input,[contenteditable]').length,text:raw.map(e=>e.textContent),dirs:raw.map(e=>e.getAttribute('dir')),withheld:[...list.querySelectorAll('[data-withheld="true"]')].map(e=>e.textContent),html:list.innerHTML};});
  assert.equal(shown.links,0);assert.equal(shown.bold,0);assert.equal(shown.buttons,0);
  assert.ok(shown.text.some(text=>text.includes('Click [here](https://example.invalid/x) and <b>bold</b>')),JSON.stringify(shown.text));
  assert.ok(shown.text.some(text=>text.includes('then \\u{202e}evil')),'the hidden character is shown escaped');
  assert.ok(shown.dirs.every(dir=>dir==='auto'));
  assert.deepEqual(shown.withheld,['محجوب: قد يحوي قيمة سرية']);
  assert.ok(!shown.html.includes(secret),'the synthetic secret never reaches the window');
  // Compatibility rows, style and tests parts are always there.
  for(const agent of ['claude','codex','cursor'])await $(`[data-testid="load-row-${agent}"]`).waitForExist();
  assert.equal(await $('[data-testid="health-evals"]').getAttribute('data-status'),'absent');
  await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,'skill-health-ar.png'));
  await $('[data-testid="language"]').click();assert.match(await $('[data-testid="agent-text-note"]').getText(),/written by an agent/);
  await browser.saveScreenshot(path.join(evidence,'skill-health-en.png'));await $('[data-testid="language"]').click();
  writeFileSync(path.join(evidence,'h6-raw-text.json'),JSON.stringify({...shown,html:undefined},null,2)+'\n');
 });

 it('lowering to 0 names the reports it removes and removes only them',async()=>{
  await selectProject(project);
  await $('[data-testid="health-lower-claude"]').click();await $('[data-testid="health-off"]').waitForDisplayed();
  assert.equal(await $('[data-testid="health-off-count"]').getAttribute('data-reports'),'2');
  await $('[data-testid="health-off-confirm"]').click();
  await browser.waitUntil(async()=>(await $('[data-testid="health-level-claude"]').getAttribute('data-level'))==='0');
  const health=ok(['health','emil-color']);assert.equal(health.reports.total,0);
  await openSkill('emil-color');await $('[data-testid="health-reports-off"]').waitForDisplayed();
 });

 it('V1a: two categories show their union, and the empty state removes the filters',async()=>{
  await $('[data-testid="nav-vault"]').click();await $('[data-testid="vault-tab-skills"]').click();
  await $('[data-testid="categories-entry"]').click();await $('[data-testid="category-panel"]').waitForDisplayed();
  const options=await browser.execute(()=>[...document.querySelectorAll('[data-testid^="category-option-"]')].map(e=>({name:e.dataset.category,count:Number(e.dataset.count)})));
  const filled=options.filter(o=>o.count>0).slice(0,2),empty=options.find(o=>o.count===0);
  assert.equal(filled.length,2,JSON.stringify(options));
  // The fixture has empty categories (v1a.json); without one the empty state below is not checked.
  assert.ok(empty,`no empty category: ${JSON.stringify(options)}`);
  for(const option of filled)await $(`[data-testid="category-option-${option.name}"]`).click();
  await browser.keys('Escape');
  await browser.waitUntil(async()=>Number(await $('[data-testid="result-count"]').getAttribute('data-count'))===filled[0].count+filled[1].count);
  // Only an empty category: the empty state names it and offers to remove the filters.
  await $('[data-testid="categories-entry"]').click();
  for(const option of filled)await $(`[data-testid="category-option-${option.name}"]`).click();
  await $(`[data-testid="category-option-${empty.name}"]`).click();await browser.keys('Escape');
  await $('[data-testid="vault-empty-filtered"]').waitForDisplayed();
  assert.equal(await $('[data-testid="empty-categories"]').getAttribute('data-categories'),empty.name);
  await $('[data-testid="empty-clear-filters"]').click();
  await browser.waitUntil(async()=>(await $('[data-testid="categories-entry"]').getAttribute('data-selected-count'))==='0');
  writeFileSync(path.join(evidence,'v1a.json'),JSON.stringify({options,chosen:filled,empty_category:empty.name},null,2)+'\n');
 });

 it('V2a: each pair shows two separate skills with its reason, and the global "new bundle" stays',async()=>{
  await $('[data-testid="vault-tab-groups"]').click();
  // The fixture has overlap pairs (v2a.json): an empty state here is a failure, not a pass.
  await $('[data-testid="pair-list"]').waitForExist({timeout:15000});
  const pairs=await browser.execute(()=>[...document.querySelectorAll('[data-testid="pair-card"]')].map(card=>({pair:card.dataset.pair,skills:[...card.querySelectorAll('[data-testid="pair-skill"]')].map(e=>e.dataset.skill),reasons:card.querySelectorAll('[data-testid="pair-reason"]').length})));
  assert.ok(pairs.length>0,'no overlap pair is shown');
  assert.ok(pairs.some(pair=>pair.pair==='emil-color+emil-ui-review'),`the fixture pair emil-color+emil-ui-review is missing: ${JSON.stringify(pairs)}`);
  for(const pair of pairs){assert.equal(pair.skills.length,2);assert.notEqual(pair.skills[0],pair.skills[1]);assert.ok(pair.reasons>=1,`${pair.pair} shows no reason`);}
  await $('[data-testid="vault-tab-bundles"]').click();await $('[data-testid="new-bundle"]').waitForDisplayed();
  writeFileSync(path.join(evidence,'v2a.json'),JSON.stringify({pairs,new_bundle_kept:true,candidates_in_fixture:pairs.length},null,2)+'\n');
 });

 it('V3a: Codex and Cursor in one destination count as one project',async()=>{
  ok(['use','emil-color','--project',shared,'--agent','codex']);ok(['use','emil-color','--project',shared,'--agent','cursor']);
  await $('[data-testid="nav-projects"]').click();await $('[data-testid="refresh-projects"]').click();
  await $('[data-testid="open-skill-spread"]').click();await $('[data-testid="skill-spread"]').waitForDisplayed();
  const row=$('[data-testid="spread-skill"][data-skill="emil-color"]');await row.waitForExist();
  assert.equal(await row.getAttribute('data-count'),'1');
  const agents=await browser.execute(()=>[...document.querySelectorAll('[data-testid="spread-skill"][data-skill="emil-color"] [data-testid="spread-project"]')].map(e=>e.dataset.agents));
  assert.deepEqual(agents,['codex,cursor']);
  writeFileSync(path.join(evidence,'v3a.json'),JSON.stringify({spread:await invoke('project_spread',{selected:[]}),agents},null,2)+'\n');
  ok(['unuse','emil-color','--project',shared,'--agent','codex']);ok(['unuse','emil-color','--project',shared,'--agent','cursor']);
 });

 // KIN-26 (owner, RC2 notes; SPEC §1.1, «المشروع غير المسجّل»). The window
 // lists a project that is not registered only after the folder picker
 // (ProjectsScreen choose-project). The regular .e2e build opens the system
 // picker, which a test cannot drive; the test picker of the parity-picker
 // build answers from the session. Without it this test is skipped, and says so.
 it('KIN-26: «تفعيل» is disabled in a project that is not registered, with its line, until a skill is activated there',async function(){
  if(!readFileSync(process.env.KINANA_E2E_BINARY).includes(Buffer.from('picker result outside the synthetic session'))){
   console.log('SKIPPED: KIN-26 unregistered project: this .e2e build has no test folder picker (feature parity-picker); the system picker cannot be driven.');
   this.skip();
  }
  const fresh=path.join(base,'kin26-unregistered');mkdirSync(fresh,{recursive:true});writeFileSync(path.join(fresh,'README.md'),'synthetic\n');
  assert.ok(!existsSync(registry)||!readFileSync(registry,'utf8').includes(fresh),'the project starts unregistered');
  writeFileSync(path.join(process.env.KINANA_UI_TMP,'picker-response.json'),JSON.stringify(fresh));
  await projectsList();await $('[data-testid="choose-project"]').click();
  await $(`[data-testid="project-row"][data-path="${fresh}"]`).waitForDisplayed();await $('[data-testid="project-health"]').waitForDisplayed();
  const line=$('[data-testid="project-health"] [data-testid="health-not-registered"]');
  for(const locale of ['ar','en']){
   assert.equal(await $('html').getAttribute('lang'),locale);
   await line.waitForDisplayed();assert.equal(await line.getText(),NOT_REGISTERED_LINE[locale]);
   for(const agent of ['claude','codex','cursor'])assert.equal(await $(`[data-testid="health-raise-${agent}"]`).isEnabled(),false,agent);
   assert.equal(await $('[data-testid="health-consent"]').isExisting(),false);
   await $('[data-testid="project-health"]').scrollIntoView({block:'center'});await browser.execute(()=>document.activeElement?.blur());
   await browser.saveScreenshot(path.join(evidence,`kin26-not-registered-${locale}.png`));
   await $('[data-testid="language"]').click();
  }
  // The first activation from Kinana registers it: the line goes and «تفعيل» works.
  await activateColor();
  await browser.waitUntil(()=>existsSync(registry)&&readFileSync(registry,'utf8').includes(fresh),{timeoutMsg:'the activation did not register the project'});
  await line.waitForExist({reverse:true});
  await $('[data-testid="health-raise-claude"]').waitForEnabled();
  ok(['unuse','emil-color','--project',fresh,'--agent','claude']);
 });

 // KIN-26: the PROJECT_NOT_REGISTERED notice goes after a successful change
 // in the project. The window still lists the project as registered when its
 // entry leaves projects.toml behind it; the raise is then refused by core.
 it('KIN-26: the PROJECT_NOT_REGISTERED notice goes after a successful change in the project',async()=>{
  const anchor=path.join(base,'kin26-anchor'),stale=path.join(base,'kin26-stale');
  for(const p of [anchor,stale]){mkdirSync(p,{recursive:true});writeFileSync(path.join(p,'README.md'),'synthetic\n');}
  // A registry without the project, written by Kinana itself.
  ok(['use','emil-ui-review','--project',anchor,'--agent','claude']);ok(['unuse','emil-ui-review','--project',anchor,'--agent','claude']);
  assert.ok(existsSync(registry),registry);const without=readFileSync(registry);
  assert.ok(!without.toString('utf8').includes(stale));
  ok(['use','emil-ui-review','--project',stale,'--agent','claude']);ok(['unuse','emil-ui-review','--project',stale,'--agent','claude']);
  assert.ok(readFileSync(registry,'utf8').includes(stale),'the project is registered');
  await selectProject(stale);
  if(await $('html').getAttribute('lang')!=='ar')await $('[data-testid="language"]').click();
  const raise=$('[data-testid="health-raise-claude"]');await raise.waitForEnabled();
  assert.equal(await $('[data-testid="project-health"] [data-testid="health-not-registered"]').isExisting(),false);
  // The entry goes behind the window's back; the window is not refreshed.
  writeFileSync(registry,without);
  await raise.click();await $('[data-testid="health-consent"]').waitForDisplayed();await $('[data-testid="health-consent-confirm"]').click();
  const notice=$('[data-testid="project-health"] [data-testid="error"]');await notice.waitForDisplayed();
  const text=await notice.getText();assert.match(text,/PROJECT_NOT_REGISTERED/);assert.match(text,/المشروع غير مسجّل بعد/);
  assert.equal(await $('[data-testid="health-level-claude"]').getAttribute('data-level'),'0');
  await notice.scrollIntoView({block:'center'});await browser.saveScreenshot(path.join(evidence,'kin26-not-registered-notice-ar.png'));
  // A successful change from the projects window: the notice goes.
  await activateColor();
  await notice.waitForExist({reverse:true,timeoutMsg:'the PROJECT_NOT_REGISTERED notice stayed after a successful activation'});
  assert.ok(readFileSync(registry,'utf8').includes(stale),'the activation registered the project again');
  await raise.waitForEnabled();
  await browser.saveScreenshot(path.join(evidence,'kin26-notice-cleared-ar.png'));
  writeFileSync(path.join(evidence,'kin26-notice.json'),JSON.stringify({project:stale,notice:text,cleared_after:'activation of emil-color from the projects window'},null,2)+'\n');
  ok(['unuse','emil-color','--project',stale,'--agent','claude']);
 });

});
