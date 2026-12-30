// Parts of the interface that load when first shown: the safe preview and Settings.
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync, readdirSync} from 'node:fs';
import {createElement} from 'react';
import {renderToStaticMarkup} from 'react-dom/server';
import {onDemand, useOnDemand} from '../src/lib/on-demand.ts';

const src = new URL('../src/', import.meta.url);
const shown = part => renderToStaticMarkup(createElement(() => {
  const {value: Part} = useOnDemand(part);
  return Part ? createElement(Part) : 'loading';
}));

test('a loaded part is in the first render, with no loading text before it', async () => {
  const part = onDemand(async () => () => 'preview');
  assert.equal(shown(part), 'loading');
  await part.load();
  assert.equal(shown(part), 'preview');
});

test('opening several skills quickly loads the part once', async () => {
  let loads = 0, finish;
  const part = onDemand(() => { loads++; return new Promise(resolve => { finish = resolve; }); });
  const uses = [part.load(), part.load(), part.load()];
  finish('ready');
  assert.deepEqual(await Promise.all(uses), ['ready', 'ready', 'ready']);
  await part.load();
  assert.equal(loads, 1);
});

test('a failed load is reported and tried again by the next use', async () => {
  let loads = 0;
  const part = onDemand(async () => { if (++loads === 1) throw new Error('missing file'); return 'ready'; });
  await assert.rejects(part.load(), /missing file/);
  assert.equal(part.value, undefined);
  assert.equal(await part.load(), 'ready');
  assert.equal(part.value, 'ready');
  assert.equal(loads, 2);
});

test('no screen waits behind a Suspense fallback, which React keeps up for 300 ms', () => {
  const files = readdirSync(src, {recursive: true}).filter(file => /\.tsx?$/.test(file));
  assert.ok(files.length > 50);
  for (const file of files) {
    const text = readFileSync(new URL(file, src), 'utf8');
    assert.doesNotMatch(text, /<(React\.)?Suspense\b|=\s*(React\.)?lazy\(/, file);
  }
});

test('the preview and Settings stay out of the startup bundle', () => {
  for (const [file, part] of [['App.tsx', 'SettingsScreen'], ['components/SkillDetails.tsx', 'SafeMarkdown']]) {
    const text = readFileSync(new URL(file, src), 'utf8');
    assert.match(text, new RegExp(`onDemand\\(\\(\\)=>import\\("[^"]*/${part}"\\)`), file);
    assert.doesNotMatch(text, new RegExp(`from "[^"]*/${part}"`), file);
  }
});
