import assert from 'node:assert/strict';
import {existsSync, readFileSync, readdirSync, writeFileSync} from 'node:fs';
import {spawnSync} from 'node:child_process';
import {fileURLToPath} from 'node:url';
import path from 'node:path';

// 0.11 (owner, 2026-12-09): «.e2e: مواصفة جديدة للنافذة بمصدر محلي اصطناعي».
// The «ثبّت من رابط GitHub» dialog against a synthetic local source: local
// Git repositories reached through a fake `git` first on the app's PATH
// (tests/support/github-install-fixture.mjs, put there by wdio.conf.mjs for
// this spec only). No test reaches the network.
//
// Run it only through the isolated runner:
//   scripts/run-isolated-ui.py --app <Kinana E2E.app> --cli <kinana> \
//     --node <node> --evidence <new folder> --spec github-install
const root = fileURLToPath(new URL('../../', import.meta.url));
const home = process.env.KINANA_UI_HOME;
const evidence = process.env.KINANA_UI_EVIDENCE;
const vault = path.join(home, 'SkillsBox');
const imports = path.join(home, '.kinana/imports');
if (!process.env.KINANA_UI_GITHUB_FIXTURE) throw new Error('Run this spec with scripts/run-isolated-ui.py --spec github-install.');
const fixture = JSON.parse(readFileSync(process.env.KINANA_UI_GITHUB_FIXTURE, 'utf8'));

// The texts the dialog shows, read from the sources so a wording change does
// not need a second edit here. The Arabic entry of each key comes first.
const importI18n = readFileSync(path.join(root, 'app/src/import-i18n.ts'), 'utf8');
const reasons = readFileSync(path.join(root, 'app/src/reasons.ts'), 'utf8');
function arabic(source, pattern, key) {
  const match = source.match(pattern);
  if (!match) throw new Error(`Missing Arabic text for ${key}`);
  return match[1];
}
const importText = key => arabic(importI18n, new RegExp(`\\b${key}:"([^"]*)"`), key);
const reasonText = code => arabic(reasons, new RegExp(`\\b${code}:\\["([^"]*)"`), code);

// The CLI runs with the runner's PATH, without the fake git, so the call log
// holds the app's calls only.
function cli(args) {
  const result = spawnSync(process.env.KINANA_TEST_CLI, ['--vault', vault, '--json', ...args],
    {env: {...process.env, HOME: home}, encoding: 'utf8'});
  assert.equal(result.status, 0, result.stdout + result.stderr);
  return JSON.parse(result.stdout);
}
// Every call the fake git received from the app: [pid, ...arguments].
function calls() {
  return readFileSync(fixture.calls, 'utf8').split('\n').filter(Boolean).map(line => line.split('\t'));
}
// The clones and fetches among them, and any call that names a fixture URL.
function fetches() {
  return calls().filter(call => call.includes('clone') || call.includes('fetch')
    || call.some(argument => argument.includes('github.com/e2e-fixture')));
}
// The scratch folders of GitHub previews (sources::Scratch, `source-*`).
function scratch() {
  return existsSync(imports) ? readdirSync(imports).filter(name => name.startsWith('source-')).sort() : [];
}
// Signal 0 only asks whether the process is there; nothing is delivered.
// Not `/bin/ps`: it is setuid, and sandbox-exec (the runner's sandbox around
// WDIO) refuses to start it, so `ps -p` failed and every process looked gone
// (the 0.11 RC1 day run, both attempts). EPERM means it exists.
function running(pid) {
  try {
    process.kill(Number(pid), 0);
    return true;
  } catch (error) {
    if (error.code === 'ESRCH') return false;
    if (error.code === 'EPERM') return true;
    throw error;
  }
}

const dialog = '.import-dialog[data-mode="github"]';
const cancelButton = `${dialog} [data-slot=dialog-footer] button:first-child`;
async function openGithub() {
  await $('[data-testid="install-github"]').waitForEnabled();
  await $('[data-testid="install-github"]').click();
  await $(`${dialog} [data-testid="import-source"]`).waitForDisplayed();
}
async function closeWithCancel() {
  await $(cancelButton).click();
  await browser.waitUntil(async () => !await $('.import-dialog').isExisting(), {timeoutMsg: 'the dialog did not close on cancel'});
}
async function preview(url) {
  await $(`${dialog} [data-testid="import-source"]`).setValue(url);
  await $(`${dialog} [data-testid="import-inspect"]`).click();
}
async function shot(name) {
  await browser.execute(() => document.activeElement?.blur());
  await browser.saveScreenshot(path.join(evidence, `${name}.png`));
}

const results = {native: true, network: 'none: the fake git rewrites three e2e-fixture github.com URLs to local repositories'};

describe('Install from a GitHub link with a synthetic local source', () => {
  it('opens empty and focused, fetches nothing before «معاينة», previews, installs and shows the result', async () => {
    await $('[data-testid="nav-vault"]').click();
    await $('[data-testid="skill-emil-color"]').waitForDisplayed();
    assert.deepEqual(scratch(), [], 'no preview scratch before the spec');
    assert.deepEqual(fetches(), [], 'no fixture call before the spec');
    const button = $('[data-testid="install-github"]');
    assert.equal(await button.getAttribute('aria-label'), importText('installGithub'));
    await openGithub();
    const field = $(`${dialog} [data-testid="import-source"]`);
    assert.equal(await field.getValue(), '');
    assert.equal(await field.getAttribute('placeholder'), importText('githubPlaceholder'));
    await browser.waitUntil(() => browser.execute(() => document.activeElement?.dataset?.testid === 'import-source'),
      {timeoutMsg: 'the link field is not focused when the dialog opens'});
    assert.equal(await $(`${dialog} [data-testid="import-github-note"]`).getText(), importText('githubNote'));
    const main = $(`${dialog} [data-testid="import-inspect"]`);
    assert.equal(await main.getAttribute('data-action'), 'preview');
    assert.equal(await main.getText(), importText('preview'));
    assert.equal(await main.isEnabled(), false, '«معاينة» waits for a link');
    await shot('github-install-open-ar');

    // A pasted link alone fetches nothing.
    await field.setValue(fixture.urls.skills);
    await browser.pause(1500);
    assert.deepEqual(fetches(), [], 'a fixture call before «معاينة»');
    assert.deepEqual(scratch(), []);
    assert.equal(await main.isEnabled(), true);

    await main.click();
    await $(`${dialog} [data-testid="import-confirm"]`).waitForDisplayed({timeout: 60000});
    const cloned = fetches();
    assert.equal(cloned.length, 1, JSON.stringify(cloned));
    assert.ok(cloned[0].includes('clone') && cloned[0].includes(`${fixture.urls.skills}.git`), JSON.stringify(cloned));
    assert.equal(scratch().length, 1, 'the preview holds its scratch');
    const items = await $$(`${dialog} .import-items .import-item`);
    assert.equal(items.length, 1);
    const item = await items[0].getText();
    assert.ok(item.includes(fixture.skill) && item.includes('جديدة'), item);
    assert.equal(await $(`${dialog} [data-reason-code="SOURCE_LFS_POINTER"]`).isExisting(), false);
    assert.equal(await $(`${dialog} [data-testid="import-lfs"]`).isExisting(), false);
    await shot('github-install-preview-ar');

    await $(`${dialog} [data-testid="import-confirm"]`).click();
    const result = $(`${dialog} [data-testid="import-result"]`);
    await result.waitForDisplayed({timeout: 60000});
    assert.equal(await $(`${dialog} [data-slot="dialog-title"]`).getText(), importText('installedTitle'));
    assert.equal(await result.getAttribute('data-description'), 'review', 'the seed vault has automatic approval off');
    assert.equal(await $(`${dialog} [data-testid="import-description-note"]`).getText(), importText('descriptionReview'));
    const installed = $(`${dialog} [data-testid="import-installed-${fixture.skill}"]`);
    assert.ok((await installed.getText()).includes('بانتظار التصنيف'), await installed.getText());
    const follow = $(`${dialog} [data-testid="import-follow-${fixture.skill}"]`);
    assert.equal(await follow.getText(), importText('follow'));
    assert.equal(await follow.getText(), 'تابع التحديثات');
    assert.ok((await result.getText()).includes(importText('installedIntro')));
    assert.ok((await result.getText()).includes(importText('followNote')));
    await shot('github-install-result-ar');

    // Confirming used the prepared clone: still one clone, and its scratch is gone.
    assert.equal(fetches().length, 1, JSON.stringify(fetches()));
    await browser.waitUntil(async () => scratch().length === 0, {timeoutMsg: `scratch left after the install: ${scratch()}`});
    const detail = cli(['show', fixture.skill]);
    assert.equal(detail.metadata.classification.classified_by, 'pending');
    assert.equal(detail.metadata.source.kind, 'github');
    assert.equal(detail.metadata.source.commit, fixture.commits.skills);
    assert.ok(String(detail.metadata.source.url).includes('e2e-fixture/skills'), JSON.stringify(detail.metadata.source));

    // «تابع التحديثات» closes the dialog and opens the skill with its source.
    await follow.click();
    await browser.waitUntil(async () => !await $('.import-dialog').isExisting());
    await $(`[data-testid="skill-${fixture.skill}"][data-selected="true"]`).waitForDisplayed();
    await $('[data-testid="review-source-update"]').waitForDisplayed();
    await shot('github-install-follow-ar');
    results.install = {clones: fetches().length, source: detail.metadata.source, classified_by: 'pending', description: 'review'};
  });

  it('shows the Git LFS notice for a source with an LFS pointer, and cancel removes its scratch', async () => {
    const before = fetches().length;
    await openGithub();
    await preview(fixture.urls.lfs);
    await $(`${dialog} [data-testid="import-confirm"]`).waitForDisplayed({timeout: 60000});
    const added = fetches().slice(before);
    assert.equal(added.length, 1, JSON.stringify(added));
    assert.ok(added[0].includes(`${fixture.urls.lfs}.git`), JSON.stringify(added));
    const notice = $(`${dialog} [data-reason-code="SOURCE_LFS_POINTER"]`);
    await notice.waitForDisplayed();
    assert.equal(await notice.getText(), reasonText('SOURCE_LFS_POINTER'));
    const items = await $$(`${dialog} .import-items .import-item`);
    assert.equal(items.length, 1);
    assert.ok((await items[0].getText()).includes(fixture.lfsSkill));
    // Review xr1 X4: the card of the skill names its pointer files.
    const lfsLine = $(`${dialog} .import-items .import-item [data-testid="import-lfs"]`);
    assert.equal(await lfsLine.getText(), importText('lfsSkill')
      .replace('{name}', fixture.lfsSkill).replace('{count}', '1').replace('{files}', 'model.bin'));
    await shot('github-install-lfs-ar');
    assert.equal(scratch().length, 1);
    await closeWithCancel();
    await browser.waitUntil(async () => scratch().length === 0, {timeoutMsg: `scratch left after cancel: ${scratch()}`});
    assert.throws(() => cli(['show', fixture.lfsSkill]));
    results.lfs = {notice: true, skill_line: true, cancelled_scratch_removed: true};
  });

  it('refuses a ref written with %2F before any download', async () => {
    const before = fetches().length;
    await openGithub();
    await preview(`${fixture.urls.skills}/tree/feature%2Fbranch/skills`);
    const error = $(`${dialog} [data-testid="error"]`);
    await error.waitForDisplayed();
    const text = await error.getText();
    assert.ok(text.includes('SOURCE_REF_HAS_SLASH'), text);
    assert.ok(text.includes(reasonText('SOURCE_REF_HAS_SLASH')), text);
    assert.equal(await $(`${dialog} [data-testid="import-confirm"]`).isExisting(), false);
    assert.equal(fetches().length, before, 'a refused link reached git');
    assert.deepEqual(scratch(), []);
    await shot('github-install-ref-slash-ar');
    await closeWithCancel();
    results.ref_with_slash = {code: 'SOURCE_REF_HAS_SLASH', git_calls: 0, scratch: 0};
  });

  it('cancel during a slow clone stops git and leaves no scratch folder', async () => {
    assert.equal(existsSync(fixture.slowPid), false);
    await openGithub();
    await preview(fixture.urls.slow);
    // The fake git records its PID instead of cloning, and the preview made its scratch.
    await browser.waitUntil(() => existsSync(fixture.slowPid) && scratch().length === 1,
      {timeout: 30000, timeoutMsg: 'the slow clone did not start'});
    const pid = readFileSync(fixture.slowPid, 'utf8').trim();
    assert.match(pid, /^\d+$/);
    assert.equal(running(pid), true);
    const progress = $(`${dialog} .operation-progress`);
    assert.equal(await progress.isDisplayed(), true);
    assert.ok((await progress.getText()).includes('تحضير المصدر'), await progress.getText());
    await shot('github-install-slow-ar');
    assert.equal(await $(cancelButton).isEnabled(), true);
    await closeWithCancel();
    await browser.waitUntil(() => !running(pid), {timeout: 20000, timeoutMsg: `the clone ${pid} still runs after cancel`});
    await browser.waitUntil(() => scratch().length === 0, {timeout: 20000, timeoutMsg: `scratch left after cancel: ${scratch()}`});
    results.cancel_slow_clone = {git_stopped: true, scratch_removed: true};
  });

  after(() => {
    if (evidence) writeFileSync(path.join(evidence, 'github-install-results.json'),
      JSON.stringify({...results, git_calls: calls().length, fixture_calls: fetches()}, null, 2) + '\n');
  });
});
