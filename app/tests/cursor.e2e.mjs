import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,readdirSync,lstatSync,readlinkSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import path from 'node:path';
import {fileURLToPath} from 'node:url';
import {selectClosed} from './support/select-settled.mjs';
const root=fileURLToPath(new URL('../../',import.meta.url)),evidence=process.env.KINANA_UI_EVIDENCE||path.join(root,'docs/evidence/pre-phase-7-cursor');
const project=path.join(process.env.KINANA_UI_BASE,'مشروع Cursor'),vault=path.join(process.env.KINANA_UI_HOME,'SkillsBox');
async function invoke(command,params={}){return browser.tauri.execute(async({core},command,params)=>core.invoke(command,params),command,params);}
function tree(root){return readdirSync(root).sort().map(name=>{const p=path.join(root,name),m=lstatSync(p);return[name,m.isSymbolicLink()?{link:readlinkSync(p)}:m.isDirectory()?{directory:tree(p)}:{sha256:createHash('sha256').update(readFileSync(p)).digest('hex')}];});}
async function choose(id,label){
  const trigger=$(`[data-testid="${id}"]`);
  await trigger.click();
  const list=$('[role="listbox"][data-state="open"]');
  await list.waitForDisplayed();
  const optionId=await browser.execute(label=>{
    const options=document.querySelectorAll('[role="listbox"][data-state="open"] [role="option"]');
    return [...options].find(entry=>entry.innerText===label)?.dataset.testid;
  },label);
  assert.ok(optionId,label);
  const option=$(`[data-testid="${optionId}"]`);
  await option.waitForClickable();await option.click();
  await selectClosed(id);
}
async function confirm(){await $('[data-testid="confirm-project"]').click();await browser.waitUntil(async()=>!await $('.project-dialog').isExisting());}
describe('Cursor activation support without Cursor classification',()=>{
 it('shows three agent paths and keeps Cursor outside classification choices',async()=>{
  await $('[data-testid="nav-settings"]').click();await browser.waitUntil(async()=>await $$('.agent-settings article').length===3);const settings=await invoke('desktop_settings');const cursor=settings.agents.find(a=>a.name==='cursor');assert.equal(cursor.project_skills,'.agents/skills');assert.equal(cursor.global_skills,path.join(process.env.KINANA_UI_HOME,'.agents/skills'));assert.match(await $('.agent-settings').getText(),/Cursor/);assert.doesNotMatch(await $('.agent-settings').getText(),/تجريبي|Experimental/);assert.match(await $('[data-testid="cursor-editor-support"]').getText(),/manual\/secondary.*غير متحقق.*CLI غير مدعوم/);await browser.setWindowSize(1100,900);await browser.saveScreenshot(path.join(evidence,'cursor-settings-ar.png'));await $('[data-testid="language"]').click();assert.doesNotMatch(await $('.agent-settings').getText(),/Experimental/);assert.match(await $('[data-testid="cursor-editor-support"]').getText(),/Cursor editor supported.*manual\/secondary unverified.*CLI unsupported/);await browser.saveScreenshot(path.join(evidence,'cursor-settings-en.png'));await $('[data-testid="language"]').click();await $('[data-testid="settings-tab-sources"]').click();await $('[data-testid="settings-agent"]').click();const choices=await browser.execute(()=>Array.from(document.querySelectorAll('[role="option"]')).map(o=>o.textContent));assert.ok(!choices.some(s=>s.includes('Cursor')));await browser.keys('Escape');writeFileSync(path.join(evidence,'cursor-ui-detection.json'),JSON.stringify({cursor,classification_choices:choices},null,2)+'\n');await browser.setWindowSize(1100,760);
 });
 it('activates and removes Cursor links and copies through confirmed UI with exact project restoration',async()=>{
  mkdirSync(project);writeFileSync(path.join(project,'README.md'),'Preserve Arabic project.\n');const cli=spawnSync(process.env.KINANA_TEST_CLI,['--vault',vault,'--json','use','emil-color','--project',project,'--agent','cursor'],{env:{...process.env,HOME:process.env.KINANA_UI_HOME},encoding:'utf8'});assert.equal(cli.status,0,cli.stdout+cli.stderr);const clean=spawnSync(process.env.KINANA_TEST_CLI,['--vault',vault,'--json','unuse','emil-color','--project',project,'--agent','cursor'],{env:{...process.env,HOME:process.env.KINANA_UI_HOME},encoding:'utf8'});assert.equal(clean.status,0,clean.stdout+clean.stderr);const baseline=tree(project);
  await $('[data-testid="nav-projects"]').click();await $('[data-testid="refresh-projects"]').waitForDisplayed();await $('[data-testid="refresh-projects"]').click();await $(`[data-testid="project-row"][data-path="${project}"]`).waitForDisplayed();await $(`[data-testid="project-row"][data-path="${project}"]`).click();const results=[];
  for(const mode of ['ربط','نسخ']){await $('[data-testid="activate-project"]').click();await choose('project-agent','Cursor');assert.match(await $('[data-testid="shared-agent-path"]').getText(),/Codex.*Cursor/);assert.equal(await $$('[data-testid="cursor-experimental"]').length,0);assert.match(await $('[data-testid="cursor-editor-support"]').getText(),/manual\/secondary.*غير متحقق/);await choose('project-mode',mode);await $('[data-testid="select-emil-color"]').click();if(mode==='ربط'){await browser.waitUntil(async()=>await browser.execute(()=>{const d=document.querySelector('.project-dialog');return d&&getComputedStyle(d).opacity==='1'&&!document.querySelector('[role="listbox"]');}));await browser.execute(async()=>new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve))));await browser.saveScreenshot(path.join(evidence,'cursor-activation-ar.png'));}await $('[data-testid="preview-project"]').click();await $('[data-testid="project-preview"]').waitForDisplayed();assert.deepEqual(tree(project),baseline);await confirm();await $('[data-testid="activation-cursor-emil-color"]').waitForDisplayed();assert.equal(await $('[data-testid="activation-cursor-emil-color"]').getAttribute('data-state'),'current');assert.doesNotMatch(await $('[data-testid="activation-cursor-emil-color"]').getText(),/تجريبي|Experimental/);assert.match(await $('[data-testid="activation-cursor-emil-color"] [data-testid="cursor-editor-support"]').getText(),/manual\/secondary.*غير متحقق/);assert.match(await $('[data-testid="activation-cursor-emil-color"] [data-testid="shared-agent-path"]').getText(),/Codex.*Cursor/);assert.equal(lstatSync(path.join(project,'.agents/skills/emil-color')).isSymbolicLink(),mode==='ربط');if(mode==='ربط')await browser.saveScreenshot(path.join(evidence,'cursor-project-ar.png'));await $('[data-testid="unuse-cursor-emil-color"]').click();await $('[data-testid="preview-project"]').click();await $('[data-testid="project-preview"]').waitForDisplayed();await confirm();assert.deepEqual(tree(project),baseline);results.push({mode,before:baseline,after:tree(project),exact_tree_and_sha256_match:true});}writeFileSync(path.join(evidence,'cursor-ui-roundtrip.json'),JSON.stringify(results,null,2)+'\n');
 });
});
