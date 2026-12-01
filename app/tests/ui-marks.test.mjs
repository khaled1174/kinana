// Interface symbols drawn as Lucide icons (approved 2026-11-26) keep the
// spacing of the characters they replaced (owner review, 2026-11-27).
import {test} from 'node:test';
import assert from 'node:assert/strict';
import {readFileSync, readdirSync} from 'node:fs';

const src = new URL('../src/', import.meta.url);
const read = file => readFileSync(new URL(file, src), 'utf8');
const icons = {'·':'dot', '›':'chevron-right', '←':'arrow-left', '→':'arrow-right', '+':'plus', '✓':'check'};

// Horizontal extent of the drawing: circles and paths made of M/L/H/V moves.
function extent(node) {
  const xs = [];
  for (const [tag, attrs] of node) {
    if (tag === 'circle') { xs.push(+attrs.cx - +attrs.r, +attrs.cx + +attrs.r); continue; }
    assert.equal(tag, 'path');
    let x = 0, y = 0, command = 'M';
    const tokens = attrs.d.match(/[MmLlHhVv]|-?\d*\.?\d+/g);
    for (let i = 0; i < tokens.length;) {
      if (/[A-Za-z]/.test(tokens[i])) command = tokens[i++];
      const relative = command === command.toLowerCase();
      const upper = command.toUpperCase();
      if (upper === 'H') { x = relative ? x + +tokens[i++] : +tokens[i++]; }
      else if (upper === 'V') { y = relative ? y + +tokens[i++] : +tokens[i++]; }
      else { const dx = +tokens[i++], dy = +tokens[i++]; x = relative ? x + dx : dx; y = relative ? y + dy : dy;
        if (command === 'M') command = 'L'; else if (command === 'm') command = 'l'; }
      xs.push(x);
    }
  }
  return [Math.min(...xs), Math.max(...xs)];
}

test('each mark box is its drawing plus one stroke unit, so the dot and chevron no longer sit in a full 1em box', async () => {
  const source = read('components/UiMark.tsx');
  const table = source.match(/markBoxes[^=]*=\s*\{([^}]*)\}/)[1];
  const boxes = Object.fromEntries([...table.matchAll(/"(.)":\s*\[(\d+),\s*(\d+)\]/gu)].map(m => [m[1], [+m[2], +m[3]]]));
  assert.deepEqual(Object.keys(boxes).sort(), Object.keys(icons).sort());
  for (const [symbol, name] of Object.entries(icons)) {
    const {__iconData} = await import(`lucide-react/dist/esm/icons/${name}.mjs`);
    const [min, max] = extent(__iconData.node);
    // Stroke width 2 adds one unit of ink on each side; one more unit of margin.
    assert.deepEqual(boxes[symbol], [min - 2, max - min + 4], symbol);
    assert.ok(boxes[symbol][1] < 24, symbol);
  }
  assert.match(source, /viewBox=\{`\$\{x\} 0 \$\{width\} 24`\}/);
  assert.match(source, /width:`\$\{width\/24\}em`/);
});

function tsxFiles(dir = src) {
  return readdirSync(dir, {withFileTypes: true}).flatMap(entry =>
    entry.isDirectory() ? tsxFiles(new URL(entry.name + '/', dir)) :
    entry.name.endsWith('.tsx') && entry.name !== 'UiMark.tsx' ? [new URL(entry.name, dir)] : []);
}

test('every converted mark in the interface has one space on each side, or an element edge', () => {
  let count = 0;
  for (const file of tsxFiles()) {
    const text = readFileSync(file, 'utf8');
    for (const match of text.matchAll(/<UiMark\b[^>]*\/>/g)) {
      count++;
      const before = text.slice(Math.max(0, match.index - 40), match.index);
      const after = text.slice(match.index + match[0].length, match.index + match[0].length + 40);
      const where = `${file.pathname.split('/src/')[1]}: …${before.slice(-10)}${match[0]}${after.slice(0, 10)}…`;
      // Before: {" "}, or one written space after a non-space, or the start of
      // an element. After: {" "}, or one written space before a non-space, or
      // the end of an element. Never two spaces, and never text or an
      // expression touching the mark.
      // JSX drops whitespace that contains a line break, so {" "} may start a line.
      assert.ok(/(?:(?:\n\s*|[^\s])\{" "\}|\S |>)$/.test(before) && !/\{" "\}\s*\{" "\}$/.test(before), where);
      assert.ok(/^(?:\{" "\}(?![ ]|\s*\{" "\})| \S|<\/)/.test(after), where);
    }
  }
  assert.ok(count >= 40, `found ${count}`);
});

test('interface strings that carry a mark keep one space beside it', () => {
  const strings = [...read('i18n.ts').matchAll(/"((?:[^"\\]|\\.)*)"/g), ...tsxFiles().flatMap(file =>
    [...readFileSync(file, 'utf8').matchAll(/<MarkedLabel text=\{([^}]*)\}\/>/g)].flatMap(m => [...m[1].matchAll(/"((?:[^"\\]|\\.)*)"/g)]))]
    .map(m => m[1]).filter(text => /[·✓←→›]/.test(text));
  assert.ok(strings.length > 0);
  for (const text of strings) {
    for (const m of text.matchAll(/[·✓←→›]/g)) {
      const left = text.slice(0, m.index), right = text.slice(m.index + 1);
      assert.ok(left === '' || / $/.test(left) && !/  $/.test(left), text);
      assert.ok(right === '' || /^ /.test(right) && !/^  /.test(right) || m[0] === '✓' && /^[.)]?$/.test(right), text);
    }
  }
});
