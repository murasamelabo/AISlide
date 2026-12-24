import test from 'node:test';
import assert from 'node:assert/strict';
import { copyOffset } from '../apps/studio/src/copy-offset.ts';
import { moveLimits } from '../apps/studio/src/move-limits.ts';
import { requestCore } from './core-client.mjs';

const page = { width: 1280, height: 720 };
const shape = (id, x, y, width, height, rotation = 0) => ({ type: 'shape', id, x, y, width, height, preset: 'rect', fill: '@accent1', stroke: '@dk1', stroke_width: 0, rotation, text: '', font_size: 24, color: '@dk1', bold: false });
const text = (id, x, y, width, height, rotation) => ({ type: 'text', id, x, y, width, height, text: '2026', font_size: 16, color: '@dk1', bold: false, visual: { rotation } });
const selections = {
  'an upright object': [shape('a', 100, 80, 300, 40)],
  'one with a place between two pixels': [shape('a', 100.4, 80.7, 300.1, 40.6)],
  'a date at the left side of the page': [text('a', -118.8, 300, 300, 40, 90)],
  'one at the right side': [text('a', 1090, 300, 300, 40, -90)],
  'a turned object in the middle of the page': [shape('a', 500, 300, 300, 40, 90)],
  'one that is a little turned': [shape('a', 100, 80, 300, 40, 12)],
  'one that is drawn beyond the page and has its frame on it': [shape('a', 100, 0, 300, 40, 90)],
  'one near its side that is drawn a little beyond the page': [shape('a', -130, 300, 300, 40, 84)],
  'one at the other side of the page': [text('a', 1110, 130, 300, 40, -96), shape('b', 300, 500, 200, 60)],
  'a date and an upright object': [text('a', -118.8, 300, 300, 40, 90), shape('b', 300, 500, 200, 60)],
};

test('a selection moves as far as the core allows, and not further', async () => {
  const document = await requestCore({ op: 'create_presentation', id: 'limits', title: 'A page' });
  const put = (elements, dx, dy) => requestCore({ op: 'transaction', document, transaction: { expected_revision: document.revision, expected_hash: document.hash, operations: [{ op: 'replace', path: '/deck/slides/0/elements', value: elements.map(element => ({ ...element, x: element.x + dx, y: element.y + dy })) }] } });
  for (const [name, elements] of Object.entries(selections)) {
    const { left, right, top, bottom } = moveLimits(elements, page);
    assert.ok(left <= 0 && top <= 0 && right >= 0 && bottom >= 0, `${name}: it may stay where it is`);
    for (const [dx, dy] of [[0, 0], [left, 0], [right, 0], [0, top], [0, bottom], [left, top], [right, bottom]]) await put(elements, dx, dy).catch(error => assert.fail(`${name}, moved by ${dx}, ${dy}: ${error.message}`));
    // A turned object has two frames that the core accepts, so only an upright one has to stop at these places.
    if (elements.every(element => !(element.rotation || element.visual?.rotation))) for (const [dx, dy] of [[left - 1, 0], [right + 1, 0], [0, top - 1], [0, bottom + 1]]) await assert.rejects(put(elements, dx, dy), /must lie inside/, name);
  }
});

test('a copy lies beside its source as far as the page goes, also of a turned object', async () => {
  const document = await requestCore({ op: 'create_presentation', id: 'copies', title: 'A page' });
  const offsets = [
    [shape('a', 100, 80, 300, 40), [24, 24]],
    [shape('a', 970, 680, 300, 40), [10, 0]],
    // Its frame ends at 1195, and the shape that is drawn at 1275.
    [shape('a', 1155, -70, 40, 200, 90), [5, 24]],
    // This frame reaches beyond the page, and what is drawn has room below it.
    [text('a', -118.8, 300, 300, 40, 90), [24, 24]],
  ];
  for (const [element, [dx, dy]] of offsets) {
    assert.deepEqual(copyOffset([element], page), { dx, dy });
    const copy = { ...element, id: 'copy', x: element.x + dx, y: element.y + dy };
    await requestCore({ op: 'transaction', document, transaction: { expected_revision: document.revision, expected_hash: document.hash, operations: [{ op: 'replace', path: '/deck/slides/0/elements', value: [element, copy] }] } });
  }
});

test('the limits are those of the frame for an upright object and of what is drawn for a turned one', () => {
  const places = elements => { const { left, right, top, bottom } = moveLimits(elements, page), [{ x, y }] = elements; return [x + left, x + right, y + top, y + bottom].map(value => Math.round(value * 100) / 100); };
  assert.deepEqual(places([shape('a', 100, 80, 300, 40)]), [0, 980, 0, 680]);
  // What is drawn is 40 px wide and 300 px high.
  assert.deepEqual(places([shape('a', 500, 300, 300, 40, 90)]), [-130, 1110, 130, 550]);
  assert.deepEqual(places([text('a', -118.8, 300, 300, 40, 90)]), [-130, 1110, 130, 550]);
  // Nearly on its side it covers 71 px by 303 px, and at the edge it lies on the page with its frame of 40 px by 300 px.
  assert.deepEqual(places([shape('a', 500, 300, 300, 40, 84)]), [-114.43, 1094.43, 131.27, 548.73]);
  assert.deepEqual(places([shape('a', -130, 300, 300, 40, 84)]), [-130, 1110, 130, 550]);
});
