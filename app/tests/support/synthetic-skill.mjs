import { mkdirSync, writeFileSync } from 'node:fs';
import path from 'node:path';

// KIN-27 (owner, 2026-12-05): a quote supports a new sentence of a proposed
// description only when the quote is that sentence, word for word after the
// spaces, and the sentence is a whole sentence of the file. The skills the
// e2e tests expect to be approved automatically carry this line, a paragraph
// of two whole sentences, from which the fixture provider's descriptions are
// written and quoted (tests/support/classification-fixture.mjs). It must not
// follow a heading directly: a heading with no end mark joins the sentence
// after it.
export const describedLine = 'Review interface spacing, typography, color, and hierarchy of each screen. Use for interface design reviews; skip backend database work.';

export function syntheticSkill(folder, id, description = 'A synthetic skill for the Kinana UI tests.', body = []) {
  mkdirSync(folder, {recursive: true});
  writeFileSync(path.join(folder, 'SKILL.md'), [
    '---', `name: ${JSON.stringify(id)}`, `description: ${JSON.stringify(description)}`,
    '---', '', '# Synthetic fixture', '', 'This fixture describes a test workflow.', '',
    ...body.flatMap(line => [line, '']),
  ].join('\n'));
}
