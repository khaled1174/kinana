import { statSync, existsSync, realpathSync } from 'node:fs';
import path from 'node:path';

const bundle = 'Kinana E2E.app';

export function isolatedSession() {
  const { KINANA_UI_BASE: base, KINANA_UI_HOME: home, KINANA_UI_EVIDENCE: evidence,
    KINANA_UI_TMP: tmp, KINANA_E2E_BINARY: binary, KINANA_TEST_CLI: cli } = process.env;
  if (!base || !/^kinana-ui-[a-zA-Z0-9_]+$/.test(path.basename(base))
      || ![home, tmp, evidence, binary, cli].every(value => value && existsSync(value))) {
    throw new Error('Launch native UI tests through scripts/run-isolated-ui.py.');
  }
  const parent = path.dirname(base);
  const privateDarwinTemp = /^\/private\/var\/folders\/[^/]+\/[^/]+\/T$/.test(parent)
    && statSync(parent).uid === process.getuid() && !(statSync(parent).mode & 0o077);
  if ((parent !== '/private/tmp' && !privateDarwinTemp)
    || realpathSync(base) !== base || [home, tmp, evidence, binary, cli].some(
    value => !realpathSync(value).startsWith(base + path.sep),
  ) || [home, tmp, evidence].some(value => realpathSync(value) !== value)
    || home !== path.join(base, 'home') || tmp !== path.join(base, 'tmp')
    || process.env.HOME !== home || process.env.TMPDIR !== tmp + path.sep
    || !binary.includes(path.sep + bundle + '/Contents/MacOS/')) {
    throw new Error('Native UI tests require their own temporary HOME, TMPDIR, and Kinana E2E bundle.');
  }
  return {base, home, tmp, evidence, binary, cli};
}

export function revealLog(session) {
  return path.join(session.base, 'reveal-requests.jsonl');
}

// 0.8 (owner decision 2026-12-05): the folder the .e2e build reports as smbfs
// for the network consent spec, inside the session's own folder. Only that
// spec's app gets KINANA_TEST_NETWORK_VOLUME (kinana-core feature
// e2e-network-simulation; release builds never read it).
export const NETWORK_CONSENT_SPEC = 'network-consent';
export function networkShare(session) {
  return path.join(session.base, 'network-share');
}
export function networkEnv(session) {
  return process.env.KINANA_ISOLATED_SPEC === NETWORK_CONSENT_SPEC
    ? {KINANA_TEST_NETWORK_VOLUME: networkShare(session)} : {};
}

export function e2eService(session, extra = {}) {
  return ['@wdio/tauri-service', {
    driverProvider: 'embedded',
    appBinaryPath: session.binary,
    env: {...extra, HOME: session.home, TMPDIR: session.tmp + path.sep, KINANA_E2E_HOME: session.home,
      // .e2e builds write the folder "reveal" would show here instead of opening Finder.
      KINANA_E2E_REVEAL_LOG: revealLog(session)},
    captureBackendLogs: true,
    captureFrontendLogs: true,
  }];
}

async function connectTestBridge() {
  // The release-parity profile ships the production frontend, so initialise
  // the embedded driver's direct-eval bridge from the test runner.
  await browser.waitUntil(() => browser.execute(() => {
    const core = window.__TAURI__?.core;
    if (!core?.invoke) return false;
    window.__wdio_original_core__ ??= core;
    return true;
  }));
}

export async function focusTestWindow() {
  await connectTestBridge();
  await installFixedClock();
  await browser.execute(() => { document.title = 'Kinana E2E'; });
  await browser.tauri.execute(({core}) => core.invoke('plugin:window|set_focus', {label: 'main'}));
  await browser.waitUntil(() => browser.execute(() => document.visibilityState === 'visible'));
}

// Parity runs only (owner decision 2026-11-27): the page clock starts at the
// instant the runner already uses for git dates and moves exactly one second
// each time the page creates "now" (new Date()), so times the interface shows,
// such as "last source check", are the same on every run while a second check
// still gets a later time. Date.now() runs in real time from the same start,
// so elapsed-time displays and timeouts keep working; the interface shows
// wall-clock times only through new Date(). Installed before every click and
// display check, so a reloaded document gets it again.
export const FIXED_CLOCK = Date.UTC(2001, 0, 1, 12, 0, 0);
const fixedClock = fixed => {
  if (window.__kinanaFixedClock) return;
  const Real = Date;
  let current = fixed;
  const started = performance.now();
  class FixedDate extends Real {
    constructor(...args) { if (args.length) super(...args); else super(current += 1000); }
    static now() { return fixed + Math.round(performance.now() - started); }
  }
  window.Date = FixedDate;
  window.__kinanaFixedClock = true;
};
async function installFixedClock() {
  if (process.env.KINANA_PARITY_CAPTURE === '1') await browser.execute(fixedClock, FIXED_CLOCK);
}

async function settleAnimations() {
  await installFixedClock();
  await browser.execute(() => {
    // WebKit can park finite entry animations when macOS changes window focus.
    for (const animation of document.getAnimations()) {
      if (animation.playState !== 'finished' && Number.isFinite(animation.effect?.getComputedTiming().endTime)) {
        animation.finish();
      }
    }
  });
}

export function prepareTestDriver() {
  if (process.env.KINANA_PARITY_CAPTURE === '1') {
    browser.overwriteCommand('saveScreenshot', async function(original, file, ...args) {
      const result = await original(file, ...args);
      const {capture} = await import('./parity-capture.mjs');
      const name = path.basename(file, '.png').replace(/-(ar|en)(?=-|$)/g, '');
      await capture(name);
      return result;
    });
    // Remember the spec's own scroll so the capture can repeat it in each view.
    browser.overwriteCommand('scrollIntoView', async function(original, options) {
      const {rememberScroll} = await import('./parity-capture.mjs');
      rememberScroll(this, options ?? {block: 'start', inline: 'nearest'});
      return original(options);
    }, true);
  }
  browser.overwriteCommand('refresh', async function (original) {
    const previousDocument = await browser.execute(() => performance.timeOrigin);
    await original();
    // WebKit may acknowledge refresh before replacing the old document.
    await browser.waitUntil(() => browser.execute(
      previous => performance.timeOrigin !== previous && document.readyState === 'complete',
      previousDocument,
    ));
    await connectTestBridge();
    await installFixedClock();
  });
  browser.overwriteCommand('isDisplayed', async function (original, options) {
    await settleAnimations();
    return original(options);
  }, true);
  browser.overwriteCommand('click', async function (original, options) {
    await settleAnimations();
    return original(options);
  }, true);
}
