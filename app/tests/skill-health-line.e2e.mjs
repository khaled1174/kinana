// 0.7 level 1, option B (owner decisions 2026-11-30): Kinana's block in the
// project's CLAUDE.local.md. The consent dialog, the write and the file's
// bytes, removal through the button and through lowering the level to 0,
// and the AGENTS.md refusal. Isolated .e2e identity, synthetic projects; no
// agent is started and nothing outside the test's own folders is touched.
// Run it on its own with --spec, like skill-health.e2e.mjs.
import assert from 'node:assert/strict';
import {mkdirSync, writeFileSync, readFileSync, existsSync, readdirSync, unlinkSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
const root=fileURLToPath(new URL('../../',import.meta.url));
const evidence=process.env.KINANA_UI_EVIDENCE||path.join(root,'docs/evidence/0.7/skill-health-line');
const home=process.env.KINANA_UI_HOME,base=process.env.KINANA_UI_BASE,vault=path.join(home,'SkillsBox');
const project=path.join(base,'line-project'),agentsOnly=path.join(base,'agents-project');
const local=path.join(project,'CLAUDE.local.md');
const env={...process.env,HOME:home,PATH:'/usr/bin:/bin:/usr/sbin:/sbin'};
const BLOCK='<!-- kinana:skill-health:start -->\nIf a skill fails, load the `kinana` skill and follow its instruction for failed skills.\n<!-- kinana:skill-health:end -->\n';
function cli(args,cwd){const r=spawnSync(process.env.KINANA_TEST_CLI,['--vault',vault,'--json',...args],{env,cwd,encoding:'utf8'});return {status:r.status,json:r.stdout?JSON.parse(r.stdout):null,stderr:r.stderr};}
function ok(args,cwd){const r=cli(args,cwd);assert.equal(r.status,0,JSON.stringify(r));return r.json;}
async function invoke(cmd,args={}){return browser.tauri.execute(async({core},command,params)=>core.invoke(command,params),cmd,args);}
async function selectProject(p){await $('[data-testid="nav-projects"]').click();await $('[data-testid="refresh-projects"]').click();const row=$(`[data-testid="project-row"][data-path="${p}"]`);await row.waitForDisplayed();await row.click();await $('[data-testid="project-health"]').waitForDisplayed();}
async function raiseClaude(){await $('[data-testid="health-raise-claude"]').click();await $('[data-testid="health-consent"]').waitForDisplayed();await $('[data-testid="health-consent-confirm"]').click();await browser.waitUntil(async()=>(await $('[data-testid="health-level-claude"]').getAttribute('data-level'))==='1');}
async function lineState(){const line=$('[data-testid="health-line"]');return await line.isExisting()?line.getAttribute('data-state'):'hidden';}
async function waitLine(state){await browser.waitUntil(async()=>await lineState()===state,{timeoutMsg:`line state ${state}`});}
async function openConsent(){await $('[data-testid="health-line-add"]').click();await $('[data-testid="health-line-consent"]').waitForDisplayed();}
function names(dir){return readdirSync(dir).sort();}

describe('0.7 level 1: the line in CLAUDE.local.md',()=>{
 before(()=>{
  for(const p of [project,agentsOnly]){mkdirSync(p,{recursive:true});writeFileSync(path.join(p,'README.md'),'synthetic\n');}
  writeFileSync(path.join(agentsOnly,'AGENTS.md'),'Synthetic rules.\n');
  // Registered by an activation, as in skill-health.e2e.
  ok(['use','emil-ui-review','--project',project,'--agent','claude']);
  ok(['use','emil-ui-review','--project',agentsOnly,'--agent','claude']);
  mkdirSync(evidence,{recursive:true});
 });

 it('is offered only for Claude at level 1, off until asked, and the consent dialog says what it writes',async()=>{
  await selectProject(project);
  assert.equal(await lineState(),'hidden');
  await raiseClaude();
  await waitLine('offer');
  assert.equal(await $('[data-testid="health-line-experimental"]').getText(),'تجريبي');
  assert.ok(!existsSync(local),'nothing is written before the dialog');
  await openConsent();
  assert.equal(await $('[data-testid="line-consent-file"]').getAttribute('data-full-path'),local);
  assert.equal(await $('[data-testid="line-consent-change"]').getAttribute('data-change'),'create');
  assert.equal(await $('[data-testid="line-consent-bytes"]').getAttribute('data-bytes'),'156');
  assert.equal(await $('[data-testid="line-consent-block"]').getText(),BLOCK.slice(0,-1));
  assert.equal(await $('[data-testid="line-consent-gitignore"]').getText(),'توصي وثائق Claude Code بإضافة CLAUDE.local.md إلى .gitignore. كنانة لا يعدّل .gitignore.');
  assert.equal(await $('[data-testid="line-consent-session"]').getText(),'يقرأ Claude Code هذا السطر في كل جلسة في هذا المشروع.');
  // No .git in the project root: the git sentence is not shown.
  assert.equal(await $('[data-testid="line-consent-git"]').isExisting(),false);
  await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,'line-consent-create-ar.png'));
  await browser.keys('Escape');
  await $('[data-testid="health-line-consent"]').waitForDisplayed({reverse:true});
  assert.ok(!existsSync(local),'cancelling writes nothing');
  assert.equal(await lineState(),'offer');
 });

 it('appends the block to an existing file byte for byte, and touches no git file',async()=>{
  writeFileSync(local,'Mine.\n');
  mkdirSync(path.join(project,'.git'),{recursive:true});
  const before=names(project);
  await selectProject(project);await waitLine('offer');
  await openConsent();
  assert.equal(await $('[data-testid="line-consent-change"]').getAttribute('data-change'),'append');
  assert.equal(await $('[data-testid="line-consent-git"]').getText(),'إذا كان المشروع مستودع git، سيظهر هذا التغيير في git status. كنانة لا تعمل commit.');
  await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,'line-consent-append-ar.png'));
  await $('[data-testid="health-line-confirm"]').click();
  await waitLine('written');
  assert.equal(readFileSync(local,'utf8'),`Mine.\n\n${BLOCK}`);
  assert.equal(await $('[data-testid="health-line-file"]').getAttribute('data-full-path'),local);
  assert.deepEqual(names(project),before,'no file is added beside it (.gitignore included)');
  assert.deepEqual(readdirSync(path.join(project,'.git')),[]);
  const status=await invoke('health_line_status',{project,agent:'claude'});
  assert.equal(status.record.created_file,false);assert.equal(status.record.inserted_bytes,157);
  writeFileSync(path.join(evidence,'line-written.json'),JSON.stringify({status,file:readFileSync(local,'utf8')},null,2)+'\n');
 });

 it('removes exactly the inserted bytes with the button',async()=>{
  await $('[data-testid="health-line-remove"]').click();await $('[data-testid="health-line-removal"]').waitForDisplayed();
  assert.equal(await $('[data-testid="line-removal-action"]').getAttribute('data-action'),'remove_block');
  await $('[data-testid="health-line-removal-confirm"]').click();
  await waitLine('offer');
  assert.equal(readFileSync(local,'utf8'),'Mine.\n');
  assert.equal((await invoke('health_line_status',{project,agent:'claude'})).record,null);
 });

 it('lowering to 0 offers removing the line, checked by default, and deletes the file Kinana created',async()=>{
  // The file is absent again, so Kinana creates it.
  unlinkSync(local);
  await selectProject(project);await waitLine('offer');
  await openConsent();
  assert.equal(await $('[data-testid="line-consent-change"]').getAttribute('data-change'),'create');
  await $('[data-testid="health-line-confirm"]').click();
  await waitLine('written');
  assert.equal(readFileSync(local,'utf8'),BLOCK);
  await $('[data-testid="health-lower-claude"]').click();await $('[data-testid="health-off"]').waitForDisplayed();
  const box=$('[data-testid="health-off-line"]');
  assert.equal(await box.getAttribute('aria-checked'),'true');
  await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,'health-off-with-line-ar.png'));
  await $('[data-testid="health-off-confirm"]').click();
  await browser.waitUntil(async()=>(await $('[data-testid="health-level-claude"]').getAttribute('data-level'))==='0');
  await waitLine('hidden');
  assert.ok(!existsSync(local),'the file Kinana created and that holds only the block is deleted');
 });

 it('refuses a project that relies on AGENTS.md alone, and writes nothing',async()=>{
  await selectProject(agentsOnly);await raiseClaude();await waitLine('offer');
  await $('[data-testid="health-line-add"]').click();
  const error=$('[data-testid="error"]');await error.waitForDisplayed();
  assert.match(await error.getText(),/SKILL_HEALTH_LINE_AGENTS_MD/);
  assert.match(await $('[data-testid="health-line-agents-md"]').getText(),/المستوى 1 يبقى يعمل في هذا المشروع بدون الكتلة، لكن بدون تبليغ تلقائي/);
  assert.equal(await $('[data-testid="health-line-consent"]').isExisting(),false);
  assert.ok(!existsSync(path.join(agentsOnly,'CLAUDE.local.md')));
  assert.equal(readFileSync(path.join(agentsOnly,'AGENTS.md'),'utf8'),'Synthetic rules.\n');
  await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,'line-agents-md-ar.png'));
 });
});
