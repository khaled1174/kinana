import {checkpoint} from './support/parity-capture.mjs';
import {syntheticSkill} from './support/synthetic-skill.mjs';
import assert from 'node:assert/strict';
import {readFileSync,writeFileSync,mkdirSync,cpSync,existsSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import path from 'node:path';
import {selectClosed} from './support/select-settled.mjs';
const root=fileURLToPath(new URL('../../',import.meta.url)), evidence=process.env.KINANA_UI_EVIDENCE||path.join(root,'docs/evidence/phase-6/batch-4-5');
const home=process.env.KINANA_UI_HOME,base=process.env.KINANA_UI_BASE,vault=path.join(home,'SkillsBox');
async function invoke(command,params={}){return browser.tauri.execute(async({core},command,params)=>core.invoke(command,params),command,params);}
function cli(args){const r=spawnSync(process.env.KINANA_TEST_CLI,['--vault',vault,'--json',...args],{env:{...process.env,HOME:home},encoding:'utf8'});assert.equal(r.status,0,r.stdout+r.stderr);return JSON.parse(r.stdout);}
async function tab(name){await $('[data-testid="nav-settings"]').click();await $(`[data-testid="settings-tab-${name}"]`).waitForDisplayed();await $(`[data-testid="settings-tab-${name}"]`).click();}
async function choose(id,label){await $(`[data-testid="${id}"]`).click();for(const item of await $$('[role=option]'))if(await item.getText()===label){await item.click();await selectClosed(id);return;}throw Error(label);}
async function confirm(){await $('[data-testid="settings-preview"]').waitForDisplayed();await $('[data-testid="confirm-settings"]').scrollIntoView();await $('[data-testid="confirm-settings"]').click();await browser.waitUntil(async()=>!await $('.settings-confirm-dialog').isExisting());}
describe('Settings backed by core — 6.4',()=>{
 it('shows real vault and agent settings in Arabic and English',async()=>{
  await tab('general');const actual=await invoke('desktop_settings');assert.equal(actual.vault,vault);assert.equal(actual.agents.length,3);await browser.setWindowSize(1100,760);
  for(const locale of ['ar','en']){await browser.execute(()=>document.activeElement?.blur());assert.equal(await $('html').getAttribute('lang'),locale);await browser.saveScreenshot(path.join(evidence,`settings-general-${locale}.png`));await $('[data-testid="language"]').click();}
  const geometry=await browser.execute(()=>Array.from(document.querySelectorAll('[data-full-path]')).map(e=>({tag:e.tagName,dir:e.dir,full:e.title,text:e.textContent,whiteSpace:getComputedStyle(e).whiteSpace,wordBreak:getComputedStyle(e).wordBreak})));assert.ok(geometry.some(e=>e.text==='~/SkillsBox'));assert.ok(geometry.every(e=>e.tag==='BDI'&&e.dir==='ltr'&&e.whiteSpace==='nowrap'));writeFileSync(path.join(evidence,'settings-context.json'),JSON.stringify({settings:actual,geometry},null,2)+'\n');
 });
 it('previews, cancels, saves and undoes settings through the UI',async()=>{
  await tab('sources');const before=readFileSync(path.join(vault,'box.toml'),'utf8');await choose('settings-agent','كلمات مفتاحية — محلي وتقريبي');await $('[data-testid="settings-save"]').click();await $('[data-testid="settings-preview"]').waitForDisplayed();await checkpoint('14-save-preview');assert.equal(readFileSync(path.join(vault,'box.toml'),'utf8'),before);await $('[data-testid="cancel-settings"]').click();assert.equal(readFileSync(path.join(vault,'box.toml'),'utf8'),before);
  await $('[data-testid="settings-save"]').click();await confirm();assert.equal((await invoke('desktop_settings')).config.classification_agent,'keywords');await $('[data-testid="settings-undo"]').click();await browser.waitUntil(async()=>readFileSync(path.join(vault,'box.toml'),'utf8')===before);
  await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,'settings-sources-ar.png'));
 });
 it('reports and rebuilds a corrupt index without English core messages, preserving the old file',async()=>{
  await tab('maintenance');const index=path.join(home,'.kinana/index-v2.db');const corrupt=Buffer.from(readFileSync(index));corrupt.fill(0xff,100);writeFileSync(index,corrupt);await $('[data-testid="settings-doctor"]').click();await $('[data-testid="doctor-results"]').waitForDisplayed();assert.match(await $('[data-testid="doctor-results"]').getText(),/يحتاج معالجة/);assert.doesNotMatch(await $('[data-testid="doctor-results"]').getText(),/SQLite|healthy|corrupt|failed/);
  await checkpoint('13-corrupt-index');await $('[data-testid="settings-rebuild"]').click();await $('[data-testid="settings-preview"]').waitForDisplayed();await checkpoint('14-rebuild-preview');assert.deepEqual(readFileSync(index),corrupt);await confirm();const actual=await invoke('desktop_settings');assert.ok(actual.backups.length>0);assert.ok(actual.backups.some(p=>readFileSync(p).equals(corrupt)));await $('[data-testid="settings-doctor"]').click();await browser.waitUntil(async()=>(await invoke('desktop_doctor')).checks.find(c=>c.name==='index')?.passed===true);await browser.waitUntil(async()=>{for(const row of await $$('.doctor-results p'))if((await row.getText()).includes('الفهرس')&&(await row.getText()).includes('سليم'))return true;return false;});writeFileSync(path.join(evidence,'index-rebuild-ui.json'),JSON.stringify({backups:actual.backups,doctor:await invoke('desktop_doctor'),corrupt_bytes_preserved:true},null,2)+'\n');
 });
 it('previews router installation and installs only to the isolated global skill folders',async()=>{
  const a=path.join(home,'.claude/skills/kinana'),b=path.join(home,'.agents/skills/kinana');await $('[data-testid="settings-router"]').click();await $('[data-testid="settings-preview"]').waitForDisplayed();await checkpoint('14-router-preview');assert.equal(existsSync(a),false);assert.equal(existsSync(b),false);assert.match(await $('[data-testid="settings-preview"]').getText(),/~\/\.claude/);await $('[data-testid="cancel-settings"]').click();assert.equal(existsSync(a),false);
  await $('[data-testid="settings-router"]').click();await confirm();const installed=readFileSync(path.join(a,'SKILL.md'),'utf8');const word=installed.split('The Kinana CLI is `')[1].split('`.')[0];assert.match(word,/^'\/.+\/kinana'$/);assert.equal(installed,readFileSync(path.join(root,'router-skill/SKILL.md'),'utf8').replace('{{KINANA_CLI}}',word));assert.equal(existsSync(path.join(b,'.skillsbox-router.toml')),true);writeFileSync(path.join(evidence,'router-install-ui.json'),JSON.stringify({targets:[a,b],real_home_unmodified:true,isolated:true},null,2)+'\n');
 });
 it('configures a local backup remote without creating, connecting or pushing to it',async()=>{
  const previous=(await invoke('desktop_settings')).remote;const backup=path.join(base,'backup-نسخة.git');await $('[data-testid="settings-remote"]').setValue(backup);await $('[data-testid="settings-save-remote"]').click();await $('[data-testid="settings-preview"]').waitForDisplayed();await checkpoint('14-remote-preview');assert.equal((await invoke('desktop_settings')).remote,previous);assert.equal(existsSync(backup),false);await confirm();assert.equal((await invoke('desktop_settings')).remote,backup);assert.equal(existsSync(backup),false);for(const locale of ['ar','en']){await browser.execute(()=>document.activeElement?.blur());await browser.saveScreenshot(path.join(evidence,`settings-maintenance-${locale}.png`));await $('[data-testid="language"]').click();}writeFileSync(path.join(evidence,'remote-config-ui.json'),JSON.stringify({before:previous,after:backup,remote_target_created:false,network_or_push:false},null,2)+'\n');
  const remote=$('[data-testid="settings-remote"]');
  await remote.setValue(backup+'-draft');
  assert.equal(await $('.settings-save-notice').isExisting(),false);
  assert.equal((await invoke('desktop_settings')).remote,backup);
  await tab('sources');
  assert.equal(await $('[data-testid="settings-classify-all"]').isEnabled(),false);
  await tab('maintenance');
  await $('[data-testid="settings-remote"]').setValue(backup);
 });
 it('scans real skills, distinguishes duplicates and variants, imports selected results, then undoes',async()=>{
  await tab('sources');const project=path.join(base,'مشروع مسح');const parent=path.join(project,'.claude/skills');mkdirSync(parent,{recursive:true});syntheticSkill(path.join(parent,'color-copy'),'emil-color');syntheticSkill(path.join(parent,'color-variant'),'emil-color');const changed=path.join(parent,'color-variant/SKILL.md');writeFileSync(changed,readFileSync(changed,'utf8')+'\nInert verification note.\n');syntheticSkill(path.join(parent,'performance'),'emil-performance');const before=cli(['list']);const head=spawnSync('git',['-C',vault,'rev-parse','HEAD'],{encoding:'utf8'}).stdout;
  await $('[data-testid="manual-scan-toggle"]').click();await $('[data-testid="settings-scan-paths"]').setValue(project);await $('[data-testid="settings-scan"]').click();await $('[data-testid="scan-results"]').waitForDisplayed({timeout:30000});assert.match(await $('[data-testid="scan-counts"]').getText(),/مكررة: [1١]/);assert.match(await $('[data-testid="scan-counts"]').getText(),/منحرفة: [1١]/);assert.match(await $('[data-testid="scan-counts"]').getText(),/جديدة: [1١]/);assert.equal(spawnSync('git',['-C',vault,'rev-parse','HEAD'],{encoding:'utf8'}).stdout,head);await browser.saveScreenshot(path.join(evidence,'scan-results-ar.png'));await $('[data-testid="cancel-scan"]').click();assert.deepEqual(cli(['list']),before);
  await $('[data-testid="settings-scan"]').click();await $('[data-testid="scan-results"]').waitForDisplayed();if(await $('[data-testid="scan-allow-risky"]').isExisting())await $('[data-testid="scan-allow-risky"]').click();await $('[data-testid="confirm-scan-import"]').waitForEnabled();await $('[data-testid="confirm-scan-import"]').click();await browser.waitUntil(async()=>!await $('.scan-dialog').isExisting());assert.ok(cli(['list']).some(s=>s.id==='emil-performance'));
  const buttons=['settings-classify-all','settings-classify-pending','classify-recent-import'].map(id=>$('[data-testid="'+id+'"]'));
  for(const button of buttons)await button.waitForEnabled();
  await $('.settings-save-notice').waitForDisplayed();
  const approval=$('[data-testid="settings-auto-approve"]');
  await approval.click();
  for(const button of buttons)assert.equal(await button.isEnabled(),false);
  assert.equal(await $('.settings-save-notice').isExisting(),false);
  await approval.click();
  for(const button of buttons)await button.waitForEnabled();
  assert.equal(await $('.settings-save-notice').isExisting(),false);
  const categories=$('[data-testid="settings-categories"]');
  const originalCategories=await categories.getValue();
  await categories.setValue(originalCategories+'\nfixture-category');
  for(const button of buttons)assert.equal(await button.isEnabled(),false);
  await categories.setValue(originalCategories);
  for(const button of buttons)await button.waitForEnabled();
  const rules=$('[data-testid="definition-rules"]');
  await rules.waitForDisplayed();
  const savedRules=await rules.getValue();
  await rules.setValue(savedRules+'\n\n');
  assert.equal(await rules.getValue(),savedRules+'\n\n');
  for(const button of buttons)assert.equal(await button.isEnabled(),false);
  assert.equal(await $('.settings-save-notice').isExisting(),false);
  await rules.setValue(savedRules);
  for(const button of buttons)await button.waitForEnabled();
  await $('[data-testid="settings-undo"]').click();await browser.waitUntil(async()=>!cli(['list']).some(s=>s.id==='emil-performance'));writeFileSync(path.join(evidence,'scan-import-ui.json'),JSON.stringify({before:before.map(i=>i.id),after:cli(['list']).map(i=>i.id),real_sources:true,preview_and_cancel_readonly:true,undo_restored:true},null,2)+'\n');
 });
 it('shows saved rules and restores defaults on undo even with an open rules draft',async()=>{
  await tab('sources');
  const rules=$('[data-testid="definition-rules"]');
  const save=$('[data-testid="settings-save-definitions"]');
  const defaults=(await invoke('classification_guide',{draft:null})).effective.default_rules.join('\n');
  await rules.waitForDisplayed();
  assert.equal(await rules.getValue(),defaults);
  await rules.setValue('  Synthetic first rule.  \nSynthetic second rule.\n\n');
  await save.click();await confirm();
  const normalized='Synthetic first rule.\nSynthetic second rule.';
  await browser.waitUntil(async()=>await rules.getValue()===normalized);
  assert.deepEqual((await invoke('desktop_settings')).config.definitions.rules,normalized.split('\n'));
  await $('.settings-save-notice').waitForDisplayed();
  await rules.setValue(normalized+'\n');
  assert.equal(await $('.settings-save-notice').isExisting(),false);
  // WebDriver here hands execute() no usable element: look the field up inside the page.
  const field='[data-testid="definition-rules"]';
  await browser.execute(selector=>{const el=document.querySelector(selector);el.focus();el.setSelectionRange(1,1);},field);
  await browser.keys(' ');
  assert.equal(await rules.getValue(),'S '+normalized.slice(1)+'\n');
  assert.deepEqual(await browser.execute(selector=>{const el=document.querySelector(selector);return [el.selectionStart,el.selectionEnd];},field),[2,2]);
  await rules.setValue(normalized+'\n');
  await save.click();await confirm();
  await browser.waitUntil(async()=>await rules.getValue()===normalized);
  await rules.setValue('Still being edited.');
  await $('[data-testid="settings-undo"]').click();
  await browser.waitUntil(async()=>await rules.getValue()===defaults);
  assert.equal((await invoke('desktop_settings')).config.definitions?.rules??null,null);
 });
 it('names a missing Pi provider and saves an explicit model in a local vault',async()=>{
  await tab('sources');
  const enabled=$('[data-testid="pi-enabled"]');
  await enabled.scrollIntoView({block:'center'});
  await enabled.click();
  const provider=$('[data-testid="pi-provider"]');
  const model=$('[data-testid="pi-model"]');
  await provider.waitForDisplayed();
  const save=$('[data-testid="settings-save"]');
  await save.scrollIntoView({block:'center'});
  await save.click();
  const error=$('.settings-confirm-dialog [data-testid="error"]');
  await error.waitForDisplayed();
  assert.match(await error.getText(),/اختر مزوّد Pi قبل الحفظ/);
  await $('[data-testid="cancel-settings"]').click();
  await provider.setValue('openai-codex');
  await model.setValue('gpt-5.6-terra');
  await choose('settings-agent','Pi — تجريبي');
  await save.scrollIntoView({block:'center'});
  await save.click();
  await confirm();
  await browser.refresh();
  await tab('sources');
  await model.waitForDisplayed();
  assert.equal(await provider.getValue(),'openai-codex');
  assert.equal(await model.getValue(),'gpt-5.6-terra');
  assert.equal((await invoke('desktop_settings')).config.classification_agent,'pi');
 });
});
