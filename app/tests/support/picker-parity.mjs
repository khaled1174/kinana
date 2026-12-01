import assert from 'node:assert/strict';
import {createHash} from 'node:crypto';
import {existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, readlinkSync, writeFileSync} from 'node:fs';
import path from 'node:path';
import {spawnSync} from 'node:child_process';
import {isolatedSession} from './isolated-ui.mjs';
import {capture} from './parity-capture.mjs';

const session = isolatedSession();
const {base, home, evidence} = session;
const byId = name => $(`[data-testid="${name}"]`);
const trace = path.join(evidence, 'picker-requests.jsonl');
const response = path.join(session.tmp, 'picker-response.json');
const checks = [];
function requests() {
  return existsSync(trace) ? readFileSync(trace, 'utf8').trimEnd().split('\n').map(line => JSON.parse(line)) : [];
}
function productTree() {
  const hash = createHash('sha256');
  function visit(file) {
    const stat = lstatSync(file,{bigint:true});
    hash.update(JSON.stringify([path.relative(base,file),String(stat.ino),String(stat.mtimeNs),String(stat.mode)]));
    if (stat.isDirectory()) for (const child of readdirSync(file).sort()) visit(path.join(file,child));
    else if (stat.isSymbolicLink()) hash.update(readlinkSync(file));
    else hash.update(readFileSync(file));
  }
  for (const root of [home, path.join(base,'chooser-fixtures')]) visit(root);
  return hash.digest('hex');
}
const roots = path.join(base,'chooser-fixtures');
const folder = path.join(roots,'Sample Folder');
const zip = path.join(roots,'sample.zip');
const project = path.join(roots,'Sample Project');
const alternative = path.join(roots,'Sample Vault');
async function picker(id, selector, result, expected, applied, emptyState) {
  const button = $(selector);
  await button.waitForClickable();
  await capture(`14-${id}-before`);
  for (const cancelled of (emptyState ? [true,false] : [false,true])) {
    writeFileSync(response, JSON.stringify(cancelled ? null : result));
    const count = requests().length;
    const prior = cancelled ? productTree() : null;
    await button.click();
    await browser.waitUntil(() => requests().length === count+1);
    const request=requests()[count];
    assert.equal(Boolean(request.directory),expected.directory);
    assert.equal(Boolean(request.multiple),expected.multiple);
    assert.deepEqual(request.filters??[],expected.filters??[]);
    await browser.waitUntil(cancelled && emptyState ? emptyState : applied);
    await capture(`14-${id}-${cancelled?'cancelled':'selected'}`);
    const after=cancelled?productTree():null;
    if (cancelled) assert.equal(after,prior,'cancel changed product data');
    checks.push({id,cancelled,request,returned:cancelled?null:result,
      ...(cancelled?{unchanged:true,before:prior,after}:{})});
    writeFileSync(path.join(evidence,'picker-checks.json'),JSON.stringify(checks,null,2));
  }
}
async function setup() {
  // Prevent a regular .e2e bundle from ever sending this test to NSOpenPanel.
  assert.ok(readFileSync(session.binary).includes(Buffer.from('picker result outside the synthetic session')));
  for (const dir of [folder,project,alternative]) mkdirSync(dir,{recursive:true});
  // Empty, valid ZIP represented by an End of Central Directory record.
  writeFileSync(zip,Buffer.concat([Buffer.from('504b0506','hex'),Buffer.alloc(18)]));
}
async function vaultField(id) {
  const field=byId('settings-vault-path');
  await field.waitForEnabled();
  await picker(id,'.settings-input-row button',alternative,{directory:true,multiple:false},
    async()=>await field.getValue()===alternative);
  // Settings can already show the vault selected from the toolbar. Prove a
  // different returned directory reaches the editable field in that case.
  if(id==='settings-vault'){
    writeFileSync(response,JSON.stringify(folder));
    await $('.settings-input-row button').click();
    await browser.waitUntil(async()=>await field.getValue()===folder);
    writeFileSync(response,JSON.stringify(alternative));
    await $('.settings-input-row button').click();
    await browser.waitUntil(async()=>await field.getValue()===alternative);
    writeFileSync(path.join(evidence,'picker-distinct-path.json'),JSON.stringify({id,verified:true}));
  }
}
async function manualRoots(id) {
  const toggle=byId('manual-scan-toggle');
  if(!await byId('settings-scan-paths').isDisplayed()) await toggle.click();
  await picker(id,'.scan-manual-sources .button-row button:first-child',[folder,project],{directory:true,multiple:true},
    async()=>{const text=await byId('settings-scan-paths').getValue();return text.includes(folder)&&text.includes(project);});
}
export function registerPickerScenarios(context) {
  describe('Native picker contracts inside the isolated WebView',function(){
    this.timeout(300000);
    it('captures selection and cancellation without displaying the OS picker',async()=>{
      await setup();
      if(context==='empty-vault'){
        await byId('onboarding').waitForDisplayed();
        await byId('nav-vault').click();
        const emptyButton = '[data-slot="empty"] button';
        const connected = path.join(roots, 'Existing Vault');
        const init = spawnSync(session.cli, ['--vault',connected,'--json','init'],{encoding:'utf8'});
        assert.equal(init.status,0,init.stdout+init.stderr);
        await picker('vault-empty',emptyButton,connected,{directory:true,multiple:false},
          async()=>await byId('choose-vault').getAttribute('title')===connected,
          async()=>await $(emptyButton).isDisplayed());
        return;
      }
      if(context==='onboarding'){
        await byId('onboarding').waitForDisplayed();
        await vaultField('onboarding-vault');
        await byId('settings-initialize').click();await byId('confirm-settings').waitForEnabled();await byId('confirm-settings').click();
        await byId('onboarding-next').waitForClickable();await byId('onboarding-next').click();
        await manualRoots('onboarding-sources');
        return;
      }
      const init=spawnSync(session.cli,['--vault',alternative,'--json','init'],{encoding:'utf8'});
      assert.equal(init.status,0,init.stdout+init.stderr);
      await byId('choose-vault').waitForClickable();
      await picker('vault-toolbar','[data-testid="choose-vault"]',alternative,{directory:true,multiple:false},
        async()=>await byId('choose-vault').getAttribute('title')===alternative);
      await byId('add-skill').click();await byId('import-source').waitForDisplayed();
      for(const [id,icon,result,expected] of [
        ['import-folder','folder-open',folder,{directory:true,multiple:false}],
        ['import-zip','file-archive',zip,{directory:false,multiple:false,filters:[{name:'ZIP',extensions:['zip']}]}],
      ]){
        await picker(id,`.import-dialog button:has(svg.lucide-${icon})`,result,expected,async()=>await byId('import-source').getValue()===result);
      }
      await browser.keys('Escape');await byId('import-source').waitForExist({reverse:true});
      await byId('nav-projects').click();
      await picker('project','[data-testid="choose-project"]',project,{directory:true,multiple:false},
        async()=>await $(`[data-testid="project-row"][data-path="${project}"]`).isExisting());
      await byId('nav-settings').click();await byId('settings-tab-general').waitForDisplayed();
      await vaultField('settings-vault');
      await byId('settings-tab-sources').click();await manualRoots('settings-sources');
    });
  });
}
