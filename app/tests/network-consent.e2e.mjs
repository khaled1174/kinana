// 0.8 KIN-28 (owner decision 2026-12-05, item 3): the consent panel of a
// project on a network disk, through the .e2e app. The project is in a folder
// on this Mac's disk that the .e2e build reports as smbfs
// (KINANA_TEST_NETWORK_VOLUME, set by wdio.conf.mjs for this spec alone; the
// kinana-core feature e2e-network-simulation, which release builds lack). No
// network disk is used. Run: scripts/run-isolated-ui.py ... --spec network-consent
import assert from 'node:assert/strict';
import {spawnSync} from 'node:child_process';
import {createHash} from 'node:crypto';
import {lstatSync, mkdirSync, readFileSync, readdirSync, readlinkSync, writeFileSync} from 'node:fs';
import path from 'node:path';
import {selectClosed} from './support/select-settled.mjs';
import {isolatedSession, networkShare} from './support/isolated-ui.mjs';

const session = isolatedSession();
const vault = path.join(session.home, 'SkillsBox');
const share = networkShare(session);
const project = path.join(share, 'network-project');
const testId = id => `[data-testid="${id}"]`;
const control = id => $(testId(id));

function tree(root) {
  return readdirSync(root).sort().map(name => {
    const entry = path.join(root, name);
    const info = lstatSync(entry);
    if (info.isSymbolicLink()) return {name, link: readlinkSync(entry)};
    if (info.isDirectory()) return {name, entries: tree(entry)};
    return {name, sha256: createHash('sha256').update(readFileSync(entry)).digest('hex')};
  });
}

// The test CLI is a release build without the simulation, and it does not
// get the variable: it sees a local project, so it can register it.
function cli(args) {
  const env = {...process.env};
  delete env.KINANA_TEST_NETWORK_VOLUME;
  const result = spawnSync(session.cli, ['--vault', vault, '--json', ...args], {env, encoding: 'utf8'});
  assert.equal(result.status, 0, result.stdout + result.stderr);
  return JSON.parse(result.stdout);
}

async function invoke(command, args = {}) {
  return browser.tauri.execute(async ({core}, name, params) => core.invoke(name, params), command, args);
}

// The engine's refusal, as the app receives it.
async function invokeError(command, args) {
  return browser.tauri.execute(async ({core}, name, params) =>
    core.invoke(name, params).then(() => null, error => error), command, args);
}

async function choose(id, label) {
  await control(id).click();
  const option = $(`//*[@role="option" and normalize-space(.)=${JSON.stringify(label)}]`);
  await option.waitForDisplayed();
  await option.click();
  await selectClosed(id);
}

async function selectProject() {
  await control('nav-projects').click();
  await control('refresh-projects').waitForDisplayed();
  await control('refresh-projects').click();
  const row = $(`[data-testid="project-row"][data-path="${project}"]`);
  await row.waitForDisplayed();
  await row.click();
}

async function panelConsented(expected) {
  await control('project-network').waitForDisplayed();
  await browser.waitUntil(async () => await control('project-network').getAttribute('data-consented') === String(expected),
    {timeoutMsg: `The network panel did not show consented=${expected}`});
}

async function confirm() {
  await control('confirm-project').scrollIntoView();
  await control('confirm-project').click();
  await browser.waitUntil(async () => !await $('.project-dialog').isExisting(), {timeout: 30000});
}

async function consentPanelShown() {
  await control('network-consent').waitForDisplayed();
  assert.match(await control('network-consent').getText(), /smbfs/);
  assert.equal(await control('accept-network-project').isDisplayed(), true);
  assert.equal(await control('preview-project').isExisting(), false);
}

describe('A project on a network disk asks for consent, and the consent can be withdrawn', () => {
  let baseline;
  before(() => {
    mkdirSync(project, {recursive: true});
    writeFileSync(path.join(project, 'README.md'), 'network project — keep exactly\n');
    cli(['use', 'emil-ui-review', '--project', project, '--agent', 'claude']);
    cli(['unuse', 'emil-ui-review', '--project', project, '--agent', 'claude']);
    baseline = tree(project);
  });

  it('shows the project on a network disk without consent, and writes nothing', async () => {
    assert.equal(await $('html').getAttribute('lang'), 'ar');
    await selectProject();
    await panelConsented(false);
    assert.match(await control('project-network').getText(), /smbfs/);
    assert.equal(await control('revoke-network-project').isExisting(), false);
    const status = await invoke('network_project', {project});
    assert.deepEqual({network: status.network, volume: status.volume, consented: status.consented},
      {network: true, volume: 'smbfs', consented: false});
    assert.deepEqual(tree(project), baseline);
  });

  it('asks for consent before the preview, starts in copy, warns on a link, and cancels without writes', async () => {
    await control('activate-project').click();
    await control('select-emil-color').waitForDisplayed();
    await consentPanelShown();
    await browser.waitUntil(async () => (await control('project-mode').getText()).includes('نسخ'),
      {timeoutMsg: 'The mode did not start as copy on a network project'});
    assert.equal(await control('network-link-warning').isExisting(), false);
    await choose('project-mode', 'ربط');
    await control('network-link-warning').waitForDisplayed();
    await choose('project-mode', 'نسخ');
    await browser.waitUntil(async () => !await control('network-link-warning').isExisting());
    await control('select-emil-color').click();
    await browser.saveScreenshot(path.join(session.evidence, 'network-consent-dialog.png'));
    const refused = await invokeError('preview_project', {request: {action: 'use', project,
      selections: ['emil-color'], agent: 'claude', mode: 'copy', include_secondary: []}});
    assert.equal(refused?.code, 'NETWORK_PROJECT_CONSENT_REQUIRED');
    await control('cancel-project').click();
    await browser.waitUntil(async () => !await $('.project-dialog').isExisting());
    assert.equal((await invoke('network_project', {project})).consented, false);
    await panelConsented(false);
    assert.deepEqual(tree(project), baseline);
  });

  it('records the consent, previews and uses the project by copy', async () => {
    await control('activate-project').click();
    await control('select-emil-color').waitForDisplayed();
    await consentPanelShown();
    await browser.waitUntil(async () => (await control('project-mode').getText()).includes('نسخ'));
    await control('select-emil-color').click();
    await control('accept-network-project').click();
    await control('project-preview').waitForDisplayed();
    assert.equal(await control('network-consent').isExisting(), false);
    assert.equal(await control('network-link-warning-preview').isExisting(), false);
    assert.deepEqual(tree(project), baseline);
    await confirm();
    await control('activation-claude-emil-color').waitForDisplayed();
    const copy = lstatSync(path.join(project, '.claude/skills/emil-color'));
    assert.equal(copy.isDirectory() && !copy.isSymbolicLink(), true);
    assert.equal((await invoke('network_project', {project})).consented, true);
    await panelConsented(true);
    await control('revoke-network-project').waitForDisplayed();
  });

  it('withdraws the consent from the project page; the next write asks again', async () => {
    const used = tree(project);
    await control('revoke-network-project').click();
    await panelConsented(false);
    assert.equal(await control('revoke-network-project').isExisting(), false);
    assert.equal((await invoke('network_project', {project})).consented, false);
    assert.deepEqual(tree(project), used);
    await browser.saveScreenshot(path.join(session.evidence, 'network-consent-withdrawn.png'));

    await control('unuse-all').click();
    await consentPanelShown();
    await control('accept-network-project').click();
    await control('project-preview').waitForDisplayed();
    assert.deepEqual(tree(project), used);
    await confirm();
    await browser.waitUntil(async () => await $$('.activation-row').length === 0);
    assert.deepEqual(tree(project), baseline);
    await panelConsented(true);
    await control('revoke-network-project').click();
    await panelConsented(false);
    const status = await invoke('network_project', {project});
    assert.deepEqual({network: status.network, consented: status.consented}, {network: true, consented: false});
    writeFileSync(path.join(session.evidence, 'network-consent.json'), JSON.stringify({project, share,
      status, restored_tree: true}, null, 2) + '\n');
  });
});
