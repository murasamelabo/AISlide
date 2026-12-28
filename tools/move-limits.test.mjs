import test from 'node:test';
import assert from 'node:assert/strict';
import { copyOffset } from '../apps/studio/src/copy-offset.ts';
import { moveLimits, sizeWithin } from '../apps/studio/src/move-limits.ts';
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
  'one on its side that ends at the edge': [shape('a', 1110, 300, 300, 40, 90)],
  'the same and an upright object': [shape('a', 1110, 300, 300, 40, 90), shape('b', 300, 500, 200, 60)],
  'one half turned in a corner': [shape('a', 1080, 545, 160, 100, 45)],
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

test('a selection takes a new size as far as the core allows', async () => {
  const start = await requestCore({ op: 'create_presentation', id: 'sizes', title: 'A page' });
  const put = (document, elements) => requestCore({ op: 'transaction', document, transaction: { expected_revision: document.revision, expected_hash: document.hash, operations: [{ op: 'replace', path: '/deck/slides/0/elements', value: elements }] } });
  let limited = 0;
  for (const [name, elements] of Object.entries(selections)) {
    const { document } = await put(start, elements);
    const x = Math.min(...elements.map(element => element.x)), y = Math.min(...elements.map(element => element.y));
    const width = Math.max(...elements.map(element => element.x + element.width)) - x, height = Math.max(...elements.map(element => element.y + element.height)) - y;
    assert.deepEqual(sizeWithin(elements, page, { width, height }), { width, height }, `${name}: it may stay as it is`);
    for (const [wider, higher] of [[1, 0], [0, 1], [-1, 0], [0, -1], [-10, -10], [400, 0], [0, 400], [400, 400], [2000, 1000], [2000, -10], [-10, 2000]]) {
      const [wanted, what] = [{ width: width + wider, height: height + higher }, `${name}, larger by ${wider}, ${higher}`];
      const size = sizeWithin(elements, page, wanted);
      // Each side goes toward what is wanted and not beyond it, and the other one stays when only one is drawn.
      for (const [side, from] of [['width', width], ['height', height]]) assert.ok(size[side] >= Math.min(from, wanted[side]) && size[side] <= Math.max(from, wanted[side]), `${what}: ${side} ${size[side]}`);
      limited += Number(size.width !== wanted.width || size.height !== wanted.height);
      if (size.width === width && size.height === height) continue;
      const resized = elements.length === 1
        ? put(document, [{ ...elements[0], ...size }])
        : requestCore({ op: 'edit_selection', document, expected_revision: document.revision, slide_id: document.deck.slides[0].id, operation: { op: 'resize', ids: elements.map(({ id }) => id), x, y, ...size } });
      await resized.catch(error => assert.fail(`${what}: ${JSON.stringify(size)}: ${error.message}`));
    }
  }
  assert.ok(limited > 40, `${limited}`);
});

test('a turned object is as large as what is drawn of it has room, and a change of one side leaves the other one', () => {
  const sized = (elements, width, height) => { const size = sizeWithin([elements].flat(), page, { width, height }); return [size.width, size.height]; };
  const upright = shape('a', 100, 80, 300, 40);
  assert.deepEqual([sized(upright, 2000, 50), sized(upright, 2000, 2000), sized(upright, 0, -20)], [[1180, 50], [1180, 640], [1, 1]]);
  // On its side it ends at the right edge. A smaller height takes it away from there, and that gives its width some room.
  const side = shape('a', 1110, 300, 300, 40, 90);
  assert.deepEqual([sized(side, 300, 30), sized(side, 310, 40), sized(side, 320, 30), sized(side, 280, 60)], [[300, 30], [300, 40], [310, 30], [280, 60]]);
  // Its frame begins beyond the left edge, from which what is drawn is 11.2 px away.
  const date = text('a', -118.8, 300, 300, 40, 90);
  assert.deepEqual([sized(date, 300, 20), sized(date, 300, 100)], [[300, 20], [300, 62.4]]);
  // In a selection each element takes its share.
  assert.deepEqual(sized([side, shape('b', 300, 500, 200, 60)], 1110, 200), [1110, 200]);
  // One on its side has its width along the height of the selection, so a higher selection does not take it over the right edge.
  assert.deepEqual(sized([side, shape('b', 300, 500, 200, 60)], 1110, 400), [1110, 400]);
  // What lies beyond the page comes back to it. A line has no height that could be a share of one.
  assert.deepEqual(sized(shape('a', 1200, 80, 300, 40), 290, 40), [80, 40]);
  assert.deepEqual(sized({ type: 'connector', id: 'a', x: 100, y: 700, width: 300, height: 0 }, 300, 60), [300, 20]);
  // A place between two pixels does not change what nobody has drawn.
  assert.deepEqual(sized(shape('a', 100.123456, 80.654321, 300.111111, 40.222222), 2000, 40.222222), [1179.8765, 40.222222]);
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
