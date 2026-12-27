import test from 'node:test';
import assert from 'node:assert/strict';
import { placeOnPage } from '../apps/studio/src/place-on-page.ts';
import { requestCore } from './core-client.mjs';

// What "Insert objects" and the buttons of the Studio put on a slide. The core draws it for a page of 1280 x 720 px.
const { charts } = await requestCore({ op: 'object_catalog' });
const create = async input => requestCore({ op: 'create_object', id: 'new', ...input });
const objects = [];
for (const input of [{ kind: 'text' }, { kind: 'shape', preset: 'rect' }, { kind: 'line' }, { kind: 'arrow' }, { kind: 'table', rows: 4, columns: 3 }, { kind: 'table', rows: 12, columns: 8 }, ...charts.map(preset => ({ kind: 'chart', preset }))]) objects.push(await create(input));
const common = { id: 'new', x: 100, y: 220, width: 360, height: 110 };
objects.push({ ...common, type: 'text', text: 'New text', font_size: 32, color: '202525', bold: false }, { ...common, type: 'rect', fill: 'E3EFEB' }, { ...await create({ kind: 'chart', preset: 'column' }), ...common, width: 800, height: 350 });
const named = element => [element.type, element.kind ?? element.preset ?? `${element.rows?.length ?? ''}`, `${element.width} x ${element.height}`].filter(Boolean).join(' ');

test('a page of 1280 x 720 px has new objects where the core draws them', () => {
  for (const element of objects) assert.deepEqual(placeOnPage(element, { width: 1280, height: 720 }), element, named(element));
});

test('a larger page has a new text or chart as the core makes it for that page', async () => {
  // Every value of an element with its place in it, numbers within a rounding.
  const values = (value, path = '') => value && typeof value === 'object' ? Object.entries(value).flatMap(([key, inner]) => values(inner, `${path}/${key}`)).sort() : [`${path}: ${typeof value === 'number' ? value.toFixed(3) : value}`];
  for (const [width, height, larger] of [[1920, 1080, 1.5], [2560, 1440, 2], [1920, 800, 800 / 720]]) {
    const page = { width, height };
    for (const input of [{ kind: 'text' }, ...charts.map(preset => ({ kind: 'chart', preset }))]) assert.deepEqual(values(placeOnPage(await create(input), page)), values(await create({ ...input, page })), `${width} x ${height}: ${JSON.stringify(input)}`);
    for (const element of objects.slice(-3)) {
      const placed = placeOnPage(element, page);
      for (const key of ['x', 'y', 'width', 'height']) assert.ok(Math.abs(placed[key] - element[key] * larger) < 0.001, `${named(element)}: ${key}`);
    }
  }
});

for (const [width, height] of [[960, 540], [960, 720], [720, 1280]]) {
  test(`every new object lies on a page of ${width} x ${height} px`, async () => {
    const created = await requestCore({ op: 'create_presentation', id: 'small', title: 'A small page' });
    const document = (await requestCore({ op: 'resize_canvas', document: created, expected_revision: created.revision, width, height, mode: 'scale' })).document;
    const add = value => requestCore({ op: 'transaction', document, transaction: { expected_revision: document.revision, expected_hash: document.hash, operations: [{ op: 'replace', path: '/deck/slides/0/elements', value: [value] }] } });
    let refused = 0;
    for (const element of objects) {
      await add(element).catch(() => { refused++; });
      const placed = placeOnPage(element, { width, height });
      const changed = await add(placed).catch(error => assert.fail(`${named(element)}: ${error.message}`));
      const { findings } = await requestCore({ op: 'preflight_presentation', document: changed.document, options: { page_indices: [0] } });
      // Twelve rows and eight columns have no room for their words on a page like these, which the check says.
      const full = element.rows?.length === 12;
      assert.deepEqual(findings.filter(({ severity, code }) => (severity === 'error' && !(full && code === 'TEXT_OVERFLOW')) || code === 'OFF_SLIDE'), [], named(element));
    }
    assert.ok(refused > 0, 'some of them do not lie on this page as the core draws them');
  });
}
