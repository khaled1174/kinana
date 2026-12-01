import {createHash} from 'node:crypto';
import {existsSync, writeFileSync} from 'node:fs';
import path from 'node:path';
import {isolatedSession} from './isolated-ui.mjs';
import {takeStable} from './stable-frames.mjs';
import {replayScroll} from './scroll-replay.mjs';

const captured = new Set();

// The spec's last scrollIntoView before its screenshot (isolated-ui.mjs records
// it); the capture repeats it in every view. See scroll-replay.mjs.
let scrollTarget;
export function rememberScroll(element, options) {
  scrollTarget = {element, selector: typeof element?.selector === 'string' ? element.selector : undefined, options};
}
const scrollIO = {
  scroll: async (element, options) => {
    try {
      return await browser.execute((el, o) => {
        if (!el || !el.isConnected || !el.getClientRects().length) return false;
        el.scrollIntoView(o);
        return true;
      }, element, options);
    } catch { return false; }
  },
  find: async selector => {
    try { const el = await $(selector); return await el.isExisting() ? el : null; } catch { return null; }
  },
};
export const entries = [];

// Values that differ between two runs of the same synthetic session: the
// wall-clock time of a check, and process ids inside temporary file names.
// Their boxes are recorded so a comparison can name them; the text stays.
export const SESSION_VALUES = {
  time: String.raw`\b\d{1,2}:\d{2}:\d{2}\s?(?:AM|PM|ص|م)(?![\p{L}\p{N}])`,
  pid: String.raw`(?<=skillsbox-index-rebuild-)\d+(?=-\d)`,
  import: String.raw`(?<=/imports/source-)\d+-\d+(?=-\d)`,
};

// The fixed clock (isolated-ui.mjs) shows as 3:00 PM in Riyadh time. Both
// platforms capture in that zone: the Mac's system zone, and on the Windows
// runner a workflow step sets it (owner decision 2026-11-27). A capture in any
// other zone would differ in every time it shows, so it stops instead.
export const PARITY_TIME_ZONE = 'Asia/Riyadh';
const view = () => browser.execute(() => ({
  width: innerWidth, height: innerHeight, dpr: devicePixelRatio,
  lang: document.documentElement.lang, dir: document.documentElement.dir,
  fonts: document.fonts.status, zone: Intl.DateTimeFormat().resolvedOptions().timeZone,
}));
async function surface(width, height) {
  for (let i = 0; i < 3; i++) {
    const before = await view();
    if (before.width === width && before.height === height) return before;
    const outer = await browser.getWindowRect();
    await browser.setWindowSize(outer.width + width - before.width, outer.height + height - before.height);
    await browser.waitUntil(async () => {
      const current = await view();
      return current.width === width && current.height === height;
    }, {timeout: 3500}).catch(() => {});
  }
  const actual = await view();
  throw Error(`Viewport mismatch: requested ${width}x${height}, observed ${JSON.stringify(actual)}`);
}
async function language(locale) {
  if ((await view()).lang !== locale) {
    await browser.execute(() => document.querySelector('[data-testid="language"]').click());
    await browser.waitUntil(async () => (await view()).lang === locale);
  }
}
export async function checkpoint(id) {
  if (process.env.KINANA_PARITY_CAPTURE === '1') await capture(id);
}

// One read of the page's own readiness signals. Each screen that loads data
// marks its region aria-busy until the data it shows has arrived (vault list,
// projects, settings and its vault-location check, the taxonomy preview, the
// classify dialog). Radix layers must have finished closing.
// The read does not wait for an animation frame: WebKit throttles frames in an
// occluded window, and the next poll sees whatever a finished animation changed.
function readiness() {
  return browser.execute(() => {
    for (const animation of document.getAnimations()) {
      if (Number.isFinite(animation.effect?.getComputedTiming().endTime)) animation.finish();
    }
    const shown = el => el.getClientRects().length > 0;
    const name = el => el.getAttribute('data-testid') || el.getAttribute('role') || el.className || el.tagName;
    const screens = {vault: '.skill-list', projects: '.projects-layout', settings: '.settings-screen',
      taxonomy: '[data-testid="taxonomy-settings"]', classify: '.classify-dialog',
      onboarding: '[data-testid="onboarding"]'};
    const present = Object.entries(screens).filter(([, query]) =>
      [...document.querySelectorAll(query)].some(shown)).map(([key]) => key);
    const busy = [...document.querySelectorAll('[aria-busy="true"]')].filter(shown).map(name);
    // Per-screen signals that also hold in the 0.4 build, which has no
    // aria-busy on these regions: the vault path field is enabled once the
    // settings are read, the agent list has its rows, and the taxonomy panel
    // shows its prompt preview (or an error).
    const visible = query => [...document.querySelectorAll(query)].filter(shown);
    const waiting = [
      ...visible('[data-testid="settings-vault-path"]').filter(el => el.disabled).map(() => 'settings-vault-path'),
      ...visible('.agent-settings').filter(el => !el.querySelector('article')).map(() => 'agent-settings'),
      ...visible('[data-testid="taxonomy-settings"]').filter(el =>
        !el.querySelector('[data-testid="prompt-preview"],[data-testid="error"]')).map(() => 'prompt-preview'),
    ];
    // Any visible element that reads only "Loading…", such as a lazy panel's
    // fallback, not just status regions.
    const loadingWords = ['جارٍ التحميل…', 'Loading…'];
    const loading = [...document.querySelectorAll('.list-loading,.loading-list,body *:not(svg *)')]
      .filter(el => shown(el) && (el.matches('.loading-list') ||
        (el.childElementCount === 0 && loadingWords.includes(el.textContent.trim()))))
      .map(name);
    const layers = '[role="dialog"],[role="alertdialog"],[role="listbox"],[role="menu"]';
    const closing = [...document.querySelectorAll(layers)].filter(el => el.dataset.state === 'closed').map(name);
    const open = [...document.querySelectorAll(layers)].filter(el => el.dataset.state === 'open' && shown(el));
    const top = open.at(-1);
    const active = document.activeElement;
    const running = document.getAnimations().filter(animation => animation.playState === 'running' &&
      Number.isFinite(animation.effect?.getComputedTiming().endTime)).length;
    return {fonts: document.fonts.status, present, busy, waiting, loading, closing, running,
      layer: top ? name(top) : null, focusInLayer: !top || top.contains(active),
      listFocus: top?.getAttribute('role') !== 'listbox' || top.contains(active),
      focus: active?.getAttribute('data-testid') ?? active?.tagName};
  });
}

// Explicit readiness, not a delay: capture only when every signal above is
// settled and two consecutive reads agree on the focused element.
async function settle(id) {
  let previous, last;
  await browser.waitUntil(async () => {
    const state = await readiness();
    // Whether focus sits inside an open layer is recorded, not required: some
    // dialogs keep focus on the page body after their focused button is replaced.
    const settled = state.fonts === 'loaded' && !state.busy.length && !state.waiting.length && !state.loading.length &&
      !state.closing.length && !state.running && state.listFocus;
    const agreed = settled && previous?.focus === state.focus;
    previous = settled ? state : undefined;
    last = state;
    return agreed;
  }, {timeout: 30000, interval: 50, timeoutMsg: `${id} did not reach a settled state`})
    .catch(error => { throw Error(`${error.message}: ${JSON.stringify(last)}`); });
  return {screens: last.present, layer: last.layer, focusInLayer: last.focusInLayer};
}

export async function capture(id, prepareView) {
  if (captured.has(id)) return;
  captured.add(id);
  const {evidence} = isolatedSession();
  const original = await view();
  if (original.zone !== PARITY_TIME_ZONE) {
    throw Error(`Parity capture needs the ${PARITY_TIME_ZONE} time zone; the WebView reports ${original.zone}`);
  }
  for (const lang of ['ar','en']) {
    await language(lang);
    for (const [width,height] of [[800,600],[1100,760]]) {
      const viewport = await surface(width,height);
      if (prepareView) await prepareView();
      await browser.waitUntil(async () => (await view()).fonts === 'loaded');
      // Readiness, structure and frames are read again whenever the five frames disagree.
      const shot = await takeStable(async () => {
        let ready = await settle(id);
        const scrolled = await replayScroll(scrollTarget, scrollIO);
        if (scrolled.startsWith('replayed')) ready = await settle(id);
        const geometry = await browser.execute(() => {
          const rows = [...document.querySelectorAll('button,input,textarea,select,[role="combobox"],[role="heading"],h1,h2,[role="dialog"]')];
          return rows.filter(el=> el.getClientRects().length>0).map(el => {
            const r=el.getBoundingClientRect();
            const style = getComputedStyle(el);
            const icons = [...el.querySelectorAll('svg.lucide')].map(icon =>
              [...icon.classList].find(name => name.startsWith('lucide-')));
            return {tag:el.tagName, test:el.getAttribute('data-testid'), role:el.getAttribute('role'),
              label:el.getAttribute('aria-label'), text:el.innerText, icons,
              disabled:el.matches(':disabled,[aria-disabled=true]'),
              clipped:el.clientWidth > 0 && el.scrollWidth > el.clientWidth + 1 &&
                ['hidden','clip'].includes(style.overflowX),
              box:[r.x,r.y,r.width,r.height]};
          });
        });
        const semantics = await browser.execute(patterns => {
          const root=document.body;
          const shown = el => el.getClientRects().length > 0;
          // WebKit gives an SVG inside a closed <details> a box although it is
          // not drawn, so a mark counts only when it is actually rendered, like
          // the text innerText reports around it.
          const drawn = el => el.checkVisibility() && shown(el);
          const marks=[...root.querySelectorAll('[data-ui-symbol]')].filter(drawn);
          // Layout-independent text: the text nodes and marks in document order,
          // with a line break between block boxes. innerText drops a space where
          // a line wraps, so spacing is judged from the DOM text instead.
          const blockOf = node => {
            for (let el = node.parentElement; el && el !== root; el = el.parentElement) {
              const display = getComputedStyle(el).display;
              if (display !== 'contents' && !display.startsWith('inline')) return el;
            }
            return root;
          };
          const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT, {acceptNode(node) {
            if (node.nodeType === 1) {
              if (node.matches('svg[data-ui-symbol]')) return drawn(node) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
              if (node.namespaceURI === 'http://www.w3.org/2000/svg' || ['SCRIPT','STYLE','TEMPLATE'].includes(node.tagName)) return NodeFilter.FILTER_REJECT;
              return NodeFilter.FILTER_SKIP;
            }
            const parent = node.parentElement;
            return parent && parent.checkVisibility() && shown(parent) ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
          }});
          let flow = '', block = null;
          for (let node = walker.nextNode(); node; node = walker.nextNode()) {
            const owner = blockOf(node);
            if (owner !== block) { if (flow) flow += '\n'; block = owner; }
            flow += node.nodeType === 3 ? node.data.replace(/\n/g, ' ') : `⟦${node.dataset.uiSymbol}⟧`;
          }
          // Boxes of session values, so a comparison can point to them.
          const session = [];
          const texts = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
          for (let node = texts.nextNode(); node; node = texts.nextNode()) {
            if (!node.parentElement?.checkVisibility()) continue;
            for (const [kind, source] of Object.entries(patterns)) {
              for (const match of node.data.matchAll(new RegExp(source, 'gu'))) {
                const range = document.createRange();
                range.setStart(node, match.index);range.setEnd(node, match.index + match[0].length);
                for (const r of range.getClientRects()) session.push({kind, box: [r.x, r.y, r.width, r.height]});
              }
            }
          }
          return {text:root.innerText, flow, direction:document.documentElement.dir,
            focus:document.activeElement?.getAttribute('data-testid') ?? document.activeElement?.tagName,
            overflow:document.documentElement.scrollWidth>innerWidth,
            marks:marks.map(el=>el.dataset.uiSymbol),
            markBoxes:marks.map(el=>{const r=el.getBoundingClientRect();return [r.x,r.y,r.width,r.height];}),
            session,
            icons:[...root.querySelectorAll('svg.lucide:not([data-ui-symbol])')].filter(shown)
              .map(el=>[...el.classList].find(name=>name.startsWith('lucide-'))),
            fonts:[...document.fonts].map(font=>({family:font.family,status:font.status}))};
        }, SESSION_VALUES);
        // The text caret blinks and an indeterminate progress bar loops; hide the
        // caret and hold looping animations at their start while the five frames
        // are taken, then restore both.
        await browser.execute(() => {
          const style = document.createElement('style');
          style.dataset.parityCapture = '';
          style.textContent = '*{caret-color:transparent!important}';
          document.head.append(style);
          for (const animation of document.getAnimations()) {
            if (!Number.isFinite(animation.effect?.getComputedTiming().endTime)) {
              animation.pause();animation.currentTime = 0;
            }
          }
        });
        const frames=[];
        for(let i=0;i<5;i++){
          const png=Buffer.from(await browser.takeScreenshot(),'base64');
          const hash=createHash('sha256').update(png).digest('hex');
          const file='frame-'+hash+'.png';
          if(!existsSync(path.join(evidence,file)))writeFileSync(path.join(evidence,file),png);
          frames.push({file, width:png.readUInt32BE(16),height:png.readUInt32BE(20)});
        }
        await browser.execute(() => {
          document.querySelector('style[data-parity-capture]')?.remove();
          for (const animation of document.getAnimations()) if (animation.playState === 'paused') animation.play();
        });
        return {ready, scrolled, geometry, semantics, frames};
      });
      entries.push({id, viewport, ...shot});
      writeFileSync(path.join(evidence,'parity.json'),JSON.stringify(entries,null,2));
    }
  }
  await language(original.lang);
  await surface(original.width,original.height);
  scrollTarget = undefined;
}
