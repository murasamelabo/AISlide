import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve, join } from 'node:path';
import { AsyncLocalStorage } from 'node:async_hooks';
import { randomBytes, randomUUID } from 'node:crypto';
import { mkdir, mkdtemp, readFile, realpath, rm, symlink, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { Agent, request } from 'node:http';
import { isDeepStrictEqual } from 'node:util';
import { crc32, deflateSync } from 'node:zlib';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { guidedExamples } from './guided-demo.mjs';
import { DRAWN_SLIDE_FIELDS, REVIEW_ATTACHMENTS, REVIEW_LIMITS, REVIEW_PREVIEW, createReviewService, reviewText, slideElements, slideFingerprints, slideGeometry, sniffImage, svgText } from './review-server.mjs';
import { createMakings } from './review-makings.mjs';
import { pointNow } from './review/places.mjs';

const coreEnvironment = process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined;
const reviewTools = ['open_review', 'list_review_comments', 'update_review_comments', 'wait_for_review', 'get_review_attachments', 'register_review_attachments'];

// A PNG image of width x height pixels, black or of random colors, which do not compress, and the start of a JPEG image of that size:
// enough for the review server, which reads the size of an image from its header, though not for a decoder.
function pngImage(width, height, noise = false) {
  const chunk = (type, data) => {
    const head = Buffer.alloc(8);
    head.writeUInt32BE(data.length, 0);
    head.write(type, 4, 'latin1');
    const check = Buffer.alloc(4);
    check.writeUInt32BE(crc32(Buffer.concat([head.subarray(4), data])), 0);
    return Buffer.concat([head, data, check]);
  };
  const header = Buffer.alloc(13);
  header.writeUInt32BE(width, 0);
  header.writeUInt32BE(height, 4);
  header.set([8, 2, 0, 0, 0], 8);
  const rows = noise ? randomBytes((width * 3 + 1) * height) : Buffer.alloc((width * 3 + 1) * height);
  for (let row = 0; row < height; row += 1) rows[row * (width * 3 + 1)] = 0;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', header), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}
const jpegHeader = (width, height) => Buffer.from([0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00, 0xff, 0xc0, 0x00, 0x11, 0x08, height >> 8, height & 255, width >> 8, width & 255,
  0x03, 0x01, 0x22, 0x00, 0x02, 0x11, 0x01, 0x03, 0x11, 0x01, 0xff, 0xd9]);

async function connect(args, name = 'aislide-review-test') {
  const client = new Client({ name, version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), ...args], stderr: 'pipe', env: coreEnvironment });
  await client.connect(transport);
  const call = async (tool, input = {}, options) => {
    const result = await client.callTool({ name: tool, arguments: input }, undefined, options);
    assert.ok(!result.isError, `${tool}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  // The text of a refusal, whether the server answers with an error result or the call fails; a call that succeeds fails the test.
  const refusal = async (tool, input = {}) => {
    let result;
    try { result = await client.callTool({ name: tool, arguments: input }); }
    catch (error) { return error instanceof Error ? error.message : String(error); }
    assert.equal(result.isError, true, `${tool} was not refused: ${JSON.stringify(result.content).slice(0, 300)}`);
    return result.content[0].text;
  };
  return { client, transport, call, refusal };
}

// One request to the review server with the headers the test chooses, Host included.
function http(url, { method = 'GET', headers = {}, body, agent } = {}) {
  const target = new URL(url);
  return new Promise((done, fail) => {
    const sent = request({ host: '127.0.0.1', port: target.port, path: target.pathname + target.search, method, headers, agent: agent ?? false }, response => {
      const chunks = [];
      response.on('data', chunk => chunks.push(chunk));
      response.on('end', () => done({ status: response.statusCode, headers: response.headers, body: Buffer.concat(chunks) }));
    });
    sent.on('error', fail);
    sent.end(body);
  });
}

async function until(check, what, timeoutMs = 10000) {
  const started = performance.now();
  while (!(await check())) {
    if (performance.now() - started > timeoutMs) assert.fail(`Timed out waiting for ${what}`);
    await new Promise(next => setTimeout(next, 50));
  }
}

// The five-slide guided example deck.
const guidedDeck = session => session.call('create_guided_presentation', { input: structuredClone(guidedExamples().find(item => item.profile_id === 'consulting-decision')) });

// A server in review mode with a deck (the guided example unless create makes another) and its review page open.
async function reviewedDeck({ outputDirectory = true, args = [], create = guidedDeck } = {}) {
  // The server names its output folder by its real path.
  const directory = outputDirectory ? await realpath(await mkdtemp(join(tmpdir(), 'aislide-review-'))) : undefined;
  const session = await connect(['--review-mode', 'on', '--tool-profile', 'full', ...(directory ? ['--output-dir', directory] : []), ...args]);
  try {
    const { deck_id } = await create(session);
    const opened = await session.call('open_review', { deck_id });
    const url = new URL(opened.url);
    const page = { origin: url.origin, host: url.host, port: url.port, token: url.hash.slice('#token='.length), path: url.pathname };
    const api = (path = '', options = {}) => http(`${page.origin}/api/decks/${deck_id}${path}`, { ...options, headers: { Host: page.host, 'X-AISlide-Review-Token': page.token, ...options.headers } });
    const read = async (path = '') => {
      const response = await api(path);
      assert.equal(response.status, 200, `${path}: ${response.body}`);
      return JSON.parse(response.body);
    };
    const post = (path, value, headers = {}) => api(path, { method: 'POST', body: JSON.stringify(value), headers: { Origin: page.origin, 'Content-Type': 'application/json', ...headers } });
    // A comment as the page adds it, with the fingerprint of its slide as the page shows it now, unless the test gives one.
    const comment = async value => {
      const slide_fingerprint = value.slide_fingerprint ?? (await read('/layout')).slides.find(slide => slide.id === value.slide_id)?.fingerprint;
      const response = await post('/comments', { ...value, slide_fingerprint });
      assert.equal(response.status, 201, response.body.toString());
      return JSON.parse(response.body).comment;
    };
    const close = async () => {
      await session.client.close();
      if (directory) await rm(directory, { recursive: true, force: true });
    };
    return { ...session, directory, deck_id, opened, page, api, read, post, comment, close };
  } catch (error) {
    await session.client.close();
    throw error;
  }
}

test('review text keeps line breaks, drops control characters and counts Unicode scalars', () => {
  assert.equal(reviewText('  見出しを\r\n短く\u0007\t して  '), '見出しを\n短く\t して');
  assert.throws(() => reviewText(' \n\t '), /empty/);
  assert.throws(() => reviewText(42), /required/);
  assert.equal(Array.from(reviewText('😀'.repeat(REVIEW_LIMITS.text))).length, REVIEW_LIMITS.text);
  assert.throws(() => reviewText('😀'.repeat(REVIEW_LIMITS.text + 1)), /exceeds/);
});

test('an SVG image is told from other text after its comments at once, however many comments come before another root', () => {
  const svg = text => svgText(Buffer.from(text));
  // An svg root after a declaration, comments, processing instructions or a document type; a comment ends at its first -->.
  assert.equal(typeof svg('<?xml version="1.0"?>\n<!-- drawn by hand -- with dashes -->\n<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd">\n<svg width="1"/>'), 'string');
  assert.equal(typeof svg('﻿<!----><!-- two --><svg>'), 'string');
  for (const text of ['<!-- --><html>', '<!-- not closed <svg>', '<html><svg>', '<!DOCTYPE svg [<!ENTITY a "x">]><svg/>']) assert.equal(svg(text), undefined, text);
  // Comments before another root, as in a small file whose path the user wrote: a matcher whose comments could run on into the next ones
  // took time that doubled with each comment, seconds at thirty and hours at forty, while the server answered nothing else.
  const started = performance.now();
  assert.equal(sniffImage(Buffer.from(`${'<!---->'.repeat(30)}<x/>`)), undefined);
  assert.ok(performance.now() - started < 1000, `${Math.round(performance.now() - started)} ms for 30 comments`);
  assert.equal(sniffImage(Buffer.from(`${'<!-- a -- b -->\n'.repeat(10000)}<html/>`)), undefined);
  assert.ok(performance.now() - started < 1000, `${Math.round(performance.now() - started)} ms for 10000 comments`);
});

test('an SVG image whose root has a prefix is told by the namespace that the start tag of the root binds to the prefix', () => {
  const svg = text => svgText(Buffer.from(text));
  const namespace = 'http://www.w3.org/2000/svg';
  // As browsers and the core read it, a root with a prefix bound to the SVG namespace is svg, after the same parts as an svg root.
  for (const text of [
    `<s:svg xmlns:s="${namespace}" viewBox="0 0 4 4"><s:rect width="4" height="4"/></s:svg>`,
    `<?xml version="1.0"?>\n<!-- drawn by a tool -->\n<svg:svg\n  width='4' xmlns:svg='${namespace}'/>`,
    `<x.y-z:svg data-note="a > b" xmlns:x.y-z="${namespace}"></x.y-z:svg>`,
  ]) assert.equal(typeof svg(text), 'string', text);
  assert.equal(sniffImage(Buffer.from(`<s:svg xmlns:s="${namespace}"/>`)), 'image/svg+xml');
  // A prefix bound to another namespace, or not bound on the root, is not svg; nor is a root whose name only starts with svg.
  for (const text of [
    '<s:svg xmlns:s="http://example.com/drawing"/>',
    `<s:svg xmlns="${namespace}"/>`,
    `<s:svg xmlns:t="${namespace}"/>`,
    `<s:svgx xmlns:s="${namespace}"/>`,
    `<s:svg data="xmlns:s='${namespace}'"/>`,
  ]) assert.equal(svg(text), undefined, text);
  // The attributes of the root are read up to the first that is not closed, at once however many come before it, as is a long name.
  const started = performance.now();
  assert.equal(svg(`<s:svg${' a="b"'.repeat(20000)} c=d xmlns:s="${namespace}"/>`), undefined);
  assert.equal(svg(`<${'s'.repeat(100000)}x/>`), undefined);
  assert.ok(performance.now() - started < 1000, `${Math.round(performance.now() - started)} ms`);
});

test('review frames place group children in canvas pixels and leave hidden elements out', () => {
  const { elements, truncated } = slideElements([
    { id: 'title', type: 'text', x: 64, y: 24, width: 800, height: 60, text: '  Quarterly\nresults  ' },
    { id: 'hidden', type: 'rect', x: 0, y: 0, width: 10, height: 10, visual: { hidden: true } },
    { id: 'group', type: 'group', x: 100, y: 200, width: 400, height: 200, view_width: 800, view_height: 400, children: [
      { id: 'photo', type: 'picture', x: 80, y: 40, width: 200, height: 100, alt: 'Fictional dashboard' },
      { id: 'inner', type: 'group', x: 400, y: 200, width: 400, height: 200, view_width: 100, view_height: 100, children: [
        { id: 'cell', type: 'table', x: 50, y: 50, width: 50, height: 50, rows: [['Region', 'Sales'], ['East', '12']] },
      ] },
    ] },
  ]);
  assert.equal(truncated, false);
  assert.deepEqual(elements.map(item => item.id), ['title', 'group', 'photo', 'inner', 'cell']);
  assert.deepEqual(elements.find(item => item.id === 'title'), { id: 'title', layer: 'slide', type: 'text', parent_id: null, depth: 0, x: 64, y: 24, width: 800, height: 60, label: 'Quarterly results' });
  assert.deepEqual(elements.find(item => item.id === 'photo'), { id: 'photo', layer: 'slide', type: 'picture', parent_id: 'group', depth: 1, x: 140, y: 220, width: 100, height: 50, label: 'Fictional dashboard' });
  assert.deepEqual(elements.find(item => item.id === 'inner'), { id: 'inner', layer: 'slide', type: 'group', parent_id: 'group', depth: 1, x: 300, y: 300, width: 200, height: 100, label: '' });
  // The inner group scales its view of 100 x 100 to 200 x 100 slide pixels.
  assert.deepEqual(elements.find(item => item.id === 'cell'), { id: 'cell', layer: 'slide', type: 'table', parent_id: 'inner', depth: 2, x: 400, y: 350, width: 100, height: 50, label: 'Region / Sales' });
  const many = slideElements(Array.from({ length: 5 }, (_unused, index) => ({ id: `r${index}`, type: 'rect', x: 0, y: 0, width: 1, height: 1 })), 3);
  assert.equal(many.elements.length, 3);
  assert.equal(many.truncated, true);
});

test('review frames follow flipped groups and include what the layout and the master draw on the slide', () => {
  const flipped = slideElements([
    { id: 'group', type: 'group', x: 100, y: 200, width: 400, height: 200, view_width: 800, view_height: 400, visual: { flip_h: true }, children: [
      { id: 'photo', type: 'picture', x: 80, y: 40, width: 200, height: 100, alt: 'Fictional dashboard' },
      { id: 'inner', type: 'group', x: 400, y: 200, width: 400, height: 200, view_width: 100, view_height: 100, visual: { flip_v: true }, children: [
        { id: 'cell', type: 'table', x: 50, y: 50, width: 50, height: 50, rows: [['Region', 'Sales']] },
      ] },
    ] },
  ]).elements;
  const frame = id => {
    const { x, y, width, height } = flipped.find(item => item.id === id);
    return { x, y, width, height };
  };
  // As the core renders them, a flipped group mirrors its children about the centre of its frame: the same deck unflipped puts the photo
  // at x 140, the inner group at x 300 and the cell at 400, 350 (previous test).
  assert.deepEqual(frame('group'), { x: 100, y: 200, width: 400, height: 200 });
  assert.deepEqual(frame('photo'), { x: 360, y: 220, width: 100, height: 50 });
  assert.deepEqual(frame('inner'), { x: 100, y: 300, width: 200, height: 100 });
  assert.deepEqual(frame('cell'), { x: 100, y: 300, width: 100, height: 50 });

  const deck = { design: {
    masters: [{ id: 'm1', elements: [
      { id: 'logo', type: 'picture', x: 1180, y: 20, width: 80, height: 30, alt: 'Fictional logo' },
      { id: 'title-placeholder', type: 'text', x: 60, y: 30, width: 800, height: 60, text: 'Click to add title', format: { placeholder: { kind: 'title' } } },
    ] }],
    layouts: [
      { id: 'l1', master_id: 'm1', elements: [{ id: 'band', type: 'rect', x: 0, y: 690, width: 1280, height: 30 }] },
      { id: 'l2', master_id: 'm1', elements: [] },
    ],
  } };
  const slide = { id: 's1', layout_id: 'l1', elements: [{ id: 'logo', type: 'text', x: 60, y: 120, width: 400, height: 40, text: 'Same ID as the master logo' }] };
  const shown = slideGeometry(deck, slide);
  assert.deepEqual(shown.elements.map(item => [item.layer, item.id]), [['master:m1', 'logo'], ['layout:l1', 'band'], ['slide', 'logo']], 'the placeholder of the master is not drawn on slides');
  assert.equal(shown.truncated, false);
  assert.deepEqual(slideGeometry(deck, { ...slide, hide_master_graphics: true }).elements.map(item => item.layer), ['slide'], 'a slide without background graphics shows neither the shapes of its master nor those of its layout');
  const hiding = structuredClone(deck);
  hiding.design.layouts[0].hide_master_graphics = true;
  assert.deepEqual(slideGeometry(hiding, slide).elements.map(item => item.layer), ['layout:l1', 'slide'], 'a layout hides the master on all its slides');
  // Like the core, a slide whose layout is missing shows the first one.
  assert.deepEqual(slideGeometry(deck, { ...slide, layout_id: 'gone' }).elements.map(item => item.layer), ['master:m1', 'layout:l1', 'slide']);
  assert.deepEqual(slideGeometry({}, slide).elements.map(item => item.layer), ['slide']);
  // The limit keeps the slide's own elements first.
  const limited = slideGeometry(deck, slide, 2);
  assert.deepEqual(limited.elements.map(item => [item.layer, item.id]), [['layout:l1', 'band'], ['slide', 'logo']]);
  assert.equal(limited.truncated, true);
});

test('a slide fingerprint changes with what the image of the slide shows, and only with that', () => {
  const deck = () => ({
    title: 'Synthetic deck', width: 1280, height: 720,
    design: { theme: { colors: { accent1: '336699' } }, masters: [{ id: 'm1', elements: [] }], layouts: [{ id: 'l1', master_id: 'm1', elements: [] }, { id: 'l2', master_id: 'm1', elements: [] }] },
    slides: [
      { id: 's1', layout_id: 'l1', title: 'One', background: 'FFFFFF', elements: [{ id: 'headline', type: 'text', x: 0, y: 0, width: 100, height: 40, text: 'Hello' }], notes: 'Say hello' },
      { id: 's2', layout_id: 'l1', title: 'Two', background: 'FFFFFF', elements: [] },
    ],
  });
  const fingerprints = (edit = () => {}) => {
    const value = deck();
    edit(value);
    return slideFingerprints(value);
  };
  const [first, second] = fingerprints();
  assert.notEqual(first, second);
  assert.deepEqual(fingerprints(value => {
    Object.assign(value, { version: 2, title: 'Renamed deck', auxiliary_design: { notes_master: { elements: [] } } });
    Object.assign(value.slides[0], { title: 'Renamed slide', notes: 'Say it twice', notes_paragraphs: [{ runs: [{ text: 'Say it twice' }] }], native_source_id: 'synthetic-source', review: { reading_order: ['headline'] } });
  }), [first, second], 'titles, notes, review data, the native source and the notes and handout design are not drawn');
  const edited = fingerprints(value => { value.slides[0].elements[0].text = 'Hi'; });
  assert.notEqual(edited[0], first, 'an edit of the slide changes its fingerprint');
  assert.equal(edited[1], second, 'and leaves the other slides as they were');
  for (const [field, edit] of [
    ['background', slide => { slide.background = 'F2F2F2'; }],
    ['inherit_background', slide => { slide.inherit_background = true; }],
    ['layout_id', slide => { slide.layout_id = 'l2'; }],
    ['hide_master_graphics', slide => { slide.hide_master_graphics = true; }],
  ]) {
    const changed = fingerprints(value => edit(value.slides[0]));
    assert.ok(changed[0] !== first && changed[1] === second, `${field} is drawn`);
  }
  for (const [what, edit] of [
    ['the master', value => { value.design.masters[0].elements.push({ id: 'logo', type: 'rect', x: 0, y: 0, width: 10, height: 10 }); }],
    ['the layout', value => { value.design.layouts[0].background = 'F2F2F2'; }],
    ['the theme', value => { value.design.theme.colors.accent1 = '993366'; }],
    ['the slide size', value => { value.width = 960; }],
  ]) {
    const changed = fingerprints(edit);
    assert.ok(changed[0] !== first && changed[1] !== second, `a change of ${what} changes every slide that shows it`);
  }
});

test('a slide fingerprint follows the fonts that the core draws text with and the page number that the slide shows', () => {
  const deck = (edit = () => {}) => {
    const value = {
      title: 'Synthetic deck', width: 1280, height: 720,
      design: { theme: { colors: { accent1: '336699' } }, masters: [{ id: 'm1', elements: [] }], layouts: [{ id: 'l1', master_id: 'm1', elements: [] }] },
      slides: [
        { id: 's1', layout_id: 'l1', title: 'One', elements: [{ id: 'headline', type: 'text', x: 0, y: 0, width: 100, height: 40, text: 'Hello' }] },
        { id: 's2', layout_id: 'l1', title: 'Two', elements: [] },
      ],
    };
    edit(value);
    return value;
  };
  const byId = value => Object.fromEntries(slideFingerprints(value).map((fingerprint, index) => [value.slides[index].id, fingerprint]));
  const font = license_acknowledged => ({ family: 'Synthetic Sans', style: 'regular', base64: 'AAEAAAAKAIAAAwAgT1MvMg==', license_acknowledged });
  const plain = byId(deck());
  assert.deepEqual(byId(deck(value => { value.embedded_fonts = [font(false)]; })), plain, 'a font whose license is not acknowledged is not drawn with');
  const used = byId(deck(value => { value.embedded_fonts = [font(true)]; }));
  assert.ok(used.s1 !== plain.s1 && used.s2 !== plain.s2, 'a font that the core draws text with changes every slide');
  const other = byId(deck(value => { value.embedded_fonts = [{ ...font(true), base64: 'AAEAAAALAIAAAwAwT1MvMg==' }]; }));
  assert.ok(other.s1 !== used.s1 && other.s2 !== used.s2, 'and so does another font in its place');

  // The slides whose fingerprints change when the two slides swap places. The core draws the position of a slide in place of the cached
  // text of a slide number field; other fields are drawn from their cached text, which is part of the slide.
  const field = (id, kind, text) => ({ id, type: 'text', x: 1180, y: 680, width: 80, height: 30, text, format: { paragraphs: [{ runs: [{ text, field: { id: '{00112233-4455-6677-8899-AABBCCDDEEFF}', kind } }] }] } });
  const number = (id = 'number') => field(id, 'slidenum', '1');
  const moved = edit => {
    const value = deck(edit);
    const before = byId(value);
    const after = byId({ ...value, slides: [...value.slides].reverse() });
    return Object.keys(before).filter(id => before[id] !== after[id]);
  };
  const placeholder = { index: 3, kind: 'slide_number' };
  for (const [what, edit, expected] of [
    ['no page number', () => {}, []],
    ['a date field', value => { value.slides[0].elements.push(field('date', 'datetime1', 'June 1, 2026')); }, []],
    ['a page number on the slide', value => { value.slides[0].elements.push(number()); }, ['s1']],
    ['a page number in a shape', value => { value.slides[0].elements.push({ ...number(), type: 'shape', preset: 'rect' }); }, ['s1']],
    ['a page number within a group', value => { value.slides[0].elements.push({ id: 'footer', type: 'group', x: 0, y: 600, width: 1280, height: 120, view_width: 1280, view_height: 120, children: [number()] }); }, ['s1']],
    ['a page number on the master', value => { value.design.masters[0].elements.push(number()); }, ['s1', 's2']],
    ['a page number on the layout', value => { value.design.layouts[0].elements.push(number()); }, ['s1', 's2']],
    ['a page number on the master, under a slide that hides the graphics of its master', value => { value.design.masters[0].elements.push(number()); value.slides[1].hide_master_graphics = true; }, ['s1']],
    ['the page number placeholder of the layout, which is not drawn on a slide', value => { value.design.layouts[0].elements.push({ ...number(), format: { ...number().format, placeholder } }); }, []],
    ['a hidden page number', value => { value.slides[0].elements.push({ ...number(), visual: { hidden: true } }); }, []],
    ['a page number within a hidden group', value => { value.slides[0].elements.push({ id: 'footer', type: 'group', x: 0, y: 600, width: 1280, height: 120, view_width: 1280, view_height: 120, children: [number()], visual: { hidden: true } }); }, []],
  ]) assert.deepEqual(moved(edit), expected, what);
});

test('an element label gives the page number that the core draws on the slide, not the cached text of a slide number field', () => {
  // The page names elements by their labels, and a comment keeps the label of its element as what the user saw.
  const run = (text, kind) => ({ text, ...(kind ? { field: { id: '{00112233-4455-6677-8899-AABBCCDDEEFF}', kind } } : {}) });
  const text = (id, ...runs) => ({ id, type: 'text', x: 0, y: 0, width: 100, height: 20, text: runs.map(item => item.text).join(''), format: { paragraphs: [{ runs }] } });
  const deck = {
    width: 1280, height: 720,
    design: {
      masters: [{ id: 'm1', elements: [text('master-number', run('9', 'slidenum'))] }],
      layouts: [{ id: 'l1', master_id: 'm1', elements: [text('layout-footer', run('Page '), run('9', 'slidenum'), run(' of 12'))] }],
    },
    slides: [{ id: 's1', layout_id: 'l1', elements: [
      text('number', run('9', 'slidenum')),
      { ...text('shape-number', run('9', 'slidenum')), type: 'shape', preset: 'rect' },
      { id: 'footer', type: 'group', x: 0, y: 600, width: 1280, height: 120, view_width: 1280, view_height: 120, children: [text('grouped-number', run('No. '), run('9', 'slidenum'))] },
      text('date', run('June 1, 2026', 'datetime1')),
      { id: 'lines', type: 'text', x: 0, y: 0, width: 100, height: 40, text: 'Slide 9\nnext', format: { paragraphs: [{ runs: [run('Slide '), run('9', 'slidenum')] }, { runs: [run('next')] }] } },
    ] }],
  };
  const labels = number => Object.fromEntries(slideGeometry(deck, deck.slides[0], REVIEW_LIMITS.elements, number).elements.map(item => [`${item.layer}/${item.id}`, item.label]));
  assert.deepEqual(labels(3), {
    'master:m1/master-number': '3', 'layout:l1/layout-footer': 'Page 3 of 12', 'slide/number': '3', 'slide/shape-number': '3',
    'slide/footer': '', 'slide/grouped-number': 'No. 3', 'slide/date': 'June 1, 2026', 'slide/lines': 'Slide 3 next',
  });
  // Without the position of the slide, a label keeps the text as the document holds it.
  assert.equal(labels(undefined)['slide/number'], '9');
});

test('the point of a comment keeps its place in the frame of its element, and any other point stays where the user clicked', () => {
  // The user clicked a quarter along the element and three quarters down.
  const frame = { x: 100, y: 200, width: 400, height: 100 };
  const comment = Object.freeze({ point: Object.freeze({ x: 200, y: 275 }), element_frame: Object.freeze({ ...frame }) });
  for (const [what, element, expected] of [
    ['moved', { ...frame, x: 300, y: 50 }, { x: 400, y: 125 }],
    ['larger', { ...frame, width: 800, height: 300 }, { x: 300, y: 425 }],
    ['moved and smaller, to a tenth of a pixel', { x: 0, y: 0, width: 33, height: 11 }, { x: 8.3, y: 8.3 }],
    ['of no width any more', { ...frame, x: 640, width: 0 }, { x: 640, y: 275 }],
    ['where it was', { ...frame }, { x: 200, y: 275 }],
    ['gone', undefined, { x: 200, y: 275 }],
  ]) assert.deepEqual(pointNow(comment, element), expected, what);
  // An upright line has no width, and a click some pixels beside it is still on it. So a point off the frame counts as one on its edge, and
  // along a side without any length as one in the middle, whatever length that side has now.
  const line = { x: 500, y: 100, width: 0, height: 200 };
  const beside = { point: { x: 503, y: 97 }, element_frame: line };
  assert.deepEqual(pointNow(beside, { ...line, x: 700, height: 400 }), { x: 700, y: 100 });
  assert.deepEqual(pointNow(beside, { ...line, width: 60 }), { x: 530, y: 100 });
  assert.deepEqual(pointNow({ point: { x: 510, y: 304 }, element_frame: line }, { ...line, y: 0, width: 60 }), { x: 530, y: 200 });
  // As long as the element is where it was, the point is where the user clicked, off the frame or not.
  assert.deepEqual(pointNow(beside, { ...line }), beside.point);
  // A comment at a point is on no element, so nothing takes it along, and one on a whole slide has no point.
  for (const element_frame of [null, undefined]) assert.deepEqual(pointNow({ point: { x: 1, y: 2 }, element_frame }, frame), { x: 1, y: 2 });
  for (const point of [null, undefined]) assert.equal(pointNow({ point, element_frame: frame }, { ...frame, x: 0 }), null);
});

// The names that slides and elements get back when a rebuild with these successors is undone, as the receipt of the undo has them.
const undone = successors => Object.fromEntries(Object.entries(successors).filter(([, next]) => next)
  .map(([id, { slide_id, elements }]) => [slide_id, { slide_id: id, elements: Object.fromEntries(Object.entries(elements).map(([own, now]) => [now, own])) }]));

// Numbers that look random and are the same in every run.
const randomly = seed => () => {
  seed = (seed + 0x6d2b79f5) | 0;
  let mixed = Math.imul(seed ^ (seed >>> 15), seed | 1);
  mixed ^= mixed + Math.imul(mixed ^ (mixed >>> 7), mixed | 61);
  return ((mixed ^ (mixed >>> 14)) >>> 0) / 2 ** 32;
};

test('a comment is followed to the same slide and element over any rebuilds, edits, undos and redos of its deck, also when a content comes again', () => {
  const seen = { crossed: 0, again: 0, back: 0, told: 0, same: 0 };
  for (let seed = 1; seed <= 6; seed += 1) {
    const random = randomly(seed);
    const shuffled = list => list.map(value => [random(), value]).sort(([one], [other]) => one - other).map(([, value]) => value);
    // The model knows each slide and each element of a report as a thing of its own. A rebuild gives them their IDs: the slides by their order
    // in the report, the elements by their order on the slide. The contents of the deck up to the next rebuild have these names.
    let last = 0;
    const thing = () => (last += 1);
    const named = slides => new Map(shuffled(slides).map(([slide, elements], at) => [slide, {
      id: `slide-${at + 1}`, elements: new Map(shuffled(elements).map((element, place) => [element, `s${at + 1}-part-${place + 1}`])),
    }]));
    const content = (slides, more = {}) => ({ hash: `content-${thing()}`, slides, drawn: [], ...more });
    // The IDs that things have in one content by those that they have in another: what the core tells about a rebuild. through: contents on the
    // way that must have them too.
    const names = (from, to, through = []) => Object.fromEntries([...from.slides].flatMap(([slide, { id, elements }]) => {
      const now = to.slides.get(slide);
      if (!now || through.some(({ slides }) => !slides.has(slide))) return [];
      const kept = [...elements].filter(([element]) => now.elements.has(element) && through.every(({ slides }) => slides.get(slide).elements.has(element)));
      return [[id, { slide_id: now.id, elements: Object.fromEntries(kept.map(([element, own]) => [own, now.elements.get(element)])) }]];
    }));

    const slide = () => [thing(), [thing(), thing(), thing()]];
    let now = content(named([slide(), slide(), slide(), slide()]), { rebuilt: true });
    const makings = createMakings(now.hash);
    // The steps back and on: the content that each leads to, and whether it goes over a rebuild.
    const [past, future, comments] = [[], [], []];
    // The contents in the order in which the deck had them, and the pairs of which the second was made anew from the first.
    const log = [now];
    const pairs = new Set();
    // The steps of its history in the order in which the deck was at them, each with its content.
    const visits = [{ step: makings.step, content: now }];
    const where = () => new Map(comments.map(({ id }) => [id, makings.place(id)]));
    for (let step = 0; step < 170; step += 1) {
      const [before, number, places] = [now, makings.number, where()];
      const act = random();
      if (act < 0.35) {
        // The report leaves out some slides and elements, has new ones and another order. It never has what somebody drew by hand. Now and then
        // it is an earlier report again, which gives the same slides as it did then.
        const kept = [...now.slides].filter(() => random() < 0.85).map(([own, { elements }]) => [own, [...elements.keys()].filter(() => random() < 0.85)]);
        for (const [, elements] of kept) if (random() < 0.4) elements.push(thing());
        const earlier = log.filter(({ rebuilt }) => rebuilt);
        const again = random() < 0.3;
        const next = again ? earlier[Math.floor(random() * earlier.length)] : content(named([...kept, ...(random() < 0.6 ? [slide()] : [])]), { rebuilt: true });
        makings.rebuilt(now.hash, next.hash, { ...Object.fromEntries([...now.slides.values()].map(({ id }) => [id, null])), ...names(now, next) });
        if (next.hash !== now.hash) {
          pairs.add(`${now.hash} ${next.hash}`);
          past.push({ to: now, remade: true });
          if (past.length > 30) past.shift();
          future.length = 0;
          now = next;
          seen.again += Number(again);
        }
      } else if (act < 0.55) {
        // An edit by hand leaves the IDs as they are. It may draw an element.
        const [own] = shuffled([...now.slides.keys()]);
        past.push({ to: now, remade: false });
        future.length = 0;
        now = content(now.slides, { drawn: random() < 0.5 && own ? [...now.drawn, [own, `drawn-${thing()}`]] : now.drawn });
        makings.edited(now.hash);
      } else {
        const back = act < 0.8;
        const [from, onto] = back ? [past, future] : [future, past];
        if (from.length) {
          const { to, remade } = from.pop();
          onto.push({ to: now, remade });
          makings.restored(to.hash, back, remade ? names(now, to) : null);
          now = to;
        }
      }
      if (now !== before) {
        log.push(now);
        visits.push({ step: makings.step, content: now });
      }
      const crossed = [`${before.hash} ${now.hash}`, `${now.hash} ${before.hash}`].some(pair => pairs.has(pair));
      seen.crossed += Number(crossed && act >= 0.55);

      // What a comment is on is found as long as each step on its way has it, and again in a content in which it was found before.
      const at = `seed ${seed}, step ${step}`;
      for (const comment of comments) {
        const place = makings.place(comment.id);
        const own = comment.layer && [place.element_id].filter(Boolean);
        assert.deepEqual(place.element_path, own ?? [], at);
        if (comment.drawn) {
          // Nothing else ever gets the comment on what somebody drew by hand.
          assert.ok(['', comment.drawn].includes(place.element_id), `${at}: ${JSON.stringify([comment, place])}`);
          continue;
        }
        const slide = now.slides.get(comment.slide);
        const there = !slide ? 0 : comment.layer !== 'slide' || slide.elements.has(comment.element) ? 2 : 1;
        const [step, again] = [Math.min(comment.found, there), comment.known.get(now.hash) ?? 0];
        seen.back += Number(again > step);
        comment.found = Math.max(step, again);
        comment.known.set(now.hash, comment.found);
        const element_id = !comment.layer ? null : comment.found < 2 ? '' : comment.layer === 'slide' ? slide.elements.get(comment.element) : 'logo';
        assert.deepEqual([place.slide_id, place.element_id], [comment.found ? slide.id : '', element_id], `${at}: ${JSON.stringify(comment)}`);
      }
      // The number tells a page that names or places may be others now. It never comes back.
      const moved = [...places].some(([id, { slide_id, element_id }]) => slide_id !== makings.place(id).slide_id || element_id !== makings.place(id).element_id);
      assert.deepEqual([makings.number > number, makings.number < number], [crossed || moved, false], at);

      // A page that shows an earlier step is told where its things went from there, over the steps since the deck left it last, and each of them
      // goes the way of a comment on it.
      const present = [...now.slides.values()].map(({ id, elements }) => [id, [...elements.values()]]);
      for (const { step: from, content: shown } of shuffled([...new Map(visits.map(visit => [visit.step, visit])).values()]).slice(0, 4)) {
        const way = [];
        for (let step = from; step !== makings.step; step = way.at(-1).step) way.push(visits[visits.findLastIndex(visit => visit.step === step) + 1]);
        const contents = way.map(({ content }) => content);
        const remade = contents.some((next, index) => { const last = contents[index - 1] ?? shown; return pairs.has(`${last.hash} ${next.hash}`) || pairs.has(`${next.hash} ${last.hash}`); });
        const stays = (slide, element) => {
          const known = new Map([[shown.hash, 2]]);
          let found = 2;
          for (const { hash, slides } of contents) {
            const there = !slides.has(slide) ? 0 : element === undefined || slides.get(slide).elements.has(element) ? 2 : 1;
            found = Math.max(Math.min(found, there), known.get(hash) ?? 0);
            known.set(hash, found);
          }
          return found === 2;
        };
        const expected = [...shown.slides].filter(([slide]) => stays(slide)).map(([slide, { id, elements }]) => {
          const own = now.slides.get(slide);
          return [id, { slide_id: own.id, elements: Object.fromEntries([...elements].filter(([element]) => stays(slide, element)).map(([element, name]) => [name, own.elements.get(element)])) }];
        });
        // What is told about slides and elements that this step does not have, but another one on the way, is nothing that a page asks for.
        const asked = names => Object.fromEntries([...shown.slides.values()].filter(({ id }) => names[id]).map(({ id, elements }) => {
          const { slide_id, elements: told } = names[id];
          return [id, { slide_id, elements: Object.fromEntries([...elements.values()].filter(name => name in told).map(name => [name, told[name]])) }];
        }));
        const told = makings.names(from, present);
        assert.deepEqual(told && asked(told), remade ? Object.fromEntries(expected) : null, `${at}: from ${shown.hash}`);
        seen.told += Number(remade);
        seen.same += Number(remade && shown.hash === now.hash);
      }

      // The user comments on a slide, on one of its elements, on something that its layout draws and on something drawn by hand.
      const [target] = shuffled([...now.slides]);
      if (target && random() < 0.6) {
        const [own, { id: slide_id, elements }] = target;
        const [part] = shuffled([...elements]);
        const [drawn] = shuffled(now.drawn.filter(([on]) => on === own));
        for (const [element_id, element_layer, more] of [[null, null, {}], ['logo', 'layout:plain', {}], ...(part ? [[part[1], 'slide', { element: part[0] }]] : []), ...(drawn ? [[drawn[1], 'slide', { drawn: drawn[1] }]] : [])]) {
          const id = `c${comments.length + 1}`;
          makings.put({ id, slide_id, element_id, element_layer, element_path: element_id ? [element_id] : [] });
          comments.push({ id, slide: own, layer: element_layer, found: 2, known: new Map([[now.hash, 2]]), ...more });
        }
      }
    }
  }
  assert.ok(seen.crossed > 100 && seen.again > 40 && seen.back > 100 && seen.told > 1000 && seen.same > 10, JSON.stringify(seen));
});

test('whatever contents come again, an edit by hand moves no comment, and an undo and a redo take each one to where it was at that step', () => {
  const seen = { met: 0, edited: 0, stepped: 0, told: 0, kept: 0 };
  for (let seed = 1; seed <= 40; seed += 1) {
    const random = randomly(seed);
    const pick = list => list[Math.floor(random() * list.length)];
    const shuffled = list => list.map(value => [random(), value]).sort(([one], [other]) => one - other).map(([, value]) => value);
    // Three slides with three elements each, always under the same IDs. There are only five contents, so most steps lead to one that the deck had
    // before, by another way: a report that gives new names, or an edit by hand, which leaves them.
    const [slides, elements] = [['slide-1', 'slide-2', 'slide-3'], ['part-1', 'part-2', 'part-3']];
    const hashes = ['one', 'two', 'three', 'four', 'five'];
    const report = () => { const turned = shuffled(slides); return Object.fromEntries(slides.map((slide, at) => [slide, random() < 0.1 ? null : { slide_id: turned[at], elements: Object.fromEntries(shuffled(elements).flatMap((element, at) => (random() < 0.1 ? [] : [[elements[at], element]]))) }])); };
    const found = ({ slide_id, element_id }) => Boolean(slide_id && element_id);
    const told = (names, { slide_id, element_id }) => { const slide = names[slide_id]; const now = slide?.elements[element_id]; return { slide_id: slide?.slide_id ?? '', element_id: now ?? '', element_path: now ? [now] : [] }; };
    const makings = createMakings(hashes[0]);
    const comments = [];
    const where = () => new Map(comments.map(id => [id, makings.place(id)]));
    // Each step with the names that led to it, or null, and where the comments were at it. by content: each place that a comment had in it.
    const steps = [{ hash: hashes[0], names: null, places: new Map() }];
    const had = new Map();
    let at = 0;
    for (let count = 0; count < 120; count += 1) {
      const [before, number, { hash }] = [where(), makings.number, steps[at]];
      const act = random();
      const next = pick(hashes.filter(other => other !== hash));
      const what = `seed ${seed}, step ${count}`;
      steps[at].places = before;
      if (act < 0.55) {
        const names = act < 0.3 ? report() : null;
        if (names) makings.rebuilt(hash, next, names); else makings.edited(next);
        steps.splice(at += 1, steps.length, { hash: next, names, places: new Map() });
        for (const [id, place] of before) {
          if (!found(place)) continue;
          const now = makings.place(id);
          if (!names) { assert.deepEqual(now, place, what); seen.edited += 1; continue; }
          // A report that gives a content again may find the comment where it was in it.
          const [expected, known] = [told(names, place), had.get(`${next} ${id}`) ?? []];
          if (known.length) assert.ok([expected, ...known].some(one => isDeepStrictEqual(one, now)), `${what}: ${JSON.stringify([id, now, expected, known])}`);
          else assert.deepEqual(now, expected, what);
          seen[isDeepStrictEqual(now, expected) ? 'told' : 'kept'] += 1;
        }
      } else {
        const back = act < 0.8;
        if (!steps[back ? at - 1 : at + 1]) continue;
        const { names } = steps[back ? at : at + 1];
        at += back ? -1 : 1;
        makings.restored(steps[at].hash, back, names && (back ? undone(names) : names));
        for (const [id, place] of before) {
          const [now, own] = [makings.place(id), steps[at].places.get(id)];
          // What was lost at the step may be found by now, as this content came again.
          if (own ? !found(own) : !found(place)) continue;
          const expected = own ?? (names ? told(back ? undone(names) : names, place) : place);
          if (found(expected)) { assert.deepEqual(now, expected, what); seen.stepped += 1; }
        }
      }
      seen.met += Number(steps.some((step, index) => index !== at && step.hash === steps[at].hash));
      const moved = [...before].some(([id, place]) => !isDeepStrictEqual(makings.place(id), place));
      assert.ok(makings.number > number || !moved && makings.number === number, what);
      if (random() < 0.5) {
        const [id, slide_id, element_id] = [`c${comments.length + 1}`, pick(slides), pick(elements)];
        makings.put({ id, slide_id, element_id, element_layer: 'slide', element_path: [element_id] });
        comments.push(id);
      }
      for (const [id, place] of where()) { const key = `${steps[at].hash} ${id}`; had.set(key, [...had.get(key) ?? [], place]); }
    }
  }
  assert.ok(seen.met > 2000 && seen.edited > 5000 && seen.stepped > 5000 && seen.told > 5000 && seen.kept > 500, JSON.stringify(seen));
});

test('what a page is about to comment on goes the way of a comment that was put there at that step, whatever contents come again', () => {
  const seen = { stayed: 0, moved: 0, gone: 0, apart: 0 };
  for (let seed = 1; seed <= 12; seed += 1) {
    const random = randomly(seed);
    const pick = list => list[Math.floor(random() * list.length)];
    const shuffled = list => list.map(value => [random(), value]).sort(([one], [other]) => one - other).map(([, value]) => value);
    const [slides, elements] = [['slide-1', 'slide-2', 'slide-3'], ['part-1', 'part-2', 'part-3']];
    const report = () => { const turned = shuffled(slides); return Object.fromEntries(slides.map((slide, at) => [slide, random() < 0.2 ? null : { slide_id: turned[at], elements: Object.fromEntries(shuffled(elements).flatMap((element, at) => (random() < 0.1 ? [] : [[elements[at], element]]))) }])); };
    const present = slides.map(slide => [slide, elements]);
    let hash = 'one';
    const makings = createMakings(hash);
    const steps = [];
    for (let count = 0; count < 40; count += 1) {
      // A comment on each slide and on each element.
      const comments = present.flatMap(([slide_id, elements]) => [null, ...elements].map(element_id => ({ id: `${count} ${slide_id} ${element_id}`, slide_id, element_id })));
      for (const { id, slide_id, element_id } of comments) makings.put({ id, slide_id, element_id, element_layer: element_id && 'slide', element_path: element_id ? [element_id] : [] });
      steps.push({ step: makings.step, comments });
      const next = pick(['one', 'two', 'three', 'four'].filter(other => other !== hash));
      if (random() < 0.5) makings.rebuilt(hash, next, report()); else makings.edited(next);
      hash = next;
      for (const { step, comments } of steps) {
        const names = makings.names(step, present);
        for (const { id, slide_id, element_id } of comments) {
          const [place, what] = [makings.place(id), `seed ${seed}, step ${count}, comment ${id}`];
          const slide = names ? names[slide_id] : { slide_id, elements: { [element_id]: element_id } };
          const element = slide?.elements[element_id];
          if (element_id === null) assert.equal(place.slide_id, slide?.slide_id ?? '', what);
          else if (element) assert.deepEqual([place.slide_id, place.element_id], [slide.slide_id, element], what);
          // A page takes an element only on the slide on which it takes the point. A comment on the element alone may be found on another one.
          else assert.ok(!place.element_id || place.slide_id !== slide?.slide_id, what);
          seen[element_id && !element ? (place.element_id ? 'apart' : 'gone') : !slide ? 'gone' : slide.slide_id === slide_id && (!element_id || element === element_id) ? 'stayed' : 'moved'] += 1;
        }
      }
    }
  }
  assert.ok(seen.stayed > 5000 && seen.moved > 5000 && seen.gone > 5000, JSON.stringify(seen));
});

test('two steps with the same content have names of their own: a page that shows the first one is told where its card is at the other', () => {
  const makings = createMakings('content');
  const first = makings.step;
  const all = [['slide-1', ['north', 'south']]];
  // The report has the two cards in the other order. Then somebody writes the words of each into the other one, which gives the first content.
  const turned = { 'slide-1': { slide_id: 'slide-1', elements: { north: 'south', south: 'north' } } };
  makings.put({ id: 'c1', slide_id: 'slide-1', element_id: 'north', element_layer: 'slide', element_path: ['north'] });
  makings.rebuilt('content', 'turned', turned);
  makings.edited('content');
  assert.deepEqual([makings.names(first, all), makings.place('c1').element_id], [turned, 'south']);
  makings.restored('turned', true, null);
  makings.restored('content', true, undone(turned));
  assert.deepEqual([makings.step, makings.names(first, all), makings.place('c1').element_id], [first, null, 'north'], 'at the first step again');
  // What a report leaves out is there again with the content of before. The names of the report say nothing of it.
  makings.rebuilt('content', 'without', { 'slide-1': null });
  assert.deepEqual([makings.names(first), makings.place('c1').slide_id], [{}, '']);
  makings.edited('content');
  assert.deepEqual([makings.names(first, all), makings.place('c1').element_id], [{ 'slide-1': { slide_id: 'slide-1', elements: { north: 'north', south: 'south' } } }, 'north']);
});

test('the last steps of a deck are known, more than its undo history leads to, and nothing is said about what came before them', () => {
  const makings = createMakings('content-0');
  const steps = [makings.step];
  // Each report has the last of three slides in front.
  const turned = slide => ({ slide_id: `slide-${slide % 3 + 1}`, elements: { [`s${slide}-title`]: `s${slide % 3 + 1}-title` } });
  const successors = { 'slide-1': turned(1), 'slide-2': turned(2), 'slide-3': turned(3) };
  // Where the title of the first slide is after so many rebuilds.
  const title = count => ({ slide_id: `slide-${count % 3 + 1}`, element_id: `s${count % 3 + 1}-title`, element_path: [`s${count % 3 + 1}-title`] });
  const gone = { slide_id: '', element_id: '', element_path: [] };
  makings.put({ id: 'c1', element_layer: 'slide', ...title(0) });
  for (let count = 1; count <= 200; count += 1) {
    makings.rebuilt(`content-${count - 1}`, `content-${count}`, successors);
    assert.deepEqual(makings.place('c1'), title(count), `after ${count} rebuilds`);
    steps.push(makings.step);
  }
  // A page that shows an earlier step is told the names of now, or that nothing is known any more, but never other names.
  for (let back = 1; back <= 200; back += 1) {
    const [names, turns] = [makings.names(steps[200 - back]), back % 3];
    const known = Object.fromEntries([1, 2, 3].map(slide => [`slide-${slide}`, { slide_id: title(slide - 1 + turns).slide_id, elements: { [`s${slide}-title`]: title(slide - 1 + turns).element_id } }]));
    assert.deepEqual(names, back <= 60 || Object.keys(names).length ? known : {}, `${back} rebuilds behind`);
  }
  assert.deepEqual([steps[0], 'no-step', '', 0].map(step => makings.names(step)), [{}, {}, {}, {}]);

  // A full undo history leads 30 steps back, and on again.
  for (let back = 1; back <= 30; back += 1) {
    makings.restored(`content-${200 - back}`, true, undone(successors));
    assert.deepEqual(makings.place('c1'), title(200 - back), `${back} steps back`);
  }
  for (let back = 29; back >= 0; back -= 1) {
    makings.restored(`content-${200 - back}`, false, successors);
    assert.deepEqual(makings.place('c1'), title(200 - back), `redone up to ${back} steps back`);
  }
  // However many reports are tried and undone, the content that they start from stays known: what they leave out comes back.
  for (let count = 1; count <= 150; count += 1) {
    makings.rebuilt('content-200', `try-${count}`, { 'slide-1': null });
    assert.deepEqual(makings.place('c1'), gone, `try ${count}`);
    makings.restored('content-200', true, {});
    assert.deepEqual(makings.place('c1'), title(200), `try ${count}, undone`);
  }
});

test('an undo of a rebuild that nobody told leaves nothing in its place, and the number of a deck grows with every place that changes', () => {
  const makings = createMakings('first');
  const titled = { slide_id: 'slide-2', element_id: 's2-title', element_path: ['s2-title'] };
  const gone = { slide_id: '', element_id: '', element_path: [] };
  const step = (what, moved, expected) => {
    const { number } = makings;
    what();
    assert.deepEqual([Math.sign(makings.number - number), makings.place('c1')], [Number(moved), expected]);
  };
  makings.put({ id: 'c1', element_layer: 'slide', ...titled });
  const first = makings.step;
  step(() => makings.edited('edited'), false, titled);
  const edited = makings.step;
  step(() => makings.restored('first', true, null), false, titled);
  step(() => makings.restored('before', true, {}), true, gone);
  assert.deepEqual([makings.names(first), makings.names(makings.step)], [{}, null]);
  step(() => makings.restored('first', false, {}), true, titled);
  step(() => makings.restored('edited', false, null), false, titled);
  // What is told to be there again under its name stays, and nothing else.
  const same = { 'slide-2': { slide_id: 'slide-2', elements: { 's2-title': 's2-title' } } };
  step(() => makings.restored('partly', false, same), true, titled);
  assert.deepEqual(makings.names(edited), same);
  step(() => makings.restored('edited', true, null), false, titled);
  // The report of the first content again, after one without the slide: the comment is where the user put it. An edit by hand then gives a
  // content that the deck had before, with another place for a comment, although no name changes.
  step(() => makings.rebuilt('edited', 'without', { 'slide-2': null }), true, gone);
  step(() => makings.rebuilt('without', 'first', {}), true, titled);
  step(() => makings.rebuilt('first', 'without', { 'slide-2': null }), true, gone);
  step(() => makings.rebuilt('without', 'new', {}), true, gone);
  step(() => makings.edited('first'), true, titled);
  makings.drop('c1');
  assert.throws(() => makings.place('c1'));
});

test('the review follows the deck and slide fields and the element limit of the core', async () => {
  // Each field of a deck and of a slide in the core is either drawn, and so in the fingerprint, or not drawn. A field that the core adds
  // fails here until it is placed in one of the two.
  const model = await readFile(resolve('crates/aislide-core/src/model.rs'), 'utf8');
  const fields = name => {
    const body = model.match(new RegExp(`pub struct ${name} \\{([\\s\\S]*?)\\n\\}`))?.[1];
    assert.ok(body, `struct ${name} in model.rs`);
    return [...body.matchAll(/pub (\w+):/g)].map(match => match[1]).sort();
  };
  assert.deepEqual(fields('Slide'), [...DRAWN_SLIDE_FIELDS, 'id', 'title', 'notes', 'notes_paragraphs', 'native_source_id', 'review'].sort());
  const drawnDeckFields = ['width', 'height', 'slides', 'design', 'embedded_fonts'];
  assert.deepEqual(fields('Deck'), [...drawnDeckFields, 'version', 'title', 'auxiliary_design'].sort());
  // Every element that the core can draw on a slide has a frame: at most so many in the slide, its layout and its master each.
  const limits = await readFile(resolve('crates/aislide-core/src/limits.rs'), 'utf8');
  const perSlide = Math.max(...[...limits.matchAll(/elements_per_slide: (\d+)/g)].map(match => Number(match[1])));
  assert.ok(perSlide > 0 && REVIEW_LIMITS.elements >= 3 * perSlide, `${REVIEW_LIMITS.elements} frames for ${perSlide} elements each`);
  const rects = (prefix, count) => Array.from({ length: count }, (_unused, index) => ({ id: `${prefix}${index}`, type: 'rect', x: index % 32 * 10, y: Math.floor(index / 32) * 10, width: 8, height: 8 }));
  const deck = { width: 1280, height: 720, design: { masters: [{ id: 'm1', elements: rects('m', perSlide) }], layouts: [{ id: 'l1', master_id: 'm1', elements: rects('l', perSlide) }] }, slides: [{ id: 's1', layout_id: 'l1', elements: rects('s', perSlide) }] };
  const { elements, truncated } = slideGeometry(deck, deck.slides[0]);
  assert.deepEqual([elements.length, truncated], [3 * perSlide, false]);
  assert.ok(elements.some(item => item.layer === 'master:m1' && item.id === `m${perSlide - 1}`), 'the last element of the master has a frame too');
});

test('review mode is off by default: no review tools, no page and no instruction', async () => {
  const { client, call } = await connect(['--tool-profile', 'full']);
  try {
    const names = (await client.listTools()).tools.map(tool => tool.name);
    for (const name of reviewTools) assert.ok(!names.includes(name), name);
    assert.doesNotMatch(client.getInstructions(), /[Rr]eview mode/);
    const found = await call('discover_tools', { query: 'review' });
    assert.ok(!found.tools.some(tool => reviewTools.includes(tool.name)));
    const refused = await client.callTool({ name: 'open_review', arguments: { deck_id: randomUUID() } }).then(result => result.isError === true, () => true);
    assert.equal(refused, true, 'open_review is not callable while review mode is off');
  } finally { await client.close(); }
  await assert.rejects(connect(['--review-mode', 'yes']), 'an unknown value stops the server at startup');
});

test('review mode puts its six tools in the initial list and adds the review step to the instructions and workflows', async () => {
  const { client } = await connect(['--review-mode', 'on']);
  try {
    const names = (await client.listTools()).tools.map(tool => tool.name);
    assert.equal(names.length, 17);
    for (const name of reviewTools) assert.ok(names.includes(name), name);
    assert.match(client.getInstructions(), /Review mode is on: after you build a deck.*open_review.*list_review_comments.*wait_for_review.*update_review_comments/s);
    const proposal = await client.readResource({ uri: 'aislide://authoring/proposal-workflow' });
    assert.match(proposal.contents[0].text, /Review the built deck with the user\. With review mode on \(--review-mode on\), call open_review/);
    const authoring = await client.readResource({ uri: 'aislide://authoring/workflow' });
    assert.match(authoring.contents[0].text, /With review mode on \(--review-mode on\), open_review gives the user a local page/);
  } finally { await client.close(); }
});

test('the review page is served to this machine only, gives data only with its token and takes changes only from itself', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck();
  try {
    assert.match(deck.opened.url, /^http:\/\/127\.0\.0\.1:\d+\/review\/[0-9a-f-]{36}#token=[A-Za-z0-9_-]{32}$/);
    assert.equal(deck.opened.saved_to, join(deck.directory, 'aislide-review', `${deck.deck_id}.json`));
    const page = await http(`${deck.page.origin}${deck.page.path}`, { headers: { Host: deck.page.host } });
    assert.equal(page.status, 200);
    assert.match(page.headers['content-type'], /^text\/html/);
    assert.match(page.headers['content-security-policy'], /default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'/);
    assert.match(page.headers['content-security-policy'], /frame-ancestors 'none'/);
    assert.equal(page.headers['x-content-type-options'], 'nosniff');
    assert.equal(page.headers['referrer-policy'], 'no-referrer');
    assert.equal(page.headers['cache-control'], 'no-store');
    assert.ok(!page.body.toString().includes(deck.page.token), 'the page itself does not carry the token');
    const script = await http(`${deck.page.origin}/review/assets/page.mjs`, { headers: { Host: deck.page.host } });
    assert.equal(script.status, 200);
    assert.match(script.headers['content-type'], /^text\/javascript/);
    // A browser runs the script only when it gets every module that the script imports as well.
    const imports = ({ body }) => [...body.toString().matchAll(/^import .* from '\.\/([^']+)';/gm)].map(match => match[1]);
    const modules = new Set(imports(script));
    assert.ok(modules.size > 0);
    for (const name of modules) {
      const module = await http(`${deck.page.origin}/review/assets/${name}`, { headers: { Host: deck.page.host } });
      assert.deepEqual([module.status, module.headers['content-type']], [200, script.headers['content-type']], name);
      for (const other of imports(module)) modules.add(other);
    }
    assert.equal((await http(`${deck.page.origin}/review/assets/other.mjs`, { headers: { Host: deck.page.host } })).status, 404);
    assert.equal((await http(`${deck.page.origin}/review/not-a-deck`, { headers: { Host: deck.page.host } })).status, 404);

    // Data needs the token of the URL.
    assert.equal((await http(`${deck.page.origin}/api/decks/${deck.deck_id}`, { headers: { Host: deck.page.host } })).status, 401);
    assert.equal((await deck.api('', { headers: { 'X-AISlide-Review-Token': 'x'.repeat(32) } })).status, 401);
    // Another name for the same address, as a rebound DNS name would send, gets nothing.
    assert.equal((await deck.api('', { headers: { Host: `localhost:${deck.page.port}` } })).status, 403);
    assert.equal((await http(`${deck.page.origin}${deck.page.path}`, { headers: { Host: 'attacker.example' } })).status, 403);
    // A request from another site does not read data even with the token.
    assert.equal((await deck.api('', { headers: { 'Sec-Fetch-Site': 'cross-site' } })).status, 403);
    assert.equal((await deck.api('')).status, 200);

    const { slides } = await deck.read('/layout');
    const comment = { slide_id: slides[0].id, text: 'Synthetic request' };
    assert.equal((await deck.post('/comments', comment, { Origin: 'http://attacker.example' })).status, 403);
    assert.equal((await deck.api('/comments', { method: 'POST', body: JSON.stringify(comment), headers: { 'Content-Type': 'application/json' } })).status, 403, 'a change without Origin is refused');
    assert.equal((await deck.post('/comments', comment, { 'Content-Type': 'text/plain' })).status, 415);
    assert.equal((await deck.post('/comments', { ...comment, text: 'x'.repeat(REVIEW_LIMITS.body_bytes) })).status, 413);
    assert.equal((await deck.api('/comments', { method: 'POST', body: '{"slide_id":', headers: { Origin: deck.page.origin, 'Content-Type': 'application/json' } })).status, 400);
    assert.equal((await deck.post('/comments', { ...comment, extra: true })).status, 400);
    assert.equal((await deck.api('', { method: 'DELETE' })).status, 405);
    assert.equal((await http(`${deck.page.origin}/api/decks/${randomUUID()}`, { headers: { Host: deck.page.host, 'X-AISlide-Review-Token': deck.page.token } })).status, 404);
    assert.equal((await deck.read('/comments')).comments.length, 0, 'nothing refused was stored');
  } finally { await deck.close(); }
});

test('comments go from the page to the assistant and back, and are saved apart from the deck', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck();
  try {
    const layout = await deck.read('/layout');
    const slide = layout.slides[1];
    const headline = slide.elements.find(item => item.id === 'headline');
    assert.ok(headline, JSON.stringify(slide.elements.map(item => item.id)));
    const point = { x: headline.x + 10.04, y: headline.y + 5 };
    const first = await deck.comment({ slide_id: slide.id, element_id: headline.id, point, text: '見出しを短くしてください' });
    // A point is kept to a tenth of a pixel.
    assert.deepEqual([first.id, first.status, first.version, first.element_layer, first.element_path, first.point], ['c1', 'open', 1, 'slide', ['headline'], { x: Math.round(point.x * 10) / 10, y: Math.round(point.y * 10) / 10 }]);
    const second = await deck.comment({ slide_id: layout.slides[0].id, text: 'Use more white space' });
    // What is not there any more is refused as a slide that changed is, so that the page reads the deck and has the user check the target.
    for (const [value, pattern, code] of [
      [{ slide_id: 'missing', text: 'x' }, /Unknown slide/, 'slide_changed'],
      [{ slide_id: slide.id, element_id: 'missing', text: 'x' }, /Unknown element/, 'slide_changed'],
      [{ slide_id: slide.id, element_id: headline.id, element_layer: 'master:missing', text: 'x' }, /Unknown element/, 'slide_changed'],
      [{ text: 'x' }, /slide_id and slide_fingerprint are required/],
      [{ slide_id: slide.id, point: { x: -1, y: 0 }, text: 'x' }, /outside/],
      [{ slide_id: slide.id, point: { x: layout.width + 1, y: 0 }, text: 'x' }, /outside/],
      [{ slide_id: slide.id, text: '   ' }, /empty/],
      [{ slide_id: slide.id, text: 'x'.repeat(REVIEW_LIMITS.text + 1) }, /exceeds/],
    ]) {
      const refused = await deck.post('/comments', { slide_fingerprint: slide.fingerprint, ...value });
      const answer = JSON.parse(refused.body);
      assert.deepEqual([refused.status, answer.code], [code ? 409 : 400, code], JSON.stringify(value));
      assert.match(answer.error, pattern);
    }

    const before = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
    const listed = await deck.call('list_review_comments', { deck_id: deck.deck_id });
    assert.deepEqual(listed.counts, { open: 2, addressed: 0, needs_user: 0, resolved: 0, total: 2 });
    const [elementComment, slideComment] = listed.comments;
    assert.equal(elementComment.target, 'element');
    assert.equal(elementComment.slide_index, 1);
    assert.deepEqual([elementComment.version, elementComment.element.layer], [1, 'slide']);
    assert.deepEqual(elementComment.element.frame, { x: headline.x, y: headline.y, width: headline.width, height: headline.height });
    assert.equal(elementComment.element.exists, true);
    assert.equal(elementComment.thread[0].text, '見出しを短くしてください');
    assert.equal(slideComment.target, 'slide');
    assert.equal(slideComment.id, second.id);
    assert.match(listed.next_action, /update_review_comments/);
    const single = await deck.call('list_review_comments', { deck_id: deck.deck_id, slide_id: slideComment.slide_id });
    assert.equal(single.comments.length, 1);
    const seen = await deck.read('/comments');
    assert.ok(seen.comments.every(comment => comment.seen_at), 'reading open comments marks them seen for the page');

    const updated = await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [
      { comment_id: 'c1', version: 1, status: 'addressed', note: '見出しを 18 字に縮めました' },
      { comment_id: 'c2', version: 1, status: 'needs_user', note: 'How much more white space?' },
    ] });
    assert.equal(updated.updated, 2);
    assert.deepEqual(updated.counts, { open: 0, addressed: 1, needs_user: 1, resolved: 0, total: 2 });
    assert.equal(updated.comments.find(comment => comment.id === 'c1').addressed_revision, before.revision);
    assert.match(await deck.refusal('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c9', version: 1, status: 'addressed', note: 'x' }] }), /Unknown comment c9/);
    assert.match(await deck.refusal('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c1', version: 1, status: 'addressed', note: 'x' }, { comment_id: 'c1', version: 1, status: 'needs_user', note: 'y' }] }), /appears twice/);
    assert.match(await deck.refusal('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c1', version: 1, status: 'resolved', note: 'x' }] }), /addressed|needs_user|Invalid/);
    assert.match(await deck.refusal('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c1', status: 'addressed', note: 'x' }] }), /version|Invalid/, 'an update names the version it answers');

    // The user answers the question, which opens the comment again with the reply, and accepts the other one.
    const reopened = await deck.post('/comments/c2', { action: 'reopen', text: 'About half again', version: 1 });
    assert.equal(JSON.parse(reopened.body).comment.status, 'open');
    assert.deepEqual(JSON.parse(reopened.body).comment.thread.map(entry => entry.author), ['user', 'assistant', 'user']);
    assert.equal((await deck.post('/comments/c1', { action: 'resolve' })).status, 200);
    assert.match(await deck.refusal('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c1', version: 1, status: 'addressed', note: 'x' }] }), /resolved/);
    const notOpen = await deck.post('/comments/c1', { action: 'edit', text: 'x', version: 1 });
    assert.deepEqual([notOpen.status, JSON.parse(notOpen.body).code], [409, 'comment_changed'], 'only an open comment can be edited');
    assert.equal((await deck.post('/comments/c2', { action: 'edit', text: 'About twice', version: 2 })).status, 200);
    // The reply made version 2 and the edit version 3: an answer to version 2 would close the new request, so it is refused and nothing
    // is recorded.
    assert.match(await deck.refusal('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c2', version: 2, status: 'addressed', note: 'Added half again' }] }), /c2 has changed since you read it \(version 2, now 3\)/);
    assert.equal((await deck.post('/comments/c2', { action: 'shout' })).status, 400);
    const unknown = await deck.post('/comments/c7', { action: 'resolve' });
    assert.deepEqual([unknown.status, JSON.parse(unknown.body).code], [404, 'comment_gone']);
    const after = await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'all' });
    assert.deepEqual(after.comments.map(comment => [comment.id, comment.status, comment.version, comment.thread.at(-1).text]), [['c1', 'resolved', 1, '見出しを 18 字に縮めました'], ['c2', 'open', 3, 'About twice']]);

    // The review tools leave the deck and its last operation as they were.
    const summary = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
    assert.equal(summary.revision, before.revision);
    assert.equal(summary.last_operation.name, before.last_operation.name);

    await until(async () => {
      try { return JSON.parse(await readFile(join(deck.directory, 'aislide-review', `${deck.deck_id}.json`), 'utf8')).comments.at(-1)?.thread.at(-1)?.text === 'About twice'; }
      catch { return false; }
    }, 'the comment file');
    const saved = JSON.parse(await readFile(join(deck.directory, 'aislide-review', `${deck.deck_id}.json`), 'utf8'));
    assert.equal(saved.format, 'aislide.review');
    assert.equal(saved.deck_id, deck.deck_id);
    assert.deepEqual(saved.comments.map(comment => comment.status), ['resolved', 'open']);
    assert.ok(!JSON.stringify(saved).includes(deck.page.token), 'the file does not hold the token');

    assert.equal((await deck.post('/comments/c1', { action: 'delete' })).status, 200);
    assert.deepEqual((await deck.read('/comments')).comments.map(comment => comment.id), ['c2']);
    assert.equal((await deck.comment({ slide_id: slide.id, text: 'Another request' })).id, 'c3', 'a deleted number is not used again');
  } finally { await deck.close(); }
});

test('the review page frames what the master draws, and a comment there names its layer', { timeout: 120000 }, async () => {
  // The dynamic design preset puts a corner shape on its master; its layouts hold placeholders only, which slides do not show.
  const deck = await reviewedDeck({ outputDirectory: false, create: session => session.call('create_presentation', { title: 'Synthetic preset deck', setup: { design_preset: 'dynamic' } }) });
  try {
    const [slide] = (await deck.read('/layout')).slides;
    assert.deepEqual(slide.elements.map(item => [item.layer, item.id, item.x, item.y, item.width, item.height]), [['master:preset-master', 'preset-corner', 1152, 0, 128, 64]]);
    const bare = await deck.post('/comments', { slide_id: slide.id, slide_fingerprint: slide.fingerprint, element_id: 'preset-corner', text: 'x' });
    assert.deepEqual([bare.status, JSON.parse(bare.body).code], [409, 'slide_changed'], 'without a layer the ID names an element of the slide itself');
    const created = await deck.comment({ slide_id: slide.id, element_id: 'preset-corner', element_layer: 'master:preset-master', text: 'Make the corner smaller' });
    assert.deepEqual([created.element_layer, created.element_path], ['master:preset-master', ['preset-corner']]);
    const [listed] = (await deck.call('list_review_comments', { deck_id: deck.deck_id })).comments;
    assert.deepEqual(listed.element, { id: 'preset-corner', layer: 'master:preset-master', path: ['preset-corner'], type: 'polygon', label: '', exists: true, frame: { x: 1152, y: 0, width: 128, height: 64 } });
  } finally { await deck.close(); }
});

test('a comment is not added to a slide that changed after the user chose its target', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const seen = await deck.read('/layout');
    const [first, second] = seen.slides;
    assert.equal(new Set(seen.slides.map(slide => slide.fingerprint)).size, seen.slides.length, 'each slide has a fingerprint of its own');
    // The assistant edits the second slide while the user writes a comment on its headline.
    const state = await deck.read();
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: state.revision, expected_hash: state.hash, operations: [{ op: 'set_rich_text', slide_id: second.id, id: 'headline', paragraphs: [{ runs: [{ text: 'Changed while the user wrote' }] }] }] });
    const now = await deck.read('/layout');
    assert.equal(now.slides[0].fingerprint, first.fingerprint, 'an edit of another slide leaves the fingerprint as it was');
    assert.notEqual(now.slides[1].fingerprint, second.fingerprint);
    const request = { slide_id: second.id, element_id: 'headline', point: { x: 100, y: 100 }, text: 'Shorten this headline' };
    const refused = await deck.post('/comments', { ...request, slide_fingerprint: second.fingerprint });
    assert.equal(refused.status, 409);
    assert.deepEqual(Object.keys(JSON.parse(refused.body)), ['error', 'code']);
    assert.equal(JSON.parse(refused.body).code, 'slide_changed');
    const bare = await deck.post('/comments', request);
    assert.equal(bare.status, 400, 'without the fingerprint the server cannot know what the user saw');
    assert.match(JSON.parse(bare.body).error, /slide_fingerprint/);
    assert.equal((await deck.read('/comments')).comments.length, 0, 'nothing refused was stored');
    // A comment on a slide that did not change goes in, and so does one whose target the user chose again on the slide as it is now.
    const kept = await deck.comment({ slide_id: first.id, slide_fingerprint: first.fingerprint, text: 'Use more white space' });
    const again = await deck.comment({ ...request, slide_fingerprint: now.slides[1].fingerprint });
    assert.deepEqual([kept.created_revision, again.created_revision], [state.revision + 1, state.revision + 1]);
    assert.match(again.element_label, /Changed while the user wrote/);
  } finally { await deck.close(); }
});

test('a slide that shows its page number has another fingerprint and label at another place, and a comment chosen before the move is refused', { timeout: 120000 }, async () => {
  // The first slide shows its page number through the slide number field of the design; the second shows none.
  const create = async session => {
    const { deck_id } = await session.call('create_presentation', { title: 'Synthetic numbered deck' });
    await session.call('update_design', { deck_id, expected_revision: 0, design: await session.call('design_defaults') });
    const { revision } = await session.call('get_document', { deck_id });
    await session.call('set_design_field', { deck_id, expected_revision: revision, field: { master_id: 'master-1', kind: 'slide_number', reference_date: '2026-09-18' } });
    const document = await session.call('get_document', { deck_id });
    document.deck.slides.push({ ...structuredClone(document.deck.slides[0]), id: 'slide-plain', title: 'Synthetic plain slide', elements: [] });
    await session.call('replace_deck', { deck_id, expected_revision: document.revision, deck: document.deck });
    return { deck_id };
  };
  const deck = await reviewedDeck({ outputDirectory: false, create });
  try {
    const before = await deck.read('/layout');
    const [numbered, plain] = before.slides;
    const image = async (layout, index) => {
      const response = await deck.api(`/pages/${index}?hash=${layout.hash}`);
      assert.equal(response.status, 200, response.body.toString());
      return response.body;
    };
    const shown = [await image(before, 0), await image(before, 1)];
    // The assistant moves the numbered slide to the end while the user writes a comment on it. The slide is the same in the document,
    // with the same cached text in its field, but its image shows another page number.
    const document = await deck.call('get_document', { deck_id: deck.deck_id });
    const numberId = document.deck.slides[0].elements.find(element => (element.format?.paragraphs ?? []).some(paragraph => paragraph.runs.some(run => run.field?.kind === 'slidenum'))).id;
    const label = layout => layout.slides.find(slide => slide.id === numbered.id).elements.find(item => item.layer === 'slide' && item.id === numberId).label;
    assert.equal(label(before), '1');
    document.deck.slides.reverse();
    await deck.call('replace_deck', { deck_id: deck.deck_id, expected_revision: document.revision, deck: document.deck });
    const after = await deck.read('/layout');
    assert.deepEqual(after.slides.map(slide => slide.id), [plain.id, numbered.id]);
    assert.ok((await image(after, 0)).equals(shown[1]), 'the slide that shows no page number looks the same at its new place');
    assert.equal(after.slides[0].fingerprint, plain.fingerprint, 'and keeps its fingerprint');
    assert.ok(!(await image(after, 1)).equals(shown[0]), 'the slide that shows its page number looks different at its new place');
    assert.notEqual(after.slides[1].fingerprint, numbered.fingerprint, 'and has another fingerprint');
    // The cached text of the field is still 1: the label is the number that the image shows.
    assert.equal(label(after), '2', 'and its page number is named by the number that it shows');
    const refused = await deck.post('/comments', { slide_id: numbered.id, slide_fingerprint: numbered.fingerprint, text: 'Make the page number larger' });
    assert.equal(refused.status, 409);
    assert.equal(JSON.parse(refused.body).code, 'slide_changed');
    // Chosen again on the slide as it is now, the comment keeps that number as what the user saw.
    const kept = await deck.comment({ slide_id: numbered.id, element_id: numberId, element_layer: 'slide', text: 'Make the page number larger' });
    assert.equal(kept.element_label, '2');
    const listed = await deck.call('list_review_comments', { deck_id: deck.deck_id });
    assert.equal(listed.comments.find(comment => comment.id === kept.id).element.label, '2');
    await deck.comment({ slide_id: plain.id, slide_fingerprint: plain.fingerprint, text: 'Add a picture here' });
  } finally { await deck.close(); }
});

test('a new title or new notes of a slide do not refuse a comment whose target was chosen before', { timeout: 120000 }, async () => {
  const create = async session => {
    const { deck_id } = await session.call('create_presentation', { title: 'Synthetic notes deck' });
    const document = await session.call('get_document', { deck_id });
    document.deck.slides[0].elements = [{ type: 'rect', id: 'box', x: 100, y: 100, width: 300, height: 200, fill: '1976D2' }];
    await session.call('replace_deck', { deck_id, expected_revision: document.revision, deck: document.deck });
    return { deck_id };
  };
  const deck = await reviewedDeck({ outputDirectory: false, create });
  try {
    const [slide] = (await deck.read('/layout')).slides;
    // The assistant writes notes, then rich ones, and renames the slide while the user writes a comment on its box.
    let state = await deck.read();
    await deck.call('update_notes', { deck_id: deck.deck_id, expected_revision: state.revision, slide_id: slide.id, notes: 'Synthetic speaker notes' });
    state = await deck.read();
    await deck.call('update_rich_notes', { deck_id: deck.deck_id, expected_revision: state.revision, slide_id: slide.id, paragraphs: [{ runs: [{ text: 'Longer synthetic speaker notes' }] }] });
    state = await deck.read();
    await deck.call('edit_slides', { deck_id: deck.deck_id, expected_revision: state.revision, operations: [{ op: 'rename', slide_id: slide.id, title: 'Synthetic new title' }] });
    const [now] = (await deck.read('/layout')).slides;
    assert.equal(now.title, 'Synthetic new title');
    assert.equal(now.fingerprint, slide.fingerprint, 'the title and the notes are not drawn on the slide');
    const comment = await deck.comment({ slide_id: slide.id, slide_fingerprint: slide.fingerprint, element_id: 'box', element_layer: 'slide', point: { x: 200, y: 200 }, text: 'Make the box smaller' });
    assert.equal(comment.created_revision, state.revision + 1);
  } finally { await deck.close(); }
});

test('a comment on a removed slide goes to no slide that is added or imported later', { timeout: 120000 }, async () => {
  const create = session => session.call('create_presentation', { title: 'Synthetic short deck' });
  const deck = await reviewedDeck({ outputDirectory: false, create });
  const { deck_id, call } = deck;
  const edit = async (...operations) => call('edit_slides', { deck_id, expected_revision: (await deck.read()).revision, operations });
  try {
    const source_deck_id = (await create(deck)).deck_id;
    const bring = async () => {
      const { revision, hash } = await call('get_deck_summary', { deck_id });
      return call('import_slides', { deck_id, expected_revision: revision, expected_hash: hash, source_deck_id, source_slide_ids: ['slide-1'], prefix: 'part' });
    };
    assert.deepEqual((await edit({ op: 'insert', title: 'First' })).added_slide_ids, ['s1']);
    assert.deepEqual((await bring()).added_slide_ids, ['part-s1']);
    for (const slide_id of ['s1', 'part-s1']) await deck.comment({ slide_id, text: 'Use more white space' });
    const removed = await edit({ op: 'remove', slide_id: 's1' }, { op: 'remove', slide_id: 'part-s1' });
    assert.equal('added_slide_ids' in removed, false);

    const refusal = await deck.refusal('edit_slides', { deck_id, expected_revision: removed.revision, operations: [{ op: 'insert', id: 's1', title: 'Second' }] });
    assert.match(refusal, /SLIDE_ID_RETIRED.*leave id out in edit_slides/);
    assert.deepEqual((await edit({ op: 'insert', title: 'Second' }, { op: 'insert', id: 'named', title: 'Third' })).added_slide_ids, ['s2'], 'the caller knows the ID that it gave');
    assert.deepEqual((await bring()).added_slide_ids, ['part-s2']);
    const { comments } = await call('list_review_comments', { deck_id });
    assert.deepEqual(comments.map(comment => [comment.slide_id, comment.slide_exists]), [['s1', false], ['part-s1', false]]);
  } finally { await deck.close(); }
});

test('the target of a comment is found while the slide shows it, however many elements the slide, its layout and its master hold', { timeout: 120000 }, async () => {
  const rects = (prefix, count) => Array.from({ length: count }, (_unused, index) => ({ type: 'rect', id: `${prefix}${index}`, x: 20 + index % 32 * 20, y: 20 + Math.floor(index / 32) * 20, width: 12, height: 12, fill: 'B0BEC5' }));
  // The layout and the master of the slide hold as many elements as the core takes; the slide holds one.
  const create = async session => {
    const { deck_id } = await session.call('create_presentation', { title: 'Synthetic crowded deck' });
    await session.call('update_design', { deck_id, expected_revision: 0, design: await session.call('design_defaults') });
    const document = await session.call('get_document', { deck_id });
    const { design, slides: [slide] } = document.deck;
    const layout = design.layouts.find(item => item.id === slide.layout_id) ?? design.layouts[0];
    const master = design.masters.find(item => item.id === layout.master_id);
    layout.elements.push(...rects('band-', 256 - layout.elements.length));
    master.elements.push(...rects('mark-', 256 - master.elements.length));
    slide.elements = [{ type: 'rect', id: 'box', x: 700, y: 400, width: 300, height: 200, fill: '1976D2' }];
    await session.call('replace_deck', { deck_id, expected_revision: document.revision, deck: document.deck });
    return { deck_id };
  };
  const deck = await reviewedDeck({ outputDirectory: false, create });
  try {
    const [slide] = (await deck.read('/layout')).slides;
    const target = slide.elements.filter(item => item.layer.startsWith('master:')).at(-1);
    assert.match(target.id, /^mark-/, 'the last element that the master shows is one of its marks');
    const comment = await deck.comment({ slide_id: slide.id, element_id: target.id, element_layer: target.layer, point: { x: target.x + 2, y: target.y + 2 }, text: 'Remove this mark' });
    // The assistant fills the slide up to what the core takes, while the master still shows the mark.
    const document = await deck.call('get_document', { deck_id: deck.deck_id });
    document.deck.slides[0].elements.push(...rects('dot-', 255));
    await deck.call('replace_deck', { deck_id: deck.deck_id, expected_revision: document.revision, deck: document.deck });
    const [full] = (await deck.read('/layout')).slides;
    assert.equal(full.truncated, false, 'every element on the slide has a frame');
    assert.ok(full.elements.some(item => item.id === target.id && item.layer === target.layer), 'the page still finds the target of the comment');
    const [listed] = (await deck.call('list_review_comments', { deck_id: deck.deck_id })).comments;
    assert.deepEqual([listed.id, listed.element.exists, listed.element.frame], [comment.id, true, { x: target.x, y: target.y, width: target.width, height: target.height }]);
  } finally { await deck.close(); }
});

test('a save of a comment that reaches the server after a newer save of it is refused, and the newer text stays', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  // A request of the page whose body stops after its first bytes until finish is called, as a request that is slow to arrive.
  const held = (path, value) => {
    const text = JSON.stringify(value);
    let release;
    const reply = new Promise((done, fail) => {
      const sent = request({ host: '127.0.0.1', port: deck.page.port, path: `/api/decks/${deck.deck_id}${path}`, method: 'POST', agent: false,
        headers: { Host: deck.page.host, Origin: deck.page.origin, 'X-AISlide-Review-Token': deck.page.token, 'Content-Type': 'application/json', 'Content-Length': Buffer.byteLength(text) } }, response => {
        const chunks = [];
        response.on('data', chunk => chunks.push(chunk));
        response.on('end', () => done({ status: response.statusCode, body: Buffer.concat(chunks) }));
      });
      sent.on('error', fail);
      sent.write(text.slice(0, 5));
      release = () => sent.end(text.slice(5));
    });
    return { finish: () => { release(); return reply; } };
  };
  try {
    const [slide] = (await deck.read('/layout')).slides;
    const comment = await deck.comment({ slide_id: slide.id, text: 'Synthetic request' });
    // Two saves of one form, both of version 1: the first is slow and reaches the server after the second, with the newer text.
    const late = held(`/comments/${comment.id}`, { action: 'edit', text: 'Edited once', version: comment.version });
    const newer = await deck.post(`/comments/${comment.id}`, { action: 'edit', text: 'Edited twice, the newest text', version: comment.version });
    assert.equal(newer.status, 200);
    const refused = await late.finish();
    assert.equal(refused.status, 409);
    assert.deepEqual(Object.keys(JSON.parse(refused.body)), ['error', 'code']);
    assert.equal(JSON.parse(refused.body).code, 'comment_changed');
    let [kept] = (await deck.read('/comments')).comments;
    assert.deepEqual([kept.thread.at(-1).text, kept.version], ['Edited twice, the newest text', 2], 'the older text does not replace the newer one');
    assert.equal((await deck.post(`/comments/${comment.id}`, { action: 'edit', text: 'Without a version' })).status, 400, 'a save names the version that it changes');
    // A reply is checked the same way; resolving and deleting change no text and take no version.
    await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: comment.id, version: 2, status: 'needs_user', note: 'Which part?' }] });
    const stale = await deck.post(`/comments/${comment.id}`, { action: 'reopen', text: 'The title', version: 1 });
    assert.deepEqual([stale.status, JSON.parse(stale.body).code], [409, 'comment_changed']);
    assert.equal((await deck.post(`/comments/${comment.id}`, { action: 'reopen', text: 'The title', version: 2 })).status, 200);
    [kept] = (await deck.read('/comments')).comments;
    assert.deepEqual([kept.status, kept.version, kept.thread.map(entry => entry.text)], ['open', 3, ['Edited twice, the newest text', 'Which part?', 'The title']]);
    assert.equal((await deck.post(`/comments/${comment.id}`, { action: 'resolve', version: 3 })).status, 400);
    assert.equal((await deck.post(`/comments/${comment.id}`, { action: 'resolve' })).status, 200);
  } finally { await deck.close(); }
});

test('a save that no longer fits what the comment has become is refused with a code that the page acts on, and fits once it is read again', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  const outcome = reply => [reply.status, JSON.parse(reply.body).code];
  try {
    const [slide] = (await deck.read('/layout')).slides;
    // The assistant answers a comment while its edit form is open. The answer makes no new version, and an edit would rewrite a request
    // that was answered: the save is refused, and the same text goes as a reply.
    const answered = await deck.comment({ slide_id: slide.id, text: 'Synthetic request A' });
    await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: answered.id, version: answered.version, status: 'addressed', note: 'Synthetic answer' }] });
    assert.deepEqual(outcome(await deck.post(`/comments/${answered.id}`, { action: 'edit', text: 'Edited while answered', version: answered.version })), [409, 'comment_changed']);
    const replied = JSON.parse((await deck.post(`/comments/${answered.id}`, { action: 'reopen', text: 'Edited while answered', version: answered.version })).body).comment;
    assert.deepEqual([replied.status, replied.version, replied.thread.map(entry => entry.text)], ['open', 2, ['Synthetic request A', 'Synthetic answer', 'Edited while answered']]);
    // Another tab resolves a comment while its edit form is open; resolving it again is refused the same way.
    const resolved = await deck.comment({ slide_id: slide.id, text: 'Synthetic request B' });
    assert.equal((await deck.post(`/comments/${resolved.id}`, { action: 'resolve' })).status, 200);
    assert.deepEqual(outcome(await deck.post(`/comments/${resolved.id}`, { action: 'edit', text: 'Edited while resolved', version: resolved.version })), [409, 'comment_changed']);
    assert.deepEqual(outcome(await deck.post(`/comments/${resolved.id}`, { action: 'resolve' })), [409, 'comment_changed']);
    assert.equal((await deck.post(`/comments/${resolved.id}`, { action: 'reopen', text: 'Edited while resolved', version: resolved.version })).status, 200);
    // Another tab answers a question first. The reply of this tab names an old version; read again, the comment is open, so a reply does
    // not fit either, and the text goes as an edit of the request, which replaces the reply of the other tab.
    const asked = await deck.comment({ slide_id: slide.id, text: 'Synthetic request C' });
    await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: asked.id, version: asked.version, status: 'needs_user', note: 'Which part?' }] });
    assert.equal((await deck.post(`/comments/${asked.id}`, { action: 'reopen', text: 'Reply from the other tab', version: asked.version })).status, 200);
    assert.deepEqual(outcome(await deck.post(`/comments/${asked.id}`, { action: 'reopen', text: 'Reply from this tab', version: asked.version })), [409, 'comment_changed']);
    const reread = (await deck.read('/comments')).comments.find(comment => comment.id === asked.id);
    assert.deepEqual([reread.status, reread.version], ['open', 2]);
    assert.deepEqual(outcome(await deck.post(`/comments/${asked.id}`, { action: 'reopen', text: 'Reply from this tab', version: reread.version })), [409, 'comment_changed']);
    const edited = JSON.parse((await deck.post(`/comments/${asked.id}`, { action: 'edit', text: 'Reply from this tab', version: reread.version })).body).comment;
    assert.deepEqual([edited.status, edited.version, edited.thread.map(entry => entry.text)], ['open', 3, ['Synthetic request C', 'Which part?', 'Reply from this tab']]);
    // Another tab deletes a comment: every action on it is refused with the code comment_gone.
    const deleted = await deck.comment({ slide_id: slide.id, text: 'Synthetic request D' });
    assert.equal((await deck.post(`/comments/${deleted.id}`, { action: 'delete' })).status, 200);
    for (const body of [{ action: 'edit', text: 'Edited while deleted', version: 1 }, { action: 'reopen', version: 1 }, { action: 'resolve' }, { action: 'delete' }]) {
      assert.deepEqual(outcome(await deck.post(`/comments/${deleted.id}`, body)), [404, 'comment_gone'], body.action);
    }
  } finally { await deck.close(); }
});

test('a change from the page answers with the version of the list that holds it, which a read of the list after a later change passes', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  const listVersion = async () => (await deck.read('/comments')).version;
  // The version in the answer to a change is the one that a read of the list right after it returns, newer than any read before it.
  const change = async (path, body, status = 200) => {
    const before = await listVersion();
    const reply = await deck.post(path, body);
    assert.equal(reply.status, status, path);
    const answer = JSON.parse(reply.body);
    assert.ok(answer.version > before, `${path} ${body.action ?? ''}: ${answer.version} > ${before}`);
    assert.equal(answer.version, await listVersion(), `${path} ${body.action ?? ''}`);
    return answer;
  };
  try {
    const [slide] = (await deck.read('/layout')).slides;
    const { comment: created } = await change('/comments', { slide_id: slide.id, slide_fingerprint: slide.fingerprint, text: 'Synthetic request' }, 201);
    const { comment: edited, version: savedIn } = await change(`/comments/${created.id}`, { action: 'edit', text: 'Synthetic request, edited', version: created.version });
    await change('/submit', {});
    // The assistant answers after the edit was stored. A page that has read the list since holds the answer, in a version newer than the
    // one that the edit answered with, so the comment as edited, whose answer may reach the page after that read, does not undo it.
    await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: created.id, version: edited.version, status: 'addressed', note: 'Synthetic answer' }] });
    const listed = await deck.read('/comments');
    assert.ok(listed.version > savedIn);
    assert.deepEqual(listed.comments.map(comment => [comment.status, comment.thread.map(entry => entry.text)]), [['addressed', ['Synthetic request, edited', 'Synthetic answer']]]);
    await change(`/comments/${created.id}`, { action: 'reopen', text: 'Synthetic reply', version: edited.version });
    await change(`/comments/${created.id}`, { action: 'resolve' });
    await change(`/comments/${created.id}`, { action: 'delete' });
  } finally { await deck.close(); }
});

test('a commented element is read where it is now: a group made since names it, and a removed one keeps the path it had', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const [slide] = (await deck.read('/layout')).slides;
    const ids = ['section', 'headline'];
    for (const id of ids) assert.ok(slide.elements.some(item => item.id === id && item.layer === 'slide' && item.depth === 0), id);
    const created = await deck.comment({ slide_id: slide.id, element_id: 'headline', text: 'Synthetic request' });
    assert.deepEqual(created.element_path, ['headline']);
    const read = async () => (await deck.call('list_review_comments', { deck_id: deck.deck_id })).comments[0].element;
    let state = await deck.read('');
    await deck.call('edit_selection', { deck_id: deck.deck_id, expected_revision: state.revision, slide_id: slide.id, operation: { op: 'group', ids, group_id: 'review-group' } });
    const grouped = await read();
    assert.deepEqual([grouped.path, grouped.exists, grouped.label], [['review-group', 'headline'], true, created.element_label]);
    assert.ok(grouped.frame);
    state = await deck.read('');
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: state.revision, expected_hash: state.hash, operations: [{ op: 'remove_elements', slide_id: slide.id, ids: ['review-group'] }] });
    const removed = await read();
    assert.deepEqual([removed.path, removed.exists, removed.frame], [['headline'], false, null]);
  } finally { await deck.close(); }
});

test('a comment on a node of a diagram stays on that node when apply_graph and update_graph draw the diagram again', { timeout: 120000 }, async () => {
  const node = (id, label, x) => ({ id, label, x, y: 160, width: 200, height: 80 });
  const spec = { version: 1, title: 'Search', show_title: false, nodes: [node('docs', 'Documents', 40), node('index', 'Index', 400)], edges: [{ id: 'feed', source: 'docs', target: 'index', source_port: 'right', target_port: 'left' }] };
  const deck = await reviewedDeck({ outputDirectory: false, create: async session => {
    const { deck_id } = await session.call('create_presentation', { title: 'Synthetic diagram deck' });
    await session.call('add_graph', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'flow', spec });
    return { deck_id };
  } });
  try {
    const element_id = 'flow.graph-n-index';
    const created = await deck.comment({ slide_id: 'slide-1', element_id, text: 'Synthetic request' });
    assert.deepEqual(created.element_path, ['flow', element_id]);
    const read = async () => (await deck.call('list_review_comments', { deck_id: deck.deck_id })).comments[0].element;
    const before = await read();
    const change = async (tool, input) => deck.call(tool, { deck_id: deck.deck_id, expected_revision: (await deck.read('')).revision, slide_id: 'slide-1', id: 'flow', ...input });
    await change('apply_graph', { operations: [{ op: 'put_node', node: node('index', 'Search index', 440) }, { op: 'put_node', node: node('people', 'People', 800) }] });
    const moved = await read();
    assert.deepEqual([moved.path, moved.exists], [['flow', element_id], true]);
    assert.ok(moved.frame.x > before.frame.x, `${JSON.stringify(before.frame)} -> ${JSON.stringify(moved.frame)}`);
    await change('update_graph', { spec: { ...spec, nodes: [spec.nodes[0]], edges: [] } });
    assert.equal((await read()).exists, false);
  } finally { await deck.close(); }
});

// Sections of a synthetic report, and the deck that compile_report makes of some of them behind a cover, with its review page open. Each slide
// has the ID of its section, and its elements are s2-title or s2-i3.card. Once rebuild has made slides anew from changed sections, the slides and
// what shows an item have the same IDs. What stands in a diagram without items has other ones as soon as one word of it is another.
const statement = (title, text) => ({ title, layout: 'statement', body: [text] });
const cards = (title, ...items) => ({ title, layout: 'columns', items: items.map(([label, detail]) => ({ label, detail })) });
const steps = (title, ...labels) => ({ title, layout: 'process', items: labels.map(label => ({ label })) });
const cycle = (title, ...labels) => ({ title, layout: 'diagram', part: { preset: 'cycle/balanced', data: { kind: 'items', items: labels.map(label => ({ label })) } } });
const costs = statement('Costs', 'Licenses are paid for each user.');
const background = statement('Background', 'The old tool ends in June.');
const training = statement('Training', 'Two short lessons show the new form.');
const [north, south, east, west] = [['North', 'Opens in May with twelve desks'], ['South', 'Moves to a quieter street'], ['East', 'Gets a second meeting room'], ['West', 'Closes at the end of the year']];
const outline = sections => ({ title: 'Synthetic plan', subtitle: 'Synthetic example', period: 'January 2027', source: 'Synthetic example', sections: [{ title: 'Synthetic plan', layout: 'cover' }, ...sections] });
// The deck with these sections, as an assistant sends them that goes on with the report of the deck: a section or an item with the same title or
// label keeps its ID, and what is not there any more is named.
async function changeReport(call, deck_id, sections) {
  const { revision, report: before } = await call('get_document', { deck_id, binary: 'omit' });
  const kept = new Set();
  const named = (entries, old, name) => entries.map(entry => {
    const id = entry.id ?? old.find(own => own[name] === entry[name] && !kept.has(own.id))?.id;
    if (id) kept.add(id);
    return id ? { ...entry, id } : entry;
  });
  const report = outline(sections);
  report.sections = named(report.sections, before.sections, 'title').map(section => (section.items
    ? { ...section, items: named(section.items, before.sections.find(({ id }) => id === section.id)?.items ?? [], 'label') } : section));
  const remove = before.sections.flatMap(section => [section, ...(section.items ?? [])]).map(({ id }) => id).filter(id => !kept.has(id));
  return call('compile_report', { deck_id, expected_revision: revision, report, remove });
}
async function outlinedDeck(sections, options) {
  const deck = await reviewedDeck({ outputDirectory: false, create: session => session.call('compile_report', { report: outline(sections), design_preset: 'trust' }), ...options });
  const { deck_id, call } = deck;
  const summary = () => call('get_deck_summary', { deck_id });
  const listed = async filter => (await call('list_review_comments', { deck_id, status: 'all', ...filter })).comments;
  return {
    ...deck, listed,
    rebuild: (...changed) => changeReport(call, deck_id, changed),
    edit: async (...operations) => { const { revision, hash } = await summary(); return call('apply_operations', { deck_id, expected_revision: revision, expected_hash: hash, operations }); },
    undo: () => call('undo', { deck_id }),
    redo: () => call('redo', { deck_id }),
    // Where the comments are now, told by what stands there: the title of the slide and the text of the element, null where there is none.
    // The assistant and the page get the same places, but for the page what is gone is "".
    async places() {
      const { slides } = await deck.read('/layout');
      const [comments, { comments: held }] = [await listed(), await deck.read('/comments')];
      for (const { id } of slides) {
        assert.deepEqual((await listed({ slide_id: id })).map(comment => comment.id), comments.filter(comment => comment.slide_id === id).map(comment => comment.id), `the comments of ${id}`);
      }
      return comments.map((comment, index) => {
        const { slide_id, element } = comment;
        const slide = slides.find(({ id }) => id === slide_id);
        const item = element && slide?.elements.find(({ id, layer }) => id === element.id && layer === element.layer);
        const path = [];
        for (let part = item; part; part = slide.elements.find(({ id, layer }) => id === part.parent_id && layer === part.layer)) path.unshift(part.id);
        const exists = comment.target === 'deck' ? null : Boolean(slide);
        assert.deepEqual([comment.slide_index, comment.slide_exists, element?.exists], [slide?.index ?? null, exists, element && Boolean(item)], comment.id);
        assert.deepEqual([held[index].slide_id || null, held[index].element_id || null], [slide_id, element?.id ?? null], comment.id);
        if (slide) assert.equal(comment.slide_title, slide.title);
        if (item) assert.deepEqual([element.path, held[index].element_path, element.frame], [path, path, { x: item.x, y: item.y, width: item.width, height: item.height }], comment.id);
        return [slide?.title ?? null, item?.label ?? null];
      });
    },
  };
}
const labelled = (slide, words) => slide.elements.find(({ label }) => label.startsWith(words));

test('comments stay on what they are about when a changed report makes the slides anew, and when that is undone and redone', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([costs, cards('Offices', north, south, east), cycle('Requests', 'Ask', 'Check', 'Answer'), training]);
  try {
    const [, first, offices, requests, lessons] = (await deck.read('/layout')).slides;
    const rule = first.elements.find(({ layer }) => layer.startsWith('layout:'));
    for (const target of [
      { slide_id: first.id }, { slide_id: offices.id, element_id: labelled(offices, 'South').id }, { slide_id: requests.id, element_id: labelled(requests, 'Check').id },
      { slide_id: lessons.id, point: { x: 1000, y: 600 } }, { target: 'deck' }, { slide_id: first.id, element_id: rule.id, element_layer: rule.layer },
    ]) await deck.comment({ ...target, text: 'Synthetic request' });
    const before = [['Costs', null], ['Offices', 'South Moves to a quieter street'], ['Requests', 'Check'], ['Training', null], [null, null], ['Costs', '']];
    assert.deepEqual(await deck.places(), before);
    // The assistant answers with the versions that it read before it changed the report: what changes a place is no new request.
    const versions = new Map((await deck.listed()).map(({ id, version }) => [id, version]));
    const answer = (...ids) => deck.call('update_review_comments', { deck_id: deck.deck_id, updates: ids.map(id => ({ comment_id: id, version: versions.get(id), status: 'addressed', note: 'Synthetic answer' })) });
    const slideIds = async () => (await deck.read('/comments')).comments.map(({ slide_id }) => slide_id);
    const ids = ['s2', 's3', 's7', 's8', null, 's2'];
    assert.deepEqual(await slideIds(), ids);

    // Every slide moves, the cards of one and the boxes of another change their order, and the card with the comment gets other words, as the
    // comment may have asked. Nothing tells the boxes of the other diagram from those of this one, so the comment is on the whole of it.
    await deck.rebuild(background, cycle('Requests', 'Check', 'Ask', 'Answer'), training, costs, cards('Offices', west, east, north, ['South', 'Moves in June']));
    const after = [['Costs', null], ['Offices', 'South Moves in June'], ['Requests', ''], ['Training', null], [null, null], ['Costs', '']];
    assert.deepEqual(await deck.places(), after);
    assert.deepEqual(await slideIds(), ids);
    assert.equal((await deck.listed())[1].element.label, 'South Moves to a quieter street', 'the label is what the user saw');
    await answer('c1', 'c2');
    await deck.undo();
    assert.deepEqual(await deck.places(), before);
    assert.deepEqual(await slideIds(), ids);
    await answer('c3', 'c4');
    await deck.redo();
    assert.deepEqual(await deck.places(), after);
    await answer('c5', 'c6');
    assert.deepEqual((await deck.listed()).map(({ status, version }) => [status, version]), Array(6).fill(['addressed', 1]));
  } finally { await deck.close(); }
});

test('a comment on what a changed report leaves out names nothing in its place, and an undo brings back what it is on', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([costs, steps('Requests', 'Ask', 'Check', 'Answer', 'File'), training, cycle('Approvals', 'Ask', 'Check', 'Approve', 'Answer')], { outputDirectory: true });
  // What the assistant reads about a comment whose slide or element is gone. The title, the label and the point stay as the user saw them.
  const elementGone = comment => ({ ...comment, ...(comment.element ? { element: { ...comment.element, id: null, path: [], exists: false, frame: null } } : {}) });
  const slideGone = comment => ({ ...elementGone(comment), slide_id: null, slide_index: null, slide_exists: false });
  const named = ({ comments }) => comments.map(({ slide_id, slide_title, element_id, element_path }) => [slide_id, slide_title, element_id, element_path]);
  const held = async () => named(await deck.read('/comments'));
  try {
    const [, first, requests, , approvals] = (await deck.read('/layout')).slides;
    const [text, step] = [labelled(first, 'Licenses'), labelled(requests, 'Check')];
    await deck.comment({ slide_id: first.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: first.id, element_id: text.id, point: { x: text.x + 10, y: text.y + 20 }, text: 'Synthetic request' });
    await deck.comment({ slide_id: first.id, point: { x: 1000, y: 600 }, text: 'Synthetic request' });
    await deck.comment({ slide_id: requests.id, element_id: step.id, point: { x: step.x + 10, y: step.y + 20 }, text: 'Synthetic request' });
    // A box of a diagram stands in the group that the diagram is.
    await deck.comment({ slide_id: approvals.id, element_id: labelled(approvals, 'Check').id, text: 'Synthetic request' });
    const before = await deck.listed();
    assert.deepEqual(before.map(({ target }) => target), ['slide', 'element', 'point', 'element', 'element']);
    assert.equal(before[4].element.path.length, 2);

    // The slide about the costs, the step Check and the box Check are left out. Nothing else has the ID of the slide or of the step. The boxes have
    // no IDs that a report gives, so the comment on one of them is on the diagram.
    await deck.rebuild(training, steps('Requests', 'Ask', 'Answer', 'File'), background, cycle('Approvals', 'Ask', 'Approve', 'Answer'));
    const { slides } = await deck.read('/layout');
    assert.ok(!slides.some(({ id }) => id === first.id));
    assert.ok(slides[2].id === requests.id && !slides[2].elements.some(({ id }) => id === step.id));
    const { id: diagram, x, y, width, height } = slides[4].elements.find(({ type, layer }) => type === 'group' && layer === 'slide');
    const onDiagram = { ...before[4], element: { ...before[4].element, id: diagram, path: [diagram], frame: { x, y, width, height } } };
    const without = [...before.slice(0, 3).map(slideGone), elementGone(before[3]), onDiagram];
    assert.deepEqual(await deck.listed(), without);
    assert.deepEqual(without[1].element, { id: null, layer: 'slide', path: [], type: 'text', label: 'Licenses are paid for each user.', exists: false, frame: null });
    assert.deepEqual(await deck.places(), [[null, null], [null, null], [null, null], ['Requests', null], ['Approvals', '']]);
    // null stands for a comment on the whole deck and for one on no element, so that the page can tell what is gone.
    const heldWithout = [['', 'Costs', null, []], ['', 'Costs', '', []], ['', 'Costs', null, []], ['s3', 'Requests', '', []], ['s9', 'Approvals', diagram, [diagram]]];
    assert.deepEqual(await held(), heldWithout);
    const saved = () => readFile(join(deck.directory, 'aislide-review', `${deck.deck_id}.json`), 'utf8').then(text => named(JSON.parse(text)), () => undefined);
    await until(async () => isDeepStrictEqual(await saved(), heldWithout), 'the comment file');
    // The assistant can still ask about one of them, and the user can still answer.
    await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c1', version: 1, status: 'needs_user', note: 'The slide is gone. Shall it come back?' }] });
    assert.equal((await deck.post('/comments/c1', { action: 'reopen', text: 'Yes, please', version: 1 })).status, 200);

    // What the changed report has for the first time is gone in its turn with an undo, and there again with a redo.
    const fresh = (await deck.read('/layout')).slides[3];
    await deck.comment({ slide_id: fresh.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: fresh.id, element_id: labelled(fresh, 'The old tool').id, text: 'Synthetic request' });
    const now = await deck.listed();
    assert.deepEqual(now.slice(1, 5), without.slice(1));
    assert.deepEqual((await deck.places()).slice(5), [['Background', null], ['Background', 'The old tool ends in June.']]);
    await deck.undo();
    const [asked, ...others] = await deck.listed();
    assert.deepEqual([asked.slide_id, asked.slide_index, asked.slide_exists, asked.version, asked.thread.length], [first.id, 1, true, 2, 3]);
    assert.deepEqual(others, [...before.slice(1), ...now.slice(5).map(slideGone)]);
    assert.deepEqual((await held()).slice(5), [['', 'Background', null, []], ['', 'Background', '', []]]);
    await deck.redo();
    assert.deepEqual(await deck.listed(), now);
  } finally { await deck.close(); }
});

test('a review opened after a rebuild follows its comments back over it, and what is drawn by hand between two rebuilds keeps its comment over the next', { timeout: 120000 }, async () => {
  const offices = cards('Offices', north, south);
  const deck = await outlinedDeck([], { create: async session => {
    const { deck_id } = await session.call('compile_report', { report: outline([costs, offices]), design_preset: 'trust' });
    await changeReport(session.call, deck_id, [background, costs, offices]);
    return { deck_id };
  } });
  try {
    const [, added, paid, sites] = (await deck.read('/layout')).slides;
    await deck.comment({ slide_id: added.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: paid.id, element_id: labelled(paid, 'Licenses').id, text: 'Synthetic request' });
    const [drawn, moved] = [{ x: 900, y: 520, width: 200, height: 100 }, { x: 80, y: 540, width: 300, height: 60 }];
    await deck.edit({ op: 'add_elements', slide_id: sites.id, elements: [{ type: 'rect', id: 'by-hand', ...drawn, fill: '1976D2' }] });
    await deck.edit({ op: 'set_frame', slide_id: sites.id, id: 'by-hand', frame: moved });
    await deck.comment({ slide_id: sites.id, element_id: 'by-hand', text: 'Synthetic request' });
    // The slide keeps the box, and the comment on it, and so it does with one more card.
    await deck.rebuild(background, training, costs, offices);
    assert.deepEqual((await deck.places())[2], ['Offices', '']);
    await deck.undo();
    await deck.rebuild(training, background, costs, cards('Offices', north, south, east));

    // Where the comments are after so many steps back, and what the third one says about the box, which no report has but every rebuild leaves where it is. An undo of the
    // drawing leaves the ID of the box, for the slides are of the same rebuild still. Beyond that, the ID can belong to another element.
    const [onAdded, onPaid] = [['Background', null], ['Costs', 'Licenses are paid for each user.']];
    const nothing = { id: null, path: [], exists: false, frame: null };
    const box = frame => ({ id: 'by-hand', path: ['by-hand'], exists: Boolean(frame), frame });
    const told = [
      [[onAdded, onPaid, ['Offices', '']], box(moved)],
      [[onAdded, onPaid, ['Offices', '']], box(moved)],
      [[onAdded, onPaid, ['Offices', '']], box(drawn)],
      [[onAdded, onPaid, ['Offices', null]], box(null)],
      [[[null, null], onPaid, ['Offices', null]], nothing],
    ];
    const read = async () => {
      const { id, path, exists, frame } = (await deck.listed())[2].element;
      return [await deck.places(), { id, path, exists, frame }];
    };
    for (const [back, expected] of told.entries()) {
      if (back) await deck.undo();
      assert.deepEqual(await read(), expected, `${back} steps back`);
    }
    for (let back = 3; back >= 0; back -= 1) {
      await deck.redo();
      assert.deepEqual(await read(), told[back], `redone up to ${back} steps back`);
    }
  } finally { await deck.close(); }
});

test('when a changed report gives slides that the deck had before, a comment is where it was on them, or where the core tells now', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([costs, cards('Offices', north, south, east)]);
  try {
    const hash = async () => (await deck.call('get_deck_summary', { deck_id: deck.deck_id })).hash;
    const first = await hash();
    const { id: slide_id, elements } = (await deck.read('/layout')).slides[2];
    const card = labelled({ elements }, 'North').id;
    await deck.comment({ slide_id, element_id: card, text: 'Synthetic request' });
    const onNorth = ['Offices', 'North Opens in May with twelve desks'];
    assert.deepEqual(await deck.places(), [onNorth]);

    // Somebody takes the card away by hand. Other words of the report for another card do not bring it back, and neither does the first report.
    await deck.edit({ op: 'remove_elements', slide_id, ids: [card] });
    assert.deepEqual(await deck.places(), [['Offices', null]]);
    await deck.rebuild(costs, cards('Offices', north, south, ['East', 'Gets a third meeting room']));
    await deck.rebuild(costs, cards('Offices', north, south, east));
    assert.notEqual(await hash(), first);
    assert.deepEqual(await deck.places(), [['Offices', null]]);
    for (const _ of [1, 2]) await deck.undo();
    assert.deepEqual(await deck.places(), [['Offices', null]]);
    await deck.undo();
    assert.deepEqual([await hash(), await deck.places()], [first, [onNorth]]);

    // Somebody writes the words of another office over the card, and a report has that office and leaves out the one of the card. The comment is
    // not on the other office, for this has a card of its own. Once both are undone, it is on the first office again, and so it is with another one.
    const others = cards('Offices', south, east, west, ['Upstairs', 'Has room for two more teams']);
    const without = [costs, others];
    await deck.edit({ op: 'set_rich_text', slide_id, id: card, paragraphs: west.map(text => ({ runs: [{ text }] })) });
    await deck.rebuild(...without);
    assert.deepEqual(await deck.places(), [['Offices', null]]);
    await deck.undo();
    await deck.undo();
    await deck.comment({ slide_id, element_id: card, text: 'Synthetic request' });
    assert.deepEqual([await hash(), await deck.places()], [first, [onNorth, onNorth]]);
    // The two offices that are new get other IDs this time, so the content is not the one from before the undo.
    await deck.rebuild(...without);
    assert.deepEqual(await deck.places(), [['Offices', null], ['Offices', null]]);

    // From another report, this one takes the comments along that were made meanwhile.
    await deck.undo();
    await deck.rebuild(training, costs, others);
    const [, lessons, , offices] = (await deck.read('/layout')).slides;
    await deck.comment({ slide_id: lessons.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: offices.id, element_id: labelled(offices, 'West').id, text: 'Synthetic request' });
    await deck.rebuild(...without);
    assert.deepEqual(await deck.places(), [['Offices', null], ['Offices', null], [null, null], ['Offices', 'West Closes at the end of the year']]);
  } finally { await deck.close(); }
});

test('a comment goes with the section that has the ID, whatever it says by then, and a changed section brings back what somebody took away', { timeout: 120000 }, async () => {
  const licenses = 'Each user pays a monthly price for the editor.';
  const support = 'A partner answers calls from museums on weekdays and trains two colleagues in the spring.';
  const say = (title, ...body) => ({ title, layout: 'statement', body });
  // The assistant that makes the deck has given this section a name of its own.
  const spent = (title, ...body) => ({ ...say(title, ...body), id: 'money' });
  const offices = cards('Offices', north, south, east);
  const [first, both, apart] = [[spent('Costs', licenses), offices], [spent('Costs', licenses, support), offices], [say('Licenses', licenses), spent('Support', support), offices]];
  const deck = await outlinedDeck(first);
  try {
    const [, money, places] = (await deck.read('/layout')).slides;
    await deck.comment({ slide_id: money.id, text: 'Synthetic request' });
    // Another text comes to the slide, and then each of the two has a slide of its own. The words of the user are on the new one.
    await deck.rebuild(...both);
    await deck.rebuild(...apart);
    assert.deepEqual(await deck.places(), [['Support', null]]);
    await deck.rebuild(...first);
    assert.deepEqual(await deck.places(), [['Costs', null]]);
    await deck.rebuild(...apart);
    assert.deepEqual(await deck.places(), [['Support', null]]);
    for (const [step, title] of [['undo', 'Costs'], ['undo', 'Support'], ['undo', 'Costs'], ['redo', 'Support'], ['redo', 'Costs'], ['redo', 'Support']]) {
      await deck[step]();
      assert.deepEqual(await deck.places(), [[title, null]], step);
    }

    // Somebody has edited the deck since the comment on a card, and later takes this card away. A report that says something else about it brings it back.
    while ((await deck.read('/layout')).slides.length > 3) await deck.undo();
    await deck.comment({ slide_id: places.id, element_id: labelled(places, 'North').id, text: 'Synthetic request' });
    await deck.edit({ op: 'update_notes', slide_id: money.id, notes: 'Synthetic note' });
    await deck.rebuild(...apart);
    const [, , , moved] = (await deck.read('/layout')).slides;
    const onNorth = ['Offices', 'North Opens in May with twelve desks'];
    assert.deepEqual((await deck.places())[1], onNorth);
    await deck.edit({ op: 'remove_elements', slide_id: moved.id, ids: [labelled(moved, 'North').id] });
    assert.deepEqual((await deck.places())[1], ['Offices', null]);
    await deck.rebuild(...apart.slice(0, 2), cards('Offices', ['North', 'Opens in June with twelve desks'], south, east));
    assert.deepEqual((await deck.places())[1], ['Offices', 'North Opens in June with twelve desks']);
    await deck.undo();
    await deck.undo();
    assert.deepEqual((await deck.places())[1], onNorth);
  } finally { await deck.close(); }
});

// The deck in a session that was recovered: as the server gives its history, or without the names in it, as a server without the review mode does,
// for which nobody asks for them.
const recovered = async (session, deck_id, { names = true } = {}) => {
  const envelope = await session.call('get_session_recovery', { deck_id });
  const receipts = [...envelope.past, ...envelope.future].filter(({ remade }) => remade);
  assert.ok(receipts.length && receipts.every(({ remade }) => Object.keys(remade.names).length), 'the history tells of the slides that were made anew');
  if (!names) for (const { remade } of receipts) delete remade.names;
  return session.call('recover_session', { recovery_json: JSON.stringify(envelope) });
};

test('an undo over a rebuild from before a session was recovered takes the comments with it, or leaves them on nothing without its names', { timeout: 240000 }, async () => {
  for (const names of [true, false]) {
    const deck = await outlinedDeck([], { create: async session => {
      const { deck_id } = await session.call('compile_report', { report: outline([costs, background, training]), design_preset: 'trust' });
      await changeReport(session.call, deck_id, [background, training, costs]);
      return recovered(session, deck_id, { names });
    } });
    try {
      const [, added, , paid] = (await deck.read('/layout')).slides;
      await deck.comment({ slide_id: added.id, text: 'Synthetic request' });
      await deck.comment({ slide_id: paid.id, element_id: labelled(paid, 'Licenses').id, text: 'Synthetic request' });
      const before = [['Background', null], ['Costs', 'Licenses are paid for each user.']];
      // An edit by hand and its undo leave the names as they are.
      await deck.edit({ op: 'set_frame', slide_id: added.id, id: labelled(added, 'The old tool').id, frame: { x: 100, y: 300, width: 600, height: 80 } });
      await deck.undo();
      assert.deepEqual(await deck.places(), before);
      await deck.undo();
      assert.deepEqual((await deck.read('/layout')).slides.map(({ id, title }) => [id, title]), [['s1', 'Synthetic plan'], ['s2', 'Costs'], ['s3', 'Background'], ['s4', 'Training']]);
      assert.deepEqual(await deck.places(), names ? before : [[null, null], [null, null]]);
      await deck.redo();
      assert.deepEqual(await deck.places(), before);
    } finally { await deck.close(); }
  }
});

// The same offices with other words for the first two.
const later = cards('Offices', [north[0], 'Opens in June with twelve desks'], [south[0], 'Moves to a wider street'], east);

test('a changed section replaces what was edited by hand on its cards, and an undo in a recovered session finds the comments as in the one before', { timeout: 240000 }, async () => {
  const offices = cards('Offices', north, south, east);
  for (const [what, recover] of [['the same session', null], ['a recovered session', { names: true }], ['a recovered session without the names', { names: false }]]) {
    const deck = await outlinedDeck([], { create: async session => {
      const made = await session.call('compile_report', { report: outline([costs, offices, training]), design_preset: 'trust' });
      const { deck_id } = made;
      const { deck: { slides } } = await session.call('get_document', { deck_id });
      const at = slides.findIndex(({ title }) => title === 'Offices');
      // Somebody lets two cards change their words, and each of them keeps its ID.
      const [first, second] = ['Opens in May', 'Moves to a quieter'].map(words => slides[at].elements.findIndex(({ text }) => text?.includes(words)));
      const says = (index, { text, format }) => ({ op: 'replace', path: `/deck/slides/${at}/elements/${index}`, value: { ...slides[at].elements[index], text, format } });
      const { revision } = await session.call('get_deck_summary', { deck_id });
      await session.call('apply_transaction', { deck_id, expected_revision: revision, operations: [says(first, slides[at].elements[second]), says(second, slides[at].elements[first])] });
      await changeReport(session.call, deck_id, [costs, later, training]);
      return recover ? recovered(session, deck_id, recover) : made;
    } });
    try {
      const [, paid, places] = (await deck.read('/layout')).slides;
      const [card, other] = [labelled(places, 'South'), labelled(places, 'East')];
      for (const { id } of [card, other]) await deck.comment({ slide_id: places.id, element_id: id, text: 'Synthetic request' });
      await deck.comment({ slide_id: paid.id, element_id: labelled(paid, 'Licenses').id, text: 'Synthetic request' });
      const before = [['Offices', card.label], ['Offices', other.label], ['Costs', 'Licenses are paid for each user.']];
      assert.deepEqual(await deck.places(), before, what);
      await deck.undo();
      const [, , edited] = (await deck.read('/layout')).slides;
      const { label } = edited.elements.find(({ id }) => id === card.id);
      assert.ok(label.startsWith('North'), 'the card has the words that somebody has given to it');
      assert.deepEqual(await deck.places(), recover?.names === false ? [[null, null], [null, null], before[2]] : [['Offices', label], ...before.slice(1)], what);
      await deck.redo();
      assert.deepEqual(await deck.places(), before, what);
    } finally { await deck.close(); }
  }
});

test('an undo over a rebuild from before a session was recovered does not take the comment on a photo to the one that stood there before', { timeout: 120000 }, async () => {
  const folder = await mkdtemp(join(tmpdir(), 'aislide-review-photos-'));
  try {
    for (const name of ['old', 'new']) await writeFile(join(folder, `${name}.png`), pngImage(160, 90, true));
    const deck = await outlinedDeck([], { args: ['--asset-dir', folder], create: async session => {
      const form = async name => ({ title: 'The form', layout: 'image', image: { asset_id: (await session.call('register_asset', { path: `${name}.png` })).asset_id, alt: 'The first page of the form' }, body: ['It has four fields.'] });
      const { deck_id } = await session.call('compile_report', { report: outline([costs, await form('old')]), design_preset: 'trust' });
      await changeReport(session.call, deck_id, [costs, await form('new')]);
      return recovered(session, deck_id, { names: false });
    } });
    try {
      const [, paid, form] = (await deck.read('/layout')).slides;
      const photo = form.elements.find(({ type }) => type === 'picture');
      await deck.comment({ slide_id: form.id, element_id: photo.id, text: 'Synthetic request' });
      await deck.comment({ slide_id: paid.id, element_id: labelled(paid, 'Licenses').id, text: 'Synthetic request' });
      const [onPhoto, onPaid] = [['The form', photo.label], ['Costs', 'Licenses are paid for each user.']];
      assert.deepEqual(await deck.places(), [onPhoto, onPaid]);
      // Without the photo on the slide the report holds it itself, and with it the report names it. It is the same one.
      await deck.edit({ op: 'remove_elements', slide_id: form.id, ids: [photo.id] });
      assert.deepEqual(await deck.places(), [['The form', null], onPaid]);
      await deck.undo();
      assert.deepEqual(await deck.places(), [onPhoto, onPaid]);
      await deck.undo();
      assert.deepEqual((await deck.read('/layout')).slides[2].elements.find(({ type }) => type === 'picture').id, photo.id, 'the photo from before has the same ID');
      assert.deepEqual(await deck.places(), [[null, null], onPaid]);
      await deck.redo();
      assert.deepEqual(await deck.places(), [onPhoto, onPaid]);
    } finally { await deck.close(); }
  } finally { await rm(folder, { recursive: true, force: true }); }
});

test('an edit by hand leaves a comment on its element, also between two contents of which a report made one from the other before', { timeout: 120000 }, async () => {
  const offices = cards('Offices', north, south, east);
  const deck = await outlinedDeck([costs, offices]);
  const { deck_id } = deck;
  try {
    const shown = async () => (await deck.read('/layout')).slides[2];
    const on = async () => (await deck.listed()).map(({ element }) => element.id);
    // Two cards change their words, and each keeps its ID.
    const swap = async () => {
      const { deck: { slides: { 2: { elements } } } } = await deck.call('get_document', { deck_id });
      const places = ['Opens in May', 'Moves to a quieter'].map(words => elements.findIndex(({ text }) => text?.includes(words)));
      const { revision } = await deck.call('get_deck_summary', { deck_id });
      await deck.call('apply_transaction', { deck_id, expected_revision: revision, operations: places.map((index, at) => {
        const { text, format } = elements[places[1 - at]];
        return { op: 'replace', path: `/deck/slides/2/elements/${index}`, value: { ...elements[index], text, format } };
      }) });
    };
    const hash = async () => (await deck.call('get_deck_summary', { deck_id })).hash;
    const made = await hash();
    await swap();
    const slide = await shown();
    const first = labelled(slide, 'South').id;
    await deck.comment({ slide_id: slide.id, element_id: first, text: 'Synthetic request' });
    // Other words of the report for both cards take the place of those by hand, and the comment stays with its own office. The report from before gives the content from before.
    const twice = async () => { await deck.rebuild(costs, later); await deck.rebuild(costs, offices); };
    const back = async () => { for (const _ of [1, 2]) await deck.undo(); };
    await twice();
    assert.deepEqual([await hash(), await on()], [made, [first]]);
    await back();
    assert.deepEqual(await on(), [first]);
    // By hand the deck comes to the same content, but nothing was made anew: the comment stays on its card, and so it does over this step.
    await swap();
    assert.deepEqual([await hash(), await on()], [made, [first]]);
    for (const step of ['undo', 'redo', 'undo']) {
      await deck[step]();
      assert.deepEqual(await on(), [first], step);
    }
    await twice();
    assert.deepEqual([await hash(), await on()], [made, [first]]);
    await back();
    assert.deepEqual(await on(), [first]);
  } finally { await deck.close(); }
});

test('the undo and the redo of an edit by hand leave the comments where they are, also when it changes the report, alone or with a slide', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([costs, background, training]);
  const { deck_id } = deck;
  try {
    const patch = async (...operations) => { const { revision } = await deck.call('get_deck_summary', { deck_id }); await deck.call('apply_transaction', { deck_id, expected_revision: revision, operations }); };
    const { report, deck: { slides: shown } } = await deck.call('get_document', { deck_id });
    const section = report.sections.findIndex(({ title }) => title === 'Background');
    const slide = shown.findIndex(({ title }) => title === 'Costs');
    await patch({ op: 'replace', path: '/report/subtitle', value: 'Another subtitle' });
    const [, paid, added] = (await deck.read('/layout')).slides;
    const [licenses, tool] = [labelled(paid, 'Licenses'), labelled(added, 'The old tool')];
    await deck.comment({ slide_id: added.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: added.id, element_id: tool.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: paid.id, element_id: licenses.id, text: 'Synthetic request' });
    const places = await deck.places();
    assert.deepEqual(places.map(([title]) => title), ['Background', 'Background', 'Costs']);
    for (const step of ['undo', 'redo']) {
      await deck[step]();
      assert.deepEqual(await deck.places(), places, step);
    }
    // One step with a new section and without the text on the slide about the costs. A comment that is made after it stays on this slide.
    await patch({ op: 'replace', path: `/report/sections/${section}`, value: { id: report.sections[section].id, title: 'Rooms', layout: 'statement', body: ['Synthetic example'] } }, { op: 'remove', path: `/deck/slides/${slide}/elements/0` });
    await deck.comment({ slide_id: added.id, element_id: tool.id, text: 'Synthetic request' });
    await deck.comment({ slide_id: paid.id, text: 'Synthetic request' });
    await deck.undo();
    assert.deepEqual(await deck.places(), [...places, places[1], ['Costs', null]]);
    await deck.redo();
    assert.deepEqual(await deck.places(), [...places, places[1], ['Costs', null]]);
  } finally { await deck.close(); }
});

test('the point of a comment goes with the frame of its element over rebuilds and edits, and is where the user clicked once that is gone', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([cards('Offices', north, south, east)]);
  try {
    const { id: slide_id, elements } = (await deck.read('/layout')).slides[1];
    const { id, x, y, width, height } = labelled({ elements }, 'South');
    // The user clicks a quarter along the card and three quarters down it, and below all cards, where nothing is.
    const clicked = { x: Math.round((x + width / 4) * 10) / 10, y: Math.round((y + height * 3 / 4) * 10) / 10 };
    const beside = { x: 1000, y: 620 };
    await deck.comment({ slide_id, element_id: id, point: clicked, text: 'Synthetic request' });
    await deck.comment({ slide_id, point: beside, text: 'Synthetic request' });
    const read = async () => {
      const [{ point, element }, other] = await deck.listed();
      assert.deepEqual(other.point, beside, 'a point on no element stays where it is');
      return { point, frame: element.frame };
    };
    assert.deepEqual(await read(), { point: clicked, frame: { x, y, width, height } });
    // With a fourth card, the cards are wider and stand in two rows.
    await deck.rebuild(cards('Offices', west, north, south, east));
    const { point, frame } = await read();
    for (const [side, before] of Object.entries({ x, y, width, height })) assert.notEqual(frame[side], before, side);
    assert.deepEqual([(point.x - frame.x) / frame.width, (point.y - frame.y) / frame.height].map(share => share.toFixed(2)), ['0.25', '0.75']);
    // The page gets the point and the frame that the element had when the user clicked, from which it works out the same.
    const [held] = (await deck.read('/comments')).comments;
    assert.deepEqual([held.point, held.element_frame, pointNow(held, frame)], [clicked, { x, y, width, height }, point]);

    const edited = { x: 100, y: 200, width: 400, height: 80 };
    await deck.edit({ op: 'set_frame', slide_id, id: held.element_id, frame: edited });
    assert.deepEqual(await read(), { point: { x: 200, y: 260 }, frame: edited });
    await deck.edit({ op: 'remove_elements', slide_id, ids: [held.element_id] });
    assert.deepEqual(await read(), { point: clicked, frame: null });
    await deck.undo();
    assert.deepEqual(await read(), { point: { x: 200, y: 260 }, frame: edited });
    await deck.rebuild(cards('Offices', west, north, east));
    assert.deepEqual(await read(), { point: clicked, frame: null });
  } finally { await deck.close(); }
});

test('a page that shows the slides from before a rebuild gets the names that they have now, and its comment on one of them is refused', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([costs, cards('Offices', north, south, east), training]);
  try {
    const shown = await deck.read('/layout');
    assert.ok(!('names' in shown), 'a page that shows nothing yet has no names to change');
    await deck.rebuild(background, training, cards('Offices', north, east));
    // The page gives the ID of each step that it has names of, and finds the names of now under it.
    const from = (...steps) => deck.read(`/layout?${steps.map(step => `from=${step}`).join('&')}`);
    const { names: { [shown.step]: names }, ...now } = await from(shown.step);
    const slideIds = names => Object.fromEntries(Object.entries(names).map(([id, { slide_id }]) => [id, slide_id]));
    assert.deepEqual(slideIds(names), { s1: 's1', s3: 's3', s7: 's7' }, 'the slide with the costs is gone');
    // Under its new name, each element says what it said, but for the page number. The card that was left out has no name.
    const own = ({ slides }, slide_id) => slides.find(({ id }) => id === slide_id).elements.filter(({ layer, label }) => layer === 'slide' && !/^\d+$/.test(label));
    for (const [id, { slide_id, elements }] of Object.entries(names)) {
      const labels = new Map(own(now, slide_id).map(item => [item.id, item.label]));
      const kept = own(shown, id).filter(({ label }) => !label.startsWith('South'));
      assert.deepEqual(kept.map(item => labels.get(elements[item.id])), kept.map(({ label }) => label), id);
    }
    assert.ok(!(labelled(shown.slides[2], 'South').id in names.s3.elements));

    // The names of the slides that it shows already are the same, and nothing is said about a step at which the deck never was.
    const { comments_version: version } = await deck.read('');
    assert.deepEqual(await deck.read('/layout'), now);
    assert.deepEqual(await from(now.step, shown.step, 'x', ''), { ...now, names: { [now.step]: null, [shown.step]: names, x: {}, '': {} } });
    assert.deepEqual(await deck.read('/comments'), { version, making: now.making, comments: [] });

    // The user has chosen the target of a comment on a slide from before the rebuild. The slide has the same ID, but it can say something else
    // now, so the user is to see it first.
    const [cover, , offices, lessons] = shown.slides;
    const saved = async (path, value) => {
      const reply = await deck.post(path, { text: 'Synthetic request', ...value });
      const { code, making: of, comment } = JSON.parse(reply.body);
      return [reply.status, code ?? of, comment?.slide_id];
    };
    for (const { id: slide_id, fingerprint } of [offices, lessons]) {
      assert.deepEqual(await saved('/comments', { slide_id, slide_fingerprint: fingerprint }), [409, 'slide_changed', undefined], slide_id);
    }
    assert.deepEqual((await deck.read('/comments')).comments, []);
    assert.deepEqual(await saved('/comments', { slide_id: 's3', slide_fingerprint: now.slides[3].fingerprint }), [201, now.making, 's3']);
    assert.deepEqual(await saved('/comments', { slide_id: cover.id, slide_fingerprint: cover.fingerprint }), [201, now.making, cover.id], 'the cover is as it was');

    // Over an undo, the names go the other way. The answer to a save says of which making its comment is, as the list does. A page takes the
    // slides and the comments of one number, which no other making of the deck has, although its slides are those from before the rebuild.
    await deck.undo();
    const { names: undone, ...back } = await from(now.step, shown.step);
    assert.deepEqual(await saved('/comments/c1', { action: 'edit', version: 1 }), [200, back.making, 's3']);
    assert.ok(shown.making < now.making && now.making < back.making);
    assert.deepEqual([slideIds(undone[now.step]), undone[shown.step]], [{ s1: 's1', s3: 's3', s7: 's7' }, null]);
    assert.deepEqual((await deck.read('/comments')).comments.map(({ slide_id }) => slide_id), ['s3', 's1']);
    assert.deepEqual(back, { ...shown, making: back.making, revision: back.revision });

    // A page that reads the undo and another rebuild in one go finds the names of what the first rebuild had left out, too.
    await deck.rebuild(training, costs, cards('Offices', south, north, east));
    const { names: { [shown.step]: straight }, slides } = await from(now.step, shown.step);
    assert.deepEqual(slideIds(straight), { s1: 's1', s2: 's2', s3: 's3', s7: 's7' });
    assert.equal(straight.s3.elements[labelled(shown.slides[2], 'South').id], labelled(slides[3], 'South').id);
  } finally { await deck.close(); }
});

test('a page that was open over a rebuild, and an edit by hand that gives the content of before, is told where its cards are', { timeout: 120000 }, async () => {
  const deck = await outlinedDeck([cards('Offices', north, south, east)]);
  try {
    const { deck_id, call } = deck;
    const shown = await deck.read('/layout');
    const card = labelled(shown.slides[1], 'North').id;
    await deck.comment({ slide_id: 's2', element_id: card, element_layer: 'slide', text: 'Synthetic request' });
    const before = await call('get_document', { deck_id });
    await deck.rebuild(cards('Offices', south, north, east));
    const { revision } = await call('get_deck_summary', { deck_id });
    await call('apply_transaction', { deck_id, expected_revision: revision, operations: ['deck', 'report'].map(name => ({ op: 'replace', path: `/${name}`, value: before[name] })) });
    const now = await deck.read(`/layout?from=${shown.step}`);
    assert.equal(now.hash, shown.hash, 'the content is that of before');
    // The comment stays on its card, wherever that stands, and what the user is about to comment on goes the same way.
    const [{ slide_id, element_id }] = (await deck.read('/comments')).comments;
    assert.deepEqual([slide_id, element_id], ['s2', card]);
    const { [shown.step]: { s2: offices } } = now.names;
    assert.deepEqual([offices.slide_id, offices.elements[card]], ['s2', card]);
    await deck.undo();
    await deck.undo();
    const { names, step } = await deck.read(`/layout?from=${now.step}&from=${shown.step}`);
    assert.deepEqual([step, names[shown.step], names[now.step].s2.elements[card]], [shown.step, null, card]);
  } finally { await deck.close(); }
});

test('a read returns the comments that fit in one response, takes only those and continues after the last one, whatever their status', { timeout: 180000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const [slide] = (await deck.read('/layout')).slides;
    // Nine comments with full threads of the longest Japanese entries, open at the end: about 120 KB each as JSON, so eight fit in
    // REVIEW_LIMITS.response_bytes and the ninth does not.
    const long = mark => `${mark}${'あ'.repeat(REVIEW_LIMITS.text - 1)}`;
    const ids = [];
    for (let index = 0; index < 9; index += 1) ids.push((await deck.comment({ slide_id: slide.id, text: long('依') })).id);
    for (let round = 0; round < 10; round += 1) {
      const answered = await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: ids.map(id => ({ comment_id: id, version: round + 1, status: 'needs_user', note: long('問') })) });
      assert.deepEqual(answered.comments.map(comment => [comment.id, comment.status, comment.version, 'thread' in comment]), ids.map(id => [id, 'needs_user', round + 1, false]), 'the answer to an update leaves the threads out');
      for (const id of ids) assert.equal((await deck.post(`/comments/${id}`, { action: 'reopen', text: long('答'), version: round + 1 })).status, 200);
    }
    assert.equal(JSON.parse((await deck.post('/submit', {})).body).submission.comment_count, 9);

    const first = await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 5 });
    assert.equal(first.submitted, true);
    assert.deepEqual(first.comments.map(comment => [comment.id, comment.thread.length]), ids.slice(0, 8).map(id => [id, REVIEW_LIMITS.entries]));
    assert.ok(Buffer.byteLength(JSON.stringify(first.comments)) <= REVIEW_LIMITS.response_bytes);
    assert.deepEqual([first.more, first.next_after, first.submission.comment_count, first.submission.remaining], [1, 8, 9, 1]);
    assert.match(first.next_action, /1 more comment\(s\) did not fit in this response: read them with list_review_comments and after: 8\./);
    const seen = async () => {
      const comments = new Map((await deck.read('/comments')).comments.map(comment => [comment.id, Boolean(comment.seen_at)]));
      return ids.map(id => comments.get(id));
    };
    assert.deepEqual(await seen(), [...Array(8).fill(true), false], 'only the comments returned are marked seen');
    assert.equal((await deck.read('')).pending, true, 'the comment that did not fit still waits');
    const all = await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'all' });
    assert.deepEqual([all.comments.length, all.more, all.next_after, all.submission.remaining], [8, 1, 8, 1], 'the same read returns the same comments');
    assert.match(all.next_action, /read them with list_review_comments, the same status and slide_id, and after: 8\./);

    const rest = await deck.call('list_review_comments', { deck_id: deck.deck_id, after: first.next_after });
    assert.deepEqual([rest.comments.map(comment => comment.id), rest.more, rest.next_after, rest.submission.remaining], [[ids[8]], undefined, undefined, 0]);
    assert.deepEqual(await seen(), Array(9).fill(true));
    assert.equal((await deck.read('')).pending, false, 'the read after the last one took the rest of the sending');

    // Resolved comments cannot be moved out of the way by an answer: the read goes on after the last one returned.
    for (const id of ids) assert.equal((await deck.post(`/comments/${id}`, { action: 'resolve' })).status, 200);
    const resolved = await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'resolved', slide_id: slide.id });
    assert.deepEqual([resolved.comments.length, resolved.more, resolved.next_after], [8, 1, 8]);
    const after = await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'resolved', slide_id: slide.id, after: resolved.next_after });
    assert.deepEqual([after.comments.map(comment => [comment.id, comment.status]), after.more], [[[ids[8], 'resolved']], undefined]);
    assert.equal((await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'resolved', after: 9 })).comments.length, 0);
  } finally { await deck.close(); }
});

test('wait_for_review returns on Send to AI, at once for a sending nobody waited for, and submitted:false after its timeout', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    assert.equal(deck.opened.saved_to, null, 'without --output-dir comments stay in memory');
    assert.equal((await deck.post('/submit', {})).status, 409, 'nothing to send yet');
    const { slides } = await deck.read('/layout');
    await deck.comment({ slide_id: slides[2].id, text: 'Synthetic request' });
    const waiting = deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 60 });
    await until(async () => (await deck.read('')).ai_waiting, 'the page to see the waiting assistant');
    // The deck stays free for edits while the assistant waits for the page.
    const state = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: state.revision, expected_hash: state.hash, operations: [{ op: 'set_rich_text', slide_id: slides[2].id, id: 'headline', paragraphs: [{ runs: [{ text: 'Edited while waiting' }] }] }] });
    const sent = JSON.parse((await deck.post('/submit', {})).body);
    assert.equal(sent.delivered, true);
    const delivered = await waiting;
    assert.equal(delivered.submitted, true);
    assert.equal(delivered.submission.comment_count, 1);
    assert.equal(delivered.comments.length, 1);
    assert.equal(delivered.revision, state.revision + 1);
    assert.equal((await deck.read('')).ai_waiting, false);

    // Pressed while nobody waits: the next wait hands it over at once.
    assert.equal(JSON.parse((await deck.post('/submit', {})).body).delivered, false);
    const started = performance.now();
    const pending = await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 60 });
    assert.equal(pending.submitted, true);
    assert.ok(performance.now() - started < 5000);
    // Reading the comments in chat takes a pending sending as well.
    await deck.post('/submit', {});
    assert.ok((await deck.call('list_review_comments', { deck_id: deck.deck_id })).submission);
    assert.equal((await deck.read('')).pending, false);
    // A read of one slide takes only the comments of the sending that it returns; the others wait for the next read.
    await deck.comment({ slide_id: slides[3].id, text: 'Another synthetic request' });
    await deck.post('/submit', {});
    const one = await deck.call('list_review_comments', { deck_id: deck.deck_id, slide_id: slides[3].id });
    assert.equal(one.comments.length, 1);
    assert.deepEqual([one.submission.comment_count, one.submission.remaining], [2, 1]);
    assert.match(one.next_action, /also holds 1 open comment\(s\) elsewhere, on other slides or the whole deck/);
    assert.equal((await deck.read('')).pending, true, 'the comment of the other slide is still to be handed over');
    const rest = await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 60 });
    assert.deepEqual([rest.submitted, rest.submission.remaining, rest.comments.length], [true, 0, 2]);
    assert.equal((await deck.read('')).pending, false);

    let progress = 0;
    const timedOut = await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 1 }, { onprogress: () => { progress += 1; } });
    assert.deepEqual([timedOut.submitted, timedOut.timed_out], [false, true]);
    assert.match(timedOut.next_action, /wait_for_review again/);
    assert.ok(progress >= 1, 'a waiting call reports progress');

    const controller = new AbortController();
    const cancelled = deck.client.callTool({ name: 'wait_for_review', arguments: { deck_id: deck.deck_id, timeout_seconds: 60 } }, undefined, { signal: controller.signal });
    await until(async () => (await deck.read('')).ai_waiting, 'the second wait');
    controller.abort();
    await assert.rejects(cancelled);
    await until(async () => !(await deck.read('')).ai_waiting, 'the cancelled wait to end');
  } finally { await deck.close(); }
});

test('Finish review tells the assistant that the user wants no more changes, until a new request or a change of the deck', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck();
  // Finish review as the page sends it: with the revision and the hash of the deck whose slides it shows, by default those of now.
  const finish = async shown => {
    const { revision, hash } = shown ?? await deck.read('/layout');
    return deck.post('/finish', { revision, hash });
  };
  const outcome = reply => [reply.status, JSON.parse(reply.body).code];
  try {
    assert.equal(deck.opened.finished, null);
    const { slides } = await deck.read('/layout');
    // An edit of the assistant; returns the summary of the deck before it.
    const edit = async text => {
      const summary = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
      await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: summary.revision, expected_hash: summary.hash, operations: [{ op: 'set_rich_text', slide_id: slides[2].id, id: 'headline', paragraphs: [{ runs: [{ text }] }] }] });
      return summary;
    };
    const first = await deck.comment({ slide_id: slides[1].id, text: 'Synthetic request' });
    // Open comments go to the AI, or are resolved or deleted, before the review is finished.
    assert.deepEqual(outcome(await finish()), [409, 'open_comments']);
    // The page names the revision that the user finishes.
    const { revision, hash } = await deck.read('/layout');
    for (const value of [{}, { revision }, { hash }, { revision: String(revision), hash }, { revision, hash, now: true }]) {
      assert.equal((await deck.post('/finish', value)).status, 400, JSON.stringify(value));
    }
    assert.equal((await deck.read('')).finished, null);

    // A sending whose comments the user resolves before the assistant reads it leaves nothing to hand over once the review is finished.
    // The finish names the comment, whose request did not reach the assistant.
    assert.equal(JSON.parse((await deck.post('/submit', {})).body).delivered, false);
    assert.equal((await deck.post(`/comments/${first.id}`, { action: 'resolve' })).status, 200);
    const state = await deck.read('');
    const finished = JSON.parse((await finish()).body);
    assert.equal(finished.delivered, false);
    assert.deepEqual(Object.keys(finished.finished).sort(), ['at', 'revision', 'unsent_resolved']);
    assert.deepEqual([finished.finished.revision, finished.finished.unsent_resolved], [state.revision, [first.id]]);
    const page = await deck.read('');
    assert.deepEqual([page.finished, page.pending], [finished.finished, false]);
    const started = performance.now();
    const atOnce = await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 60 });
    assert.ok(performance.now() - started < 5000, 'a finished review is returned at once');
    assert.deepEqual([atOnce.submitted, atOnce.finished, atOnce.comments], [false, finished.finished, undefined]);
    assert.match(atOnce.next_action, /Finish review.*no more changes.*Do not wait/s);
    assert.match(atOnce.next_action, /resolved 1 comment\(s\) before their last request reached you.*list_review_comments\(\{status:'resolved'\}\).*ask the user/s);
    const listed = await deck.call('list_review_comments', { deck_id: deck.deck_id });
    assert.deepEqual([listed.comments.length, listed.finished], [0, finished.finished]);
    assert.match(listed.next_action, /Finish review.*resolved 1 comment\(s\)/s);
    const resolved = await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'resolved' });
    assert.deepEqual(resolved.comments.map(comment => [comment.id, comment.unsent_resolved]), [[first.id, true]]);
    // Finishing again changes nothing.
    assert.deepEqual(JSON.parse((await finish()).body).finished, finished.finished);
    await until(async () => {
      try { return JSON.parse(await readFile(join(deck.directory, 'aislide-review', `${deck.deck_id}.json`), 'utf8')).finished?.at === finished.finished.at; }
      catch { return false; }
    }, 'the finish in the comment file');

    // A new request takes the finish back: the assistant waits for the page again.
    const second = await deck.comment({ slide_id: slides[2].id, text: 'One more synthetic request' });
    assert.equal((await deck.read('')).finished, null);
    assert.equal((await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 1 })).timed_out, true);
    assert.equal((await deck.post(`/comments/${second.id}`, { action: 'delete' })).status, 200);

    // Pressed while the assistant waits, it ends the wait. A page that has not loaded an edit of the assistant yet shows a revision before
    // the one that the deck shows now, which the user has not seen: that finish is refused and records nothing, and the assistant waits on.
    const waiting = deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 60 });
    await until(async () => (await deck.read('')).ai_waiting, 'the page to see the waiting assistant');
    const shown = await deck.read('/layout');
    await edit('Edited while the assistant waits');
    assert.deepEqual(outcome(await finish(shown)), [409, 'deck_changed']);
    const unseen = await deck.read('');
    assert.deepEqual([unseen.finished, unseen.ai_waiting, unseen.revision], [null, true, shown.revision + 1]);
    const pressed = JSON.parse((await finish()).body);
    assert.deepEqual([pressed.delivered, pressed.finished.revision], [true, shown.revision + 1]);
    const ended = await waiting;
    assert.deepEqual([ended.submitted, ended.finished], [false, pressed.finished]);
    assert.equal((await deck.read('')).ai_waiting, false);

    // A change of the deck makes the finish lapse: the user looks at the new revision first, and a page that still shows the revision
    // before is refused.
    const summary = await edit('Edited after the finish');
    assert.equal((await deck.read('')).finished, null);
    assert.equal((await deck.call('wait_for_review', { deck_id: deck.deck_id, timeout_seconds: 1 })).timed_out, true);
    assert.deepEqual(outcome(await finish(summary)), [409, 'deck_changed']);
    assert.equal((await deck.read('')).finished, null);
    // A reply that opens a resolved comment again takes back a finish too, and makes a new request, which the comment does not name as
    // resolved before it reached the assistant.
    assert.equal(JSON.parse((await finish()).body).finished.revision, summary.revision + 1);
    const reopened = await deck.post(`/comments/${first.id}`, { action: 'reopen', text: 'Once more', version: first.version });
    assert.equal(reopened.status, 200);
    assert.equal(JSON.parse(reopened.body).comment.unsent_resolved, undefined);
    assert.equal((await deck.read('')).finished, null);
  } finally { await deck.close(); }
});

test('resolving a request that has not reached the assistant marks the comment, and only such a request', { timeout: 30000 }, async () => {
  const { service, summary, headers } = stubReview();
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const post = (path, value) => http(`${url.origin}/api/decks/${deck_id}${path}`, { method: 'POST', body: JSON.stringify(value), headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    const add = async text => JSON.parse((await post('/comments', { target: 'deck', text })).body).comment;
    const resolve = async comment => {
      const response = await post(`/comments/${comment.id}`, { action: 'resolve' });
      assert.equal(response.status, 200, response.body.toString());
      return JSON.parse(response.body).comment;
    };
    // Two requests sent and read by the assistant.
    const read = await add('Sent and read');
    const again = await add('Sent and read, then edited');
    assert.equal((await post('/submit', {})).status, 200);
    assert.deepEqual(service.list(deck_id).comments.map(comment => comment.id), [read.id, again.id]);
    // A request sent and not read yet, and one not sent.
    const waiting = await add('Sent, not read');
    assert.equal((await post('/submit', {})).status, 200);
    const unsent = await add('Not sent');
    // An edit makes a new request, which the assistant has not read.
    const edited = JSON.parse((await post(`/comments/${again.id}`, { action: 'edit', text: 'Edited after it was read', version: again.version })).body).comment;
    assert.deepEqual([edited.sent_at, edited.seen_at], [null, null]);
    assert.deepEqual([(await resolve(read)).unsent_resolved, (await resolve(edited)).unsent_resolved, (await resolve(waiting)).unsent_resolved, (await resolve(unsent)).unsent_resolved],
      [undefined, true, true, true]);
    // A request that the assistant answered was read.
    const answered = await add('Answered');
    assert.deepEqual(service.list(deck_id).comments.map(comment => comment.id), [answered.id]);
    await service.update(deck_id, [{ comment_id: answered.id, version: answered.version, status: 'addressed', note: 'Done' }]);
    assert.equal((await resolve(answered)).unsent_resolved, undefined);
    const finished = JSON.parse((await post('/finish', { revision: summary.revision, hash: summary.hash })).body).finished;
    assert.deepEqual(finished.unsent_resolved, [again.id, waiting.id, unsent.id]);
    const result = await service.wait(deck_id, { timeoutMs: 1000 });
    assert.deepEqual([result.submitted, result.finished], [false, finished]);
    assert.deepEqual(service.list(deck_id, { status: 'resolved' }).comments.map(comment => [comment.id, comment.unsent_resolved ?? false]),
      [[read.id, false], [again.id, true], [waiting.id, true], [unsent.id, true], [answered.id, false]]);
  } finally { service.close(); }
});

test('after an edit and its undo, a new revision of the same content, Finish review holds with the revision that the page last polled', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  const outcome = reply => [reply.status, JSON.parse(reply.body).code];
  try {
    // The slides as the page loaded them.
    const loaded = await deck.read('/layout');
    const summary = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: summary.revision, expected_hash: summary.hash, operations: [{ op: 'set_rich_text', slide_id: loaded.slides[2].id, id: 'headline', paragraphs: [{ runs: [{ text: 'Edited and undone' }] }] }] });
    await deck.call('undo', { deck_id: deck.deck_id });
    // A poll finds the content of the slides that the page shows, at a new revision: the page keeps its slides and their images, and names
    // the revision of the poll. The revision that the page loaded the slides at is not the deck's any more.
    const polled = await deck.read('');
    assert.deepEqual([polled.hash, polled.revision], [loaded.hash, loaded.revision + 2]);
    assert.deepEqual(outcome(await deck.post('/finish', { revision: loaded.revision, hash: loaded.hash })), [409, 'deck_changed']);
    const finished = JSON.parse((await deck.post('/finish', { revision: polled.revision, hash: polled.hash })).body);
    assert.equal(finished.finished.revision, polled.revision);
    assert.deepEqual((await deck.read('')).finished, finished.finished);
  } finally { await deck.close(); }
});

test('a comment on the whole deck names no slide, needs no fingerprint and is read with the comments of every slide', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const { slides } = await deck.read('/layout');
    const added = await deck.post('/comments', { target: 'deck', text: '最後に参考資料のスライドを追加してください' });
    assert.equal(added.status, 201, added.body.toString());
    const stored = JSON.parse(added.body).comment;
    assert.deepEqual([stored.id, stored.slide_id, stored.slide_title, stored.element_id, stored.point], ['c1', null, null, null, null]);
    for (const [value, pattern] of [
      [{ target: 'deck', slide_id: slides[0].id, text: 'x' }, /takes no slide_id/],
      [{ target: 'deck', slide_fingerprint: slides[0].fingerprint, point: { x: 1, y: 1 }, text: 'x' }, /takes no slide_fingerprint, point/],
      [{ target: 'slide', slide_id: slides[0].id, slide_fingerprint: slides[0].fingerprint, text: 'x' }, /target/],
      [{ target: 'deck', text: '  ' }, /empty/],
    ]) {
      const refused = await deck.post('/comments', value);
      assert.equal(refused.status, 400, JSON.stringify(value));
      assert.match(JSON.parse(refused.body).error, pattern);
    }
    await deck.comment({ slide_id: slides[2].id, text: 'Synthetic request' });
    // An edit of the deck refuses no comment on the whole deck: there is no slide that had to stay as the page showed it.
    const summary = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: summary.revision, expected_hash: summary.hash, operations: [{ op: 'set_rich_text', slide_id: slides[0].id, id: 'headline', paragraphs: [{ runs: [{ text: 'A synthetic headline' }] }] }] });
    assert.equal((await deck.post('/comments', { target: 'deck', text: 'Use one accent color throughout' })).status, 201);

    // A read of one slide leaves the comments on the whole deck in a sending for the next read.
    await deck.post('/submit', {});
    const one = await deck.call('list_review_comments', { deck_id: deck.deck_id, slide_id: slides[2].id });
    assert.deepEqual([one.comments.map(comment => comment.id), one.submission.remaining], [['c2'], 2]);
    assert.match(one.next_action, /also holds 2 open comment\(s\) elsewhere, on other slides or the whole deck/);
    const all = await deck.call('list_review_comments', { deck_id: deck.deck_id });
    assert.deepEqual(all.comments.map(comment => [comment.id, comment.target]), [['c1', 'deck'], ['c2', 'slide'], ['c3', 'deck']]);
    const [deckWide] = all.comments;
    assert.deepEqual([deckWide.slide_id, deckWide.slide_index, deckWide.slide_title, deckWide.slide_exists], [null, null, null, null]);
    assert.ok(!('element' in deckWide) && !('point' in deckWide));
    assert.equal(deckWide.thread[0].text, '最後に参考資料のスライドを追加してください');
    assert.equal(all.submission.remaining, 0);
    const updated = await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: 'c1', version: 1, status: 'addressed', note: 'Added a references slide at the end' }] });
    assert.deepEqual(updated.comments.map(comment => [comment.id, comment.status]), [['c1', 'addressed']]);
    assert.deepEqual((await deck.read('/comments')).comments.map(comment => comment.slide_id), [null, slides[2].id, null]);
  } finally { await deck.close(); }
});

test('a request carries up to three part presets picked from their samples, and an answer can suggest presets with reasons', { timeout: 180000 }, async () => {
  const deck = await reviewedDeck();
  try {
    // The page lists the presets of part_catalog without their examples, and draws the sample of a preset from its synthetic example.
    const catalog = await deck.call('part_catalog', { limit: 1 });
    const list = await deck.read('/parts');
    assert.equal(list.max_per_request, REVIEW_LIMITS.parts);
    assert.match(list.note, /synthetic/);
    assert.equal(list.presets.length, catalog.total);
    const flow = list.presets.find(preset => preset.id === 'flow/balanced');
    for (const key of ['id', 'name', 'category', 'category_name', 'family']) assert.equal(typeof flow[key], 'string', key);
    assert.ok(list.presets.every(preset => !('example' in preset)));
    const sample = await deck.api('/parts/flow/balanced');
    assert.equal(sample.status, 200, sample.body.toString());
    assert.equal(sample.headers['content-type'], 'image/png');
    assert.deepEqual([...sample.body.subarray(0, 4)], [0x89, 0x50, 0x4e, 0x47]);
    // The other presets of its category were drawn with it.
    const started = performance.now();
    const sibling = await deck.api('/parts/flow/focus');
    assert.equal(sibling.status, 200);
    assert.ok(performance.now() - started < 2000, 'a preset of a category drawn already comes from the cache');
    assert.equal((await http(`${deck.page.origin}/api/decks/${deck.deck_id}/parts/flow/balanced`, { headers: { Host: deck.page.host } })).status, 401);
    assert.equal((await deck.api('/parts/flow/missing')).status, 404);
    assert.equal((await deck.api('/parts/flow')).status, 404);

    // A request names presets by ID, each once, at most three; the text says what to do with them.
    const layout = await deck.read('/layout');
    const slide = layout.slides[1];
    const first = await deck.comment({ slide_id: slide.id, text: 'この図解で描き直してください', parts: ['flow/balanced', 'cycle/balanced', 'flow/balanced'] });
    assert.deepEqual(first.thread[0].parts, ['flow/balanced', 'cycle/balanced']);
    for (const [parts, pattern] of [
      [['flow/missing'], /Unknown part preset/],
      [['flow/balanced', 'flow/focus', 'flow/labeled', 'cycle/balanced'], /at most 3/],
      ['flow/balanced', /at most 3/],
      [[42], /Unknown part preset/],
    ]) {
      const refused = await deck.post('/comments', { slide_id: slide.id, slide_fingerprint: slide.fingerprint, text: 'x', parts });
      assert.equal(refused.status, 400, JSON.stringify(parts));
      assert.match(JSON.parse(refused.body).error, pattern);
    }
    const asking = await deck.comment({ slide_id: slide.id, text: 'ここに合う図解パーツの候補を 2〜3 個、理由を添えて提案してください。' });

    // The assistant reads the presets with the names that the catalog gives them, and is told how to read them.
    const listed = await deck.call('list_review_comments', { deck_id: deck.deck_id });
    assert.deepEqual(listed.comments[0].thread[0].parts, [
      { preset_id: 'flow/balanced', name: flow.name, category: 'flow', category_name: flow.category_name },
      { preset_id: 'cycle/balanced', ...(({ name, category, category_name }) => ({ name, category, category_name }))(list.presets.find(preset => preset.id === 'cycle/balanced')) },
    ]);
    assert.equal(listed.comments[1].thread[0].parts, undefined);
    assert.match(listed.next_action, /part_catalog preset_id/);

    // An answer suggests presets with the reason that each fits: known ones, each once, one to three, each reason within the limit.
    const suggestion = (preset_id, reason = '2 つの軸で比べるため') => ({ preset_id, reason });
    const answer = suggestions => ({ deck_id: deck.deck_id, updates: [{ comment_id: asking.id, version: 1, status: 'needs_user', note: '候補を 2 つ挙げます', suggestions }] });
    assert.match(await deck.refusal('update_review_comments', answer([suggestion('matrix/missing')])), /Unknown part preset/);
    assert.match(await deck.refusal('update_review_comments', answer([suggestion('matrix/balanced'), suggestion('matrix/balanced')])), /suggested twice/);
    assert.match(await deck.refusal('update_review_comments', answer(['matrix/balanced', 'venn/balanced', 'flow/balanced', 'cycle/balanced'].map(id => suggestion(id)))), /Invalid|too_big|at most|3/);
    assert.match(await deck.refusal('update_review_comments', answer([suggestion('matrix/balanced', 'x'.repeat(REVIEW_LIMITS.reason + 1))])), /exceeds/);
    assert.equal((await deck.call('update_review_comments', answer([suggestion('matrix/balanced'), suggestion('venn/balanced', '重なりを示すため')]))).updated, 1);
    const answered = (await deck.call('list_review_comments', { deck_id: deck.deck_id, status: 'needs_user' })).comments[0];
    assert.deepEqual(answered.thread[1].suggestions.map(item => [item.preset_id, item.category, item.reason]), [['matrix/balanced', 'matrix', '2 つの軸で比べるため'], ['venn/balanced', 'venn', '重なりを示すため']]);
    assert.equal(typeof answered.thread[1].suggestions[0].name, 'string');
    // The page reads the IDs and the reasons; it has the names from the list of presets.
    assert.deepEqual((await deck.read('/comments')).comments[1].thread[1].suggestions, [suggestion('matrix/balanced'), suggestion('venn/balanced', '重なりを示すため')]);

    // The user attaches a suggestion to a reply, which says what to do with it.
    const silent = await deck.post(`/comments/${asking.id}`, { action: 'reopen', version: 1, parts: ['matrix/balanced'] });
    assert.equal(silent.status, 400);
    assert.match(JSON.parse(silent.body).error, /needs text/);
    const replied = JSON.parse((await deck.post(`/comments/${asking.id}`, { action: 'reopen', version: 1, text: 'この図解でお願いします。', parts: ['matrix/balanced'] })).body).comment;
    assert.deepEqual([replied.status, replied.thread.at(-1).parts], ['open', ['matrix/balanced']]);
    // An edit keeps the presets of the request unless it names others; none takes them away.
    const kept = JSON.parse((await deck.post(`/comments/${asking.id}`, { action: 'edit', version: 2, text: '左の表をこの図解にしてください。' })).body).comment;
    assert.deepEqual(kept.thread.at(-1).parts, ['matrix/balanced']);
    const changed = JSON.parse((await deck.post(`/comments/${asking.id}`, { action: 'edit', version: 3, text: '左の表をこの図解にしてください。', parts: ['venn/balanced'] })).body).comment;
    assert.deepEqual(changed.thread.at(-1).parts, ['venn/balanced']);
    const cleared = JSON.parse((await deck.post(`/comments/${asking.id}`, { action: 'edit', version: 4, text: '左の表を図解にしてください。', parts: [] })).body).comment;
    assert.equal(cleared.thread.at(-1).parts, undefined);
    assert.equal((await deck.post(`/comments/${first.id}`, { action: 'resolve', parts: ['flow/balanced'] })).status, 400, 'only a request carries presets');
    // A comment asked again without a reply ends with the answer of the assistant. An edit adds the request anew after it, with the presets of
    // the last request unless it names others; none takes them away.
    const addressFirst = version => deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: first.id, version, status: 'addressed', note: '描き直しました' }] });
    await addressFirst(1);
    const askedAgain = JSON.parse((await deck.post(`/comments/${first.id}`, { action: 'reopen', version: 1 })).body).comment;
    assert.deepEqual([askedAgain.status, askedAgain.version, askedAgain.thread.at(-1).author], ['open', 2, 'assistant']);
    const renewed = JSON.parse((await deck.post(`/comments/${first.id}`, { action: 'edit', version: 2, text: '左寄せで描き直してください' })).body).comment;
    assert.deepEqual(renewed.thread.map(entry => [entry.author, entry.parts]), [
      ['user', ['flow/balanced', 'cycle/balanced']], ['assistant', undefined], ['user', ['flow/balanced', 'cycle/balanced']],
    ]);
    await addressFirst(3);
    assert.equal((await deck.post(`/comments/${first.id}`, { action: 'reopen', version: 3 })).status, 200);
    const renewedBare = JSON.parse((await deck.post(`/comments/${first.id}`, { action: 'edit', version: 4, text: '図解を使わずに描き直してください', parts: [] })).body).comment;
    assert.deepEqual(renewedBare.thread.slice(-2).map(entry => [entry.author, entry.parts]), [['assistant', undefined], ['user', undefined]]);

    // The comment file keeps the IDs.
    await until(async () => {
      try { return JSON.parse(await readFile(join(deck.directory, 'aislide-review', `${deck.deck_id}.json`), 'utf8')).comments[1]?.version === 5; }
      catch { return false; }
    }, 'the comment file');
    const saved = JSON.parse(await readFile(join(deck.directory, 'aislide-review', `${deck.deck_id}.json`), 'utf8'));
    assert.deepEqual(saved.comments[0].thread[0].parts, ['flow/balanced', 'cycle/balanced']);
    assert.deepEqual(saved.comments[1].thread[1].suggestions.map(item => item.preset_id), ['matrix/balanced', 'venn/balanced']);
  } finally { await deck.close(); }
});

test('the assistant sees the images of a request once, again on request, and registers them as assets to place', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const png = pngImage(40, 30);
    const uploaded = await deck.post('/attachments', { name: 'reference.png', mime_type: 'image/png', data: png.toString('base64') });
    assert.equal(uploaded.status, 201, uploaded.body.toString());
    const { attachment } = JSON.parse(uploaded.body);
    const added = await deck.post('/comments', { target: 'deck', text: 'Put this screenshot on the last slide', attachments: [attachment.id] });
    assert.equal(added.status, 201, added.body.toString());
    const comment = JSON.parse(added.body).comment;
    // The read that marks the request seen shows its image after the text, and names it.
    const read = await deck.client.callTool({ name: 'list_review_comments', arguments: { deck_id: deck.deck_id } });
    assert.ok(!read.isError, JSON.stringify(read.content).slice(0, 300));
    const listed = JSON.parse(read.content[0].text);
    assert.deepEqual(listed.images, [{ attachment_id: attachment.id, comment_id: comment.id, name: 'reference.png', mime_type: 'image/png', width: 40, height: 30 }]);
    assert.deepEqual(listed.comments[0].thread[0].attachments.map(item => item.attachment_id), [attachment.id]);
    assert.match(listed.next_action, /register_review_attachments/);
    assert.deepEqual(read.content.slice(1).map(item => [item.type, item.mimeType, Buffer.from(item.data, 'base64').equals(png)]), [['image', 'image/png', true]]);
    const again = await deck.client.callTool({ name: 'list_review_comments', arguments: { deck_id: deck.deck_id } });
    assert.equal(again.content.length, 1, 'a later read does not show the image again');
    const seen = await deck.client.callTool({ name: 'get_review_attachments', arguments: { deck_id: deck.deck_id, attachment_ids: [attachment.id] } });
    assert.deepEqual([seen.content.length, JSON.parse(seen.content[0].text).images[0].attachment_id, seen.content[1].type], [2, attachment.id, 'image']);
    // A response that holds images stays within 4 MiB: the images that do not fit are named, to see with get_review_attachments.
    const large = [0, 1, 2].map(() => pngImage(590, 590, true));
    assert.ok(large.every(bytes => bytes.length > 1000000 && bytes.length <= REVIEW_LIMITS.attachment_bytes));
    const ids = [];
    for (const [index, bytes] of large.entries()) {
      const response = await deck.post('/attachments', { name: `large-${index}.png`, mime_type: 'image/png', data: bytes.toString('base64') });
      assert.equal(response.status, 201, response.body.toString());
      ids.push(JSON.parse(response.body).attachment.id);
    }
    assert.equal((await deck.post('/comments', { target: 'deck', text: 'Three large references', attachments: ids })).status, 201);
    const paged = await deck.client.callTool({ name: 'list_review_comments', arguments: { deck_id: deck.deck_id } });
    const pagedResult = JSON.parse(paged.content[0].text);
    assert.deepEqual([pagedResult.images.map(item => item.attachment_id), pagedResult.attachments_not_shown, paged.content.length], [ids.slice(0, 2), ids.slice(2), 3]);
    assert.match(pagedResult.next_action, /1 image\(s\) did not fit in this response: see them with get_review_attachments/);
    assert.ok(Buffer.byteLength(JSON.stringify(paged.content)) < 4 * 1048576);
    // Registered, the image is an asset of the server, with the size that the core reads from it.
    const registered = await deck.call('register_review_attachments', { deck_id: deck.deck_id, attachment_ids: [attachment.id] });
    assert.deepEqual(registered.assets.map(asset => [asset.attachment_id, asset.comment_id, asset.format, asset.width, asset.height]), [[attachment.id, comment.id, 'png', 40, 30]]);
    assert.equal(typeof registered.assets[0].asset_id, 'string');
    assert.match(await deck.refusal('get_review_attachments', { deck_id: deck.deck_id, attachment_ids: ['a0123456789abcdef'] }), /Unknown image/);
  } finally { await deck.close(); }
});

test('a reply that reopens a request that the assistant has not answered shows the images of the request with the next read', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const png = pngImage(40, 30);
    const uploaded = await deck.post('/attachments', { name: 'reference.png', mime_type: 'image/png', data: png.toString('base64') });
    assert.equal(uploaded.status, 201, uploaded.body.toString());
    const { attachment } = JSON.parse(uploaded.body);
    const added = await deck.post('/comments', { target: 'deck', text: 'Put this screenshot on the last slide', attachments: [attachment.id] });
    assert.equal(added.status, 201, added.body.toString());
    const comment = JSON.parse(added.body).comment;
    // The user resolves the request before the assistant reads it, then reopens it with a reply: the assistant has seen neither.
    const resolved = await deck.post(`/comments/${comment.id}`, { action: 'resolve' });
    assert.equal(resolved.status, 200, resolved.body.toString());
    const reopened = await deck.post(`/comments/${comment.id}`, { action: 'reopen', text: 'Use it after all', version: comment.version });
    assert.equal(reopened.status, 200, reopened.body.toString());
    const read = await deck.client.callTool({ name: 'list_review_comments', arguments: { deck_id: deck.deck_id } });
    assert.ok(!read.isError, JSON.stringify(read.content).slice(0, 300));
    const listed = JSON.parse(read.content[0].text);
    assert.deepEqual(listed.comments.map(item => item.thread.length), [2]);
    assert.deepEqual(listed.images?.map(image => image.attachment_id), [attachment.id]);
    assert.deepEqual(read.content.slice(1).map(item => [item.type, Buffer.from(item.data, 'base64').equals(png)]), [['image', true]]);
    // Once the assistant has answered the comment, it saw the image with the request: a reply that reopens the comment does not show it again.
    await deck.call('update_review_comments', { deck_id: deck.deck_id, updates: [{ comment_id: comment.id, version: listed.comments[0].version, status: 'addressed', note: 'Placed it on the last slide' }] });
    const answered = (await deck.read('/comments')).comments.find(item => item.id === comment.id);
    const replied = await deck.post(`/comments/${comment.id}`, { action: 'reopen', text: 'Make it larger', version: answered.version });
    assert.equal(replied.status, 200, replied.body.toString());
    const later = await deck.client.callTool({ name: 'list_review_comments', arguments: { deck_id: deck.deck_id } });
    const laterListed = JSON.parse(later.content[0].text);
    assert.deepEqual([laterListed.comments.map(item => item.thread.length), laterListed.images, later.content.length], [[4], undefined, 1]);
  } finally { await deck.close(); }
});

test('an SVG image is registered for add_asset when the core keeps it as a vector, and as its PNG preview for add_picture otherwise', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const preview = pngImage(64, 48);
    const upload = async (name, svg) => {
      const response = await deck.post('/attachments', { name, mime_type: 'image/svg+xml', data: Buffer.from(svg).toString('base64'), preview: { mime_type: 'image/png', data: preview.toString('base64') } });
      assert.equal(response.status, 201, response.body.toString());
      return JSON.parse(response.body).attachment;
    };
    // The core keeps a bounded set of SVG elements: a rect, but not a style element.
    const plain = await upload('plain.svg', '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><rect width="64" height="48" fill="#2266aa"/></svg>');
    const styled = await upload('styled.svg', '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><style>rect{fill:#2266aa}</style><rect width="64" height="48"/></svg>');
    const png = await deck.post('/attachments', { name: 'shot.png', mime_type: 'image/png', data: pngImage(40, 30).toString('base64') });
    assert.equal(png.status, 201, png.body.toString());
    const shot = JSON.parse(png.body).attachment;
    assert.equal((await deck.post('/comments', { target: 'deck', text: 'Put these on the last slide', attachments: [plain.id, styled.id, shot.id] })).status, 201);
    // The core reads no document type declaration, which drawing programs often write before the root, and a document that it cannot read
    // as XML is refused as its content is: such an image goes as its PNG preview too, and the others of the call are registered.
    const declared = await upload('declared.svg', '<!DOCTYPE svg PUBLIC "-//W3C//DTD SVG 1.1//EN" "http://www.w3.org/Graphics/SVG/1.1/DTD/svg11.dtd"><svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><rect width="64" height="48" fill="#2266aa"/></svg>');
    const entity = await upload('entity.svg', '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><title>Logo&nbsp;mark</title><rect width="64" height="48" fill="#2266aa"/></svg>');
    assert.equal((await deck.post('/comments', { target: 'deck', text: 'And these', attachments: [declared.id, entity.id] })).status, 201);
    const registered = await deck.call('register_review_attachments', { deck_id: deck.deck_id, attachment_ids: [plain.id, styled.id, shot.id, declared.id, entity.id] });
    assert.deepEqual(registered.assets.map(asset => [asset.attachment_id, asset.format, asset.place_with, asset.source_mime_type]),
      [[plain.id, 'svg', 'add_asset', undefined], [styled.id, 'png', 'add_picture', 'image/svg+xml'], [shot.id, 'png', 'add_picture', undefined],
        [declared.id, 'png', 'add_picture', 'image/svg+xml'], [entity.id, 'png', 'add_picture', 'image/svg+xml']]);
    assert.deepEqual([registered.assets[1].width, registered.assets[1].height], [64, 48]);
    assert.match(registered.next_action, /place_with/);
    // Each asset goes in the deck with the tool that its place_with names.
    const slide_id = (await deck.read('/layout')).slides.at(-1).id;
    const { revision } = await deck.call('get_deck_summary', { deck_id: deck.deck_id });
    const vector = await deck.call('add_asset', { deck_id: deck.deck_id, expected_revision: revision, slide_id, id: 'review-plain', alt: 'Plain drawing', size: 120, asset_id: registered.assets[0].asset_id });
    const raster = await deck.call('add_picture', { deck_id: deck.deck_id, expected_revision: vector.revision, slide_id, id: 'review-styled', alt: 'Styled drawing', asset_id: registered.assets[1].asset_id, frame: { x: 400, y: 200, width: 128, height: 96 }, fit: 'contain' });
    assert.equal(raster.revision, vector.revision + 1);
    // add_picture takes PNG and JPEG only: an SVG asset is refused there.
    assert.match(await deck.refusal('add_picture', { deck_id: deck.deck_id, expected_revision: raster.revision, slide_id, id: 'review-wrong', alt: 'Wrong tool', asset_id: registered.assets[0].asset_id }), /image\/png|PNG/);
  } finally { await deck.close(); }
});

test('a read of many small images with long names stays within 4 MiB, the entries that name them counted', { timeout: 180000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    // 200 requests with three small images each, every name 120 emoji: the entry of each image in images weighs about a tenth of the image.
    const name = `${'😀'.repeat(REVIEW_LIMITS.attachment_name - 4)}.png`;
    const ids = [];
    for (let index = 0; index < REVIEW_LIMITS.comments; index += 1) {
      const uploaded = await Promise.all([0, 1, 2].map(async () => {
        const response = await deck.post('/attachments', { name, mime_type: 'image/png', data: pngImage(37, 38, true).toString('base64') });
        assert.equal(response.status, 201, response.body.toString());
        return JSON.parse(response.body).attachment.id;
      }));
      ids.push(...uploaded);
      const added = await deck.post('/comments', { target: 'deck', text: `Synthetic request ${index + 1}`, attachments: uploaded });
      assert.equal(added.status, 201, added.body.toString());
    }
    const read = await deck.client.callTool({ name: 'list_review_comments', arguments: { deck_id: deck.deck_id } });
    assert.ok(!read.isError, JSON.stringify(read.content).slice(0, 300));
    const listed = JSON.parse(read.content[0].text);
    assert.equal(listed.comments.length, REVIEW_LIMITS.comments);
    // As many as fit are shown, and the rest are named, to see with get_review_attachments.
    assert.ok(listed.images.length > 400 && listed.attachments_not_shown.length > 0, `${listed.images.length} shown, ${listed.attachments_not_shown?.length} not`);
    assert.deepEqual([...listed.images.map(image => image.attachment_id), ...listed.attachments_not_shown].sort(), [...ids].sort());
    assert.equal(listed.images[0].name, name);
    assert.equal(read.content.length, 1 + listed.images.length);
    assert.ok(Buffer.byteLength(JSON.stringify(read.content)) <= 4 * 1048576);
  } finally { await deck.close(); }
});

test('page images follow the revision of the deck, and a closed deck ends its review', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck();
  try {
    const state = await deck.read('');
    const png = [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a];
    const first = await deck.api(`/pages/0?hash=${state.hash}`);
    assert.equal(first.status, 200);
    assert.equal(first.headers['content-type'], 'image/png');
    assert.deepEqual([...first.body.subarray(0, 8)], png);
    for (let index = 1; index < state.slide_count; index += 1) assert.equal((await deck.api(`/pages/${index}?hash=${state.hash}`)).status, 200, `page ${index}`);
    assert.equal((await deck.api(`/pages/${state.slide_count}?hash=${state.hash}`)).status, 404);
    assert.equal((await deck.api('/pages/0?hash=0123')).status, 409);

    const layout = await deck.read('/layout');
    const early = await deck.comment({ slide_id: layout.slides[0].id, text: 'Synthetic request' });
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: state.revision, expected_hash: state.hash, operations: [{ op: 'set_rich_text', slide_id: layout.slides[0].id, id: 'headline', paragraphs: [{ runs: [{ text: 'A synthetic headline after review' }] }] }] });
    const next = await deck.read('');
    assert.equal(next.revision, state.revision + 1);
    assert.notEqual(next.hash, state.hash);
    // A request edited after the deck changed is of the new revision; the comment still says when it was first made.
    const edited = JSON.parse((await deck.post(`/comments/${early.id}`, { action: 'edit', text: 'Synthetic request, edited', version: early.version })).body).comment;
    assert.deepEqual([edited.thread.length, edited.thread[0].text, edited.thread[0].revision, edited.created_revision], [1, 'Synthetic request, edited', next.revision, state.revision]);
    assert.equal((await deck.api(`/pages/0?hash=${state.hash}`)).status, 409, 'an image of the old revision is not served');
    const second = await deck.api(`/pages/0?hash=${next.hash}`);
    assert.equal(second.status, 200);
    assert.ok(!second.body.equals(first.body), 'the new revision is rendered again');
    assert.equal((await deck.read('/layout')).slides[0].elements.find(item => item.id === 'headline').label, 'A synthetic headline after review');

    const waiting = deck.client.callTool({ name: 'wait_for_review', arguments: { deck_id: deck.deck_id, timeout_seconds: 60 } });
    await until(async () => (await deck.read('')).ai_waiting, 'the wait');
    await deck.call('close_deck', { deck_id: deck.deck_id });
    const ended = await waiting;
    assert.equal(ended.isError, true);
    assert.match(ended.content[0].text, /closed/);
    assert.equal((await deck.api('')).status, 404);
  } finally { await deck.close(); }
});

test('the image that the page keeps of a slide that an edit left as it was is the image that the core draws of it', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  try {
    const state = await deck.read('');
    assert.ok(state.slide_count >= 3);
    const before = [];
    for (let index = 0; index < state.slide_count; index += 1) {
      const response = await deck.api(`/pages/${index}?hash=${state.hash}`);
      assert.equal(response.status, 200, `page ${index}`);
      before.push(response.body);
    }
    const layout = await deck.read('/layout');
    await deck.call('apply_operations', { deck_id: deck.deck_id, expected_revision: state.revision, expected_hash: state.hash, operations: [{ op: 'set_rich_text', slide_id: layout.slides[0].id, id: 'headline', paragraphs: [{ runs: [{ text: 'A synthetic headline after review' }] }] }] });
    const next = await deck.read('');
    const changed = await deck.read('/layout');
    assert.notEqual(changed.slides[0].fingerprint, layout.slides[0].fingerprint);
    // What the core draws of one page of the new revision, alone and with the options of the page.
    const fresh = async index => {
      const result = await deck.client.callTool({ name: 'preview_presentation', arguments: { deck_id: deck.deck_id, detail: 'full', options: { page_indices: [index], ...REVIEW_PREVIEW } } });
      assert.ok(!result.isError, JSON.stringify(result.content).slice(0, 300));
      return Buffer.from(result.content.find(item => item.type === 'image').data, 'base64');
    };
    for (let index = 0; index < state.slide_count; index += 1) {
      const response = await deck.api(`/pages/${index}?hash=${next.hash}`);
      assert.equal(response.status, 200, `page ${index}`);
      // The slides after the first keep their fingerprint and with it their image, which is what a fresh render of the new revision gives.
      if (index > 0) {
        assert.equal(changed.slides[index].fingerprint, layout.slides[index].fingerprint, `page ${index}`);
        assert.ok(response.body.equals(before[index]), `page ${index} keeps its image`);
      } else assert.ok(!response.body.equals(before[0]), 'the edited slide is drawn again');
      if (index < 3) assert.ok(response.body.equals(await fresh(index)), `page ${index} is what the core draws now`);
    }
  } finally { await deck.close(); }
});

test('a slide that the core cannot draw leaves the other slides of its batch visible', { timeout: 120000 }, async () => {
  const plain = index => ({ id: `page-${index}`, title: `Synthetic page ${index + 1}`, background: 'FFFFFF', notes: '', elements: [{ type: 'rect', id: `box-${index}`, x: 100, y: 100, width: 300, height: 200, fill: '1976D2' }] });
  // The axis labels of this synthetic chart do not fit its frame: the core refuses to draw its slide, and any batch of pages that holds it.
  const crowded = { id: 'page-crowded', title: 'Synthetic crowded chart', background: 'FFFFFF', notes: '', elements: [{ type: 'chart', id: 'crowded-chart', x: 20, y: 20, width: 160, height: 120, kind: 'column',
    categories: ['Provided'], series: [{ name: 'Synthetic fixture', values: [41172], color: '1976D2' }], options: { primary_axis: { number_format: '0.000000000000' } } }] };
  const deck = await reviewedDeck({ outputDirectory: false, create: async session => {
    const { deck_id } = await session.call('create_presentation', { title: 'Synthetic deck with a crowded chart' });
    const value = await session.call('get_deck', { deck_id });
    value.slides = [plain(0), plain(1), crowded, plain(3), plain(4)];
    const { revision } = await session.call('get_deck_summary', { deck_id });
    await session.call('replace_deck', { deck_id, expected_revision: revision, deck: value });
    return { deck_id };
  } });
  try {
    const state = await deck.read('');
    assert.equal(state.slide_count, 5);
    assert.equal((await deck.api(`/pages/0?hash=${state.hash}`)).status, 200, 'a slide drawn with the crowded one');
    const failed = await deck.api(`/pages/2?hash=${state.hash}`);
    assert.equal(failed.status, 500);
    assert.match(JSON.parse(failed.body).error, /crowded-chart: chart axis labels do not fit/);
    for (const index of [1, 3, 4]) assert.equal((await deck.api(`/pages/${index}?hash=${state.hash}`)).status, 200, `page ${index}`);
    // The slide is drawn again, alone, when the page asks again.
    assert.equal((await deck.api(`/pages/2?hash=${state.hash}`)).status, 500);
  } finally { await deck.close(); }
});

// A review service without the MCP server, for a synthetic deck of empty slides (one unless the test asks for more) whose renders wait
// until they are aborted, unless the test gives its own render. change() stands for an edit of the assistant that changes what every
// slide shows: a new revision and hash, and a new background of each slide, so that no image of the revision before it is kept (an
// image belongs to what its slide shows, not to the revision). parts, when given, offers part presets as tools/mcp.mjs does.
function stubReview(render, { slides = 1, parts, outputDirectory, clock } = {}) {
  const summary = { title: 'Synthetic deck', revision: 1, hash: 'a'.repeat(64), width: 1280, height: 720, slide_count: slides };
  const document = { revision: 1, hash: summary.hash, deck: { title: summary.title, width: 1280, height: 720,
    slides: Array.from({ length: slides }, (_unused, index) => ({ id: `page-${index + 1}`, title: 'Synthetic page', elements: [] })) } };
  const change = () => {
    summary.revision += 1;
    summary.hash = summary.revision.toString(16).padStart(64, '0');
    Object.assign(document, { revision: summary.revision, hash: summary.hash });
    for (const slide of document.deck.slides) slide.background = summary.revision.toString(16).padStart(6, '0');
  };
  const state = { closed: new Set(), renders: [] };
  const service = createReviewService({
    outputDirectory,
    deck: deck_id => (state.closed.has(deck_id) ? undefined : { summary: () => summary, document: () => structuredClone(document) }),
    render: render ?? ((_document, _pages, signal) => new Promise((_resolve, reject) => {
      state.renders.push(signal);
      signal.addEventListener('abort', () => reject(new Error('Operation cancelled')), { once: true });
    })),
    parts,
    ...(clock ? { clock } : {}),
  });
  const headers = url => ({ Host: url.host, 'X-AISlide-Review-Token': url.hash.slice('#token='.length) });
  return { service, state, summary, headers, change };
}

test('a part sample that the core cannot draw leaves the others of its category, and a busy core is asked again later', { timeout: 30000 }, async () => {
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jg7EAAAAASUVORK5CYII=';
  const presets = ['demo/one', 'demo/broken', 'demo/two', 'demo/three', 'demo/four', 'other/one']
    .map(id => ({ id, name: id, category: id.split('/')[0], category_name: 'Synthetic', family: 'Diagrams', example: {} }));
  const drawn = [];
  let reads = 0;
  let busy = false;
  const { service, headers } = stubReview(undefined, { parts: {
    catalog: async () => { reads += 1; return { presets }; },
    render: async batch => {
      drawn.push(batch.map(preset => preset.id));
      if (busy) throw Object.assign(new Error('Core is busy'), { name: 'BusyTimeoutError' });
      if (batch.some(preset => preset.id === 'demo/broken')) throw new Error('PART_INVALID: this part cannot be drawn');
      return { images: batch.map(() => ({ base64: png, mime_type: 'image/png', width: 1, height: 1 })), pages: batch.map((_preset, page_index) => ({ page_index, image_index: page_index })) };
    },
  } });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const get = path => http(`${url.origin}/api/decks/${deck_id}${path}`, { headers: headers(url) });
    assert.equal((await get('/parts/demo/two')).status, 200);
    // The category is drawn in batches of four. The core refuses a batch with a preset that it cannot draw, so the batch is split until that
    // preset goes alone.
    assert.deepEqual(drawn, [['demo/one', 'demo/broken', 'demo/two', 'demo/three'], ['demo/one', 'demo/broken'], ['demo/one'], ['demo/broken'], ['demo/two', 'demo/three'], ['demo/four']]);
    const broken = await get('/parts/demo/broken');
    assert.equal(broken.status, 500);
    assert.match(JSON.parse(broken.body).error, /cannot be drawn/);
    for (const id of ['demo/one', 'demo/three', 'demo/four']) assert.equal((await get(`/parts/${id}`)).status, 200, id);
    assert.equal(drawn.length, 6, 'the samples and the failure are kept');
    assert.equal(reads, 1, 'the catalog is read once');
    // A busy core is no failure of the preset: the request is answered 503, and the next one draws it again.
    busy = true;
    assert.equal((await get('/parts/other/one')).status, 503);
    busy = false;
    assert.equal((await get('/parts/other/one')).status, 200);
    assert.deepEqual(drawn.slice(6), [['other/one'], ['other/one']]);
  } finally { service.close(); }
});

test('a part sample drawn before a later batch of its category runs out of time is served, and the rest is drawn on the next request', { timeout: 30000 }, async () => {
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jg7EAAAAASUVORK5CYII=';
  const presets = ['demo/a', 'demo/b', 'demo/c', 'demo/d', 'demo/e']
    .map(id => ({ id, name: id, category: 'demo', category_name: 'Synthetic', family: 'Diagrams', example: {} }));
  const drawn = [];
  let late = true;
  const { service, headers } = stubReview(undefined, { parts: {
    catalog: async () => ({ presets }),
    render: async batch => {
      drawn.push(batch.map(preset => preset.id));
      if (late && batch[0].id === 'demo/e') throw Object.assign(new Error('The core stayed busy and timed out'), { name: 'BusyTimeoutError' });
      return { images: batch.map(() => ({ base64: png, mime_type: 'image/png', width: 1, height: 1 })), pages: batch.map((_preset, page_index) => ({ page_index, image_index: page_index })) };
    },
  } });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const get = path => http(`${url.origin}/api/decks/${deck_id}${path}`, { headers: headers(url) });
    // The request draws the whole category, four presets to a batch: the first batch holds the preset asked for, and the second runs out of
    // time after it.
    assert.equal((await get('/parts/demo/a')).status, 200, 'the sample drawn before the batch that failed is served');
    assert.deepEqual(drawn, [['demo/a', 'demo/b', 'demo/c', 'demo/d'], ['demo/e']]);
    for (const id of ['demo/b', 'demo/c', 'demo/d']) assert.equal((await get(`/parts/${id}`)).status, 200, id);
    assert.equal(drawn.length, 2, 'the samples drawn are kept');
    // The preset of the batch that ran out of time has not failed: it is answered 503, and drawn alone on a later request.
    assert.equal((await get('/parts/demo/e')).status, 503);
    late = false;
    assert.equal((await get('/parts/demo/e')).status, 200);
    assert.deepEqual(drawn.slice(2), [['demo/e'], ['demo/e']]);
  } finally { service.close(); }
});

test('an answer whose call is cancelled while the catalog is read records nothing, and the read goes on for the page', { timeout: 30000 }, async () => {
  const presets = ['flow/balanced', 'cycle/balanced'].map(id => ({ id, name: id, category: id.split('/')[0], category_name: 'Synthetic', family: 'Diagrams', example: {} }));
  let reads = 0;
  let release;
  const { service, headers } = stubReview(undefined, { parts: {
    catalog: () => { reads += 1; return new Promise(resolve => { release = () => resolve({ presets }); }); },
    render: async () => { throw new Error('No sample is drawn here'); },
  } });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const post = value => http(`${url.origin}/api/decks/${deck_id}/comments`, { method: 'POST', body: JSON.stringify(value), headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    assert.equal((await post({ target: 'deck', text: 'Suggest parts' })).status, 201);
    const answer = { comment_id: 'c1', version: 1, status: 'needs_user', note: 'Two candidates', suggestions: [{ preset_id: 'flow/balanced', reason: 'Ordered steps' }] };
    // The call is cancelled while it waits for the catalog, which the page waits for too.
    const call = new AbortController();
    const cancelled = service.update(deck_id, [answer], { signal: call.signal });
    const listing = http(`${url.origin}/api/decks/${deck_id}/parts`, { headers: headers(url) });
    await until(() => release, 'the read of the catalog');
    call.abort();
    release();
    await assert.rejects(cancelled, /cancelled/);
    assert.equal((await listing).status, 200, 'the read goes on for the page');
    let [comment] = service.list(deck_id, { status: 'all' }).comments;
    assert.deepEqual([comment.status, comment.version, comment.thread.length], ['open', 1, 1], 'nothing is recorded');
    // A retry with the same version records the answer once.
    assert.equal((await service.update(deck_id, [answer])).updated, 1);
    [comment] = service.list(deck_id, { status: 'all' }).comments;
    assert.deepEqual([comment.status, comment.thread.length], ['needs_user', 2]);
    assert.deepEqual(comment.thread[1].suggestions.map(item => item.preset_id), ['flow/balanced']);
    assert.equal(reads, 1, 'the catalog is read once');
  } finally { service.close(); }
});

test('without part presets the page is told so, and requests and answers that carry presets are refused', { timeout: 30000 }, async () => {
  const { service, headers } = stubReview();
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const listed = await http(`${url.origin}/api/decks/${deck_id}/parts`, { headers: headers(url) });
    assert.deepEqual([listed.status, JSON.parse(listed.body).code], [404, 'parts_unavailable']);
    const post = value => http(`${url.origin}/api/decks/${deck_id}/comments`, { method: 'POST', body: JSON.stringify(value), headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    const refused = await post({ target: 'deck', text: 'Use this part', parts: ['flow/balanced'] });
    assert.deepEqual([refused.status, JSON.parse(refused.body).code], [404, 'parts_unavailable']);
    assert.equal((await post({ target: 'deck', text: 'Suggest parts', parts: [] })).status, 201, 'no presets need no catalog');
    await assert.rejects(service.update(deck_id, [{ comment_id: 'c1', version: 1, status: 'needs_user', note: 'Two candidates', suggestions: [{ preset_id: 'flow/balanced', reason: 'Ordered steps' }] }]), /not offered/);
  } finally { service.close(); }
});

test('a first request carries up to three images, uploaded as PNG, JPEG or SVG with a preview, saved with the comment and deleted with it', { timeout: 30000 }, async () => {
  const directory = await realpath(await mkdtemp(join(tmpdir(), 'aislide-review-')));
  let time = 0;
  const { service, headers } = stubReview(undefined, { outputDirectory: directory, clock: () => time });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const api = (path, options = {}) => http(`${url.origin}/api/decks/${deck_id}${path}`, { ...options, headers: { ...headers(url), ...options.headers } });
    const post = (path, value) => api(path, { method: 'POST', body: JSON.stringify(value), headers: { Origin: url.origin, 'Content-Type': 'application/json' } });
    const outcome = async reply => {
      const response = await reply;
      return [response.status, JSON.parse(response.body).code];
    };
    const upload = async value => {
      const response = await post('/attachments', value);
      assert.equal(response.status, 201, response.body.toString());
      return JSON.parse(response.body).attachment;
    };
    const png = pngImage(40, 30);
    const preview = pngImage(64, 48);
    const svg = Buffer.from('<?xml version="1.0"?>\n<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><rect width="64" height="48"/></svg>');
    const withPreview = data => ({ mime_type: 'image/svg+xml', data, preview: { mime_type: 'image/png', data: preview.toString('base64') } });

    // An upload keeps the name of the file, not its folder, and the size that its header gives.
    const shot = await upload({ name: 'C:\\Users\\someone\\shot.png', mime_type: 'image/png', data: png.toString('base64') });
    const { id: shotId, ...shotSummary } = shot;
    assert.match(shotId, /^a[0-9a-f]{16}$/);
    assert.deepEqual(shotSummary, { name: 'shot.png', mime_type: 'image/png', width: 40, height: 30, byte_length: png.length });
    const photo = await upload({ name: 'photo.jpg', mime_type: 'image/jpeg', data: jpegHeader(32, 16).toString('base64') });
    assert.deepEqual([photo.mime_type, photo.width, photo.height], ['image/jpeg', 32, 16]);
    const drawing = await upload({ name: 'drawing.svg', ...withPreview(svg.toString('base64')) });
    assert.deepEqual([drawing.mime_type, drawing.width, drawing.height, drawing.byte_length], ['image/svg+xml', 64, 48, svg.length]);
    // An SVG image whose root has a prefix bound to the SVG namespace, as the page reads it, is taken too.
    const prefixed = await upload({ name: 'prefixed.svg', ...withPreview(Buffer.from('<s:svg xmlns:s="http://www.w3.org/2000/svg" viewBox="0 0 64 48"><s:rect width="64" height="48"/></s:svg>').toString('base64')) });
    assert.equal(prefixed.mime_type, 'image/svg+xml');
    assert.equal((await post(`/attachments/${prefixed.id}`, { action: 'discard' })).status, 200);
    // The page sees an image as it was uploaded, and an SVG image as its preview only.
    const served = await api(`/attachments/${shot.id}`);
    assert.deepEqual([served.status, served.headers['content-type'], served.body.equals(png)], [200, 'image/png', true]);
    const shown = await api(`/attachments/${drawing.id}`);
    assert.deepEqual([shown.status, shown.headers['content-type'], shown.body.equals(preview)], [200, 'image/png', true]);
    for (const [value, expected] of [
      [{ name: 'a.gif', mime_type: 'image/gif', data: png.toString('base64') }, [415, 'attachment_invalid']],
      [{ name: 'a.jpg', mime_type: 'image/jpeg', data: png.toString('base64') }, [400, 'attachment_invalid']],
      [{ name: 'wide.png', mime_type: 'image/png', data: pngImage(REVIEW_LIMITS.attachment_dimension + 1, 1).toString('base64') }, [400, 'attachment_invalid']],
      [{ name: 'a.png', mime_type: 'image/png', data: 'not base64!' }, [400, 'attachment_invalid']],
      [{ name: 'big.png', mime_type: 'image/png', data: Buffer.alloc(REVIEW_LIMITS.attachment_bytes + 3).toString('base64') }, [413, 'attachment_invalid']],
      [{ name: 'a.png', mime_type: 'image/png', data: png.toString('base64'), preview: { mime_type: 'image/png', data: png.toString('base64') } }, [400, 'attachment_invalid']],
      [{ name: 'a.svg', mime_type: 'image/svg+xml', data: svg.toString('base64') }, [400, 'attachment_invalid']],
      [{ name: 'a.svg', ...withPreview(Buffer.from('<!DOCTYPE svg [<!ENTITY a "x">]><svg/>').toString('base64')) }, [400, 'attachment_invalid']],
      [{ name: 'a.svg', ...withPreview(Buffer.from('<html></html>').toString('base64')) }, [400, 'attachment_invalid']],
      [{ name: 'a.png', mime_type: 'image/png', data: png.toString('base64'), extra: true }, [400, undefined]],
    ]) assert.deepEqual(await outcome(post('/attachments', value)), expected, JSON.stringify(value).slice(0, 120));

    // A comment names the images uploaded for it, at most three; they are its own from then on.
    const absent = 'a0123456789abcdef';
    assert.deepEqual(await outcome(post('/comments', { target: 'deck', text: 'Too many', attachments: [shot.id, photo.id, drawing.id, absent] })), [400, undefined]);
    const gone = await post('/comments', { target: 'deck', text: 'Gone', attachments: [shot.id, absent] });
    assert.deepEqual([gone.status, JSON.parse(gone.body).code, JSON.parse(gone.body).missing], [409, 'attachment_gone', [absent]]);
    const added = await post('/comments', { target: 'deck', text: 'Follow the screenshot and use the drawing', attachments: [shot.id, photo.id, drawing.id] });
    assert.equal(added.status, 201, added.body.toString());
    const comment = JSON.parse(added.body).comment;
    assert.deepEqual(comment.thread[0].attachments.map(image => [image.id, image.name]), [[shot.id, 'shot.png'], [photo.id, 'photo.jpg'], [drawing.id, 'drawing.svg']]);
    const taken = await post('/comments', { target: 'deck', text: 'The same image again', attachments: [shot.id] });
    assert.deepEqual([taken.status, JSON.parse(taken.body).missing], [409, [shot.id]]);
    assert.deepEqual(await outcome(post(`/attachments/${shot.id}`, { action: 'discard' })), [409, 'attachment_bound']);
    // With an output folder, the files of the images go to aislide-review/<deck_id>/, and the comment file names them.
    const file = name => readFile(join(directory, 'aislide-review', deck_id, name)).catch(() => undefined);
    await until(async () => (await file(`${drawing.id}.preview.png`)) !== undefined, 'the image files');
    assert.deepEqual([(await file(`${shot.id}.png`)).equals(png), (await file(`${photo.id}.jpg`)).equals(jpegHeader(32, 16)), (await file(`${drawing.id}.svg`)).equals(svg)], [true, true, true]);
    await until(async () => {
      try { return JSON.parse(await readFile(join(directory, 'aislide-review', `${deck_id}.json`), 'utf8')).comments[0]?.thread[0].attachments?.length === 3; }
      catch { return false; }
    }, 'the images in the comment file');

    // The assistant sees the images of a first request with the read that marks it seen, once; an SVG image as its preview.
    const first = service.list(deck_id);
    assert.deepEqual(first[REVIEW_ATTACHMENTS], [shot.id, photo.id, drawing.id]);
    assert.deepEqual(first.comments[0].thread[0].attachments.map(image => [image.attachment_id, image.name]), [[shot.id, 'shot.png'], [photo.id, 'photo.jpg'], [drawing.id, 'drawing.svg']]);
    assert.equal(service.list(deck_id)[REVIEW_ATTACHMENTS], undefined);
    const [image] = service.attachmentImages(deck_id, [drawing.id]);
    assert.deepEqual([image.mime_type, image.source_mime_type, image.width, image.height, image.bytes.equals(preview)], ['image/png', 'image/svg+xml', 64, 48, true]);
    const [source] = service.attachmentSources(deck_id, [drawing.id]);
    assert.deepEqual([source.mime_type, source.bytes.equals(svg)], ['image/svg+xml', true]);

    // An edit of the request changes its images: those that it no longer names are deleted with their files. An image waiting for a
    // comment is not the assistant's to see.
    const later = await upload({ name: 'later.png', mime_type: 'image/png', data: pngImage(8, 8).toString('base64') });
    assert.throws(() => service.attachmentImages(deck_id, [later.id]), /Unknown image/);
    const edited = await post(`/comments/${comment.id}`, { action: 'edit', text: 'Follow the screenshot, with this one', version: comment.version, attachments: [shot.id, later.id, shot.id] });
    assert.equal(edited.status, 200, edited.body.toString());
    const now = JSON.parse(edited.body).comment;
    assert.deepEqual(now.thread[0].attachments.map(item => item.id), [shot.id, later.id]);
    assert.deepEqual(await outcome(api(`/attachments/${photo.id}`)), [404, 'attachment_gone']);
    await until(async () => (await file(`${drawing.id}.svg`)) === undefined && (await file(`${later.id}.png`)) !== undefined, 'the files after the edit');
    assert.deepEqual([await file(`${photo.id}.jpg`), await file(`${drawing.id}.preview.png`)], [undefined, undefined]);
    assert.deepEqual(service.list(deck_id)[REVIEW_ATTACHMENTS], [shot.id, later.id], 'the edited request is read anew');

    // An image that the user takes away before the comment is saved is dropped.
    const dropped = await upload({ name: 'dropped.png', mime_type: 'image/png', data: png.toString('base64') });
    assert.deepEqual(JSON.parse((await post(`/attachments/${dropped.id}`, { action: 'discard' })).body), { discarded: true });
    assert.deepEqual(JSON.parse((await post(`/attachments/${dropped.id}`, { action: 'discard' })).body), { discarded: false });
    assert.deepEqual(await outcome(api(`/attachments/${dropped.id}`)), [404, 'attachment_gone']);

    // Once the assistant has answered, the request keeps its images, and a reply or a later request carries none.
    await service.update(deck_id, [{ comment_id: comment.id, version: now.version, status: 'addressed', note: 'Followed the screenshot' }]);
    const another = await upload({ name: 'another.png', mime_type: 'image/png', data: png.toString('base64') });
    assert.deepEqual(await outcome(post(`/comments/${comment.id}`, { action: 'reopen', text: 'And this one', version: now.version, attachments: [another.id] })), [400, 'attachments_closed']);
    const reopened = JSON.parse((await post(`/comments/${comment.id}`, { action: 'reopen', text: 'Once more', version: now.version })).body).comment;
    assert.deepEqual(await outcome(post(`/comments/${comment.id}`, { action: 'edit', text: 'Once more, with an image', version: reopened.version, attachments: [another.id] })), [400, 'attachments_closed']);
    assert.deepEqual(reopened.thread[0].attachments.map(item => item.id), [shot.id, later.id]);

    // Deleting the comment deletes its images and their files.
    assert.equal((await post(`/comments/${comment.id}`, { action: 'delete' })).status, 200);
    assert.deepEqual(await outcome(api(`/attachments/${shot.id}`)), [404, 'attachment_gone']);
    await until(async () => (await file(`${shot.id}.png`)) === undefined && (await file(`${later.id}.png`)) === undefined, 'the files of the deleted comment');

    // At most pending_attachments images wait for a comment: the oldest that no open page holds gives way to a new upload (minutes go by
    // between the uploads here; the holds are tried on their own below).
    const pending = [];
    for (let index = 0; index <= REVIEW_LIMITS.pending_attachments; index += 1) {
      time += 4 * 60 * 1000;
      pending.push(await upload({ name: `p${index}.png`, mime_type: 'image/png', data: png.toString('base64') }));
    }
    assert.deepEqual(await outcome(api(`/attachments/${pending[0].id}`)), [404, 'attachment_gone']);
    assert.equal((await api(`/attachments/${pending[1].id}`)).status, 200);
  } finally {
    service.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test('a waiting image that a form of an open page holds does not give way to an upload of another tab', { timeout: 30000 }, async () => {
  let time = 0;
  const { service, headers } = stubReview(undefined, { clock: () => time });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const api = (path, options = {}) => http(`${url.origin}/api/decks/${deck_id}${path}`, { ...options, headers: { ...headers(url), ...options.headers } });
    const upload = async name => {
      const response = await api('/attachments', { method: 'POST', body: JSON.stringify({ name, mime_type: 'image/png', data: pngImage(8, 8).toString('base64') }), headers: { Origin: url.origin, 'Content-Type': 'application/json' } });
      return { status: response.status, ...JSON.parse(response.body) };
    };
    const kept = async images => Promise.all(images.map(async image => (await api(`/attachments/${image.id}`)).status === 200));
    // Two tabs upload as many images as may wait: the form that uploads an image holds it from the start, so another upload is refused,
    // with a word that the page shows, and takes no image away.
    const images = [];
    for (let index = 0; index < REVIEW_LIMITS.pending_attachments; index += 1) images.push((await upload(`p${index}.png`)).attachment);
    const refused = await upload('early.png');
    assert.deepEqual([refused.status, refused.code], [409, 'attachments_waiting']);
    assert.deepEqual(await kept(images), images.map(() => true));
    // The first tab stays open and names the images of its forms in each read of the state; the second was closed and names nothing.
    const open = images.slice(0, 4);
    time += 2 * 60 * 1000;
    assert.equal((await api(`?holding=${open.map(image => image.id).join(',')}`)).status, 200);
    time += 2 * 60 * 1000;
    // An upload now takes the place of the oldest image that no page holds, not of the older ones that the open tab holds.
    const later = await upload('later.png');
    assert.equal(later.status, 201);
    assert.deepEqual(await kept(images), images.map((_image, index) => index !== 4));
    // A read that names an image holds it again; IDs that name no waiting image are passed over.
    assert.equal((await api(`?holding=nonsense,a0123456789abcdef,${images[5].id}`)).status, 200);
    assert.equal((await upload('last.png')).status, 201);
    assert.deepEqual(await kept(images.slice(5, 7)), [true, false]);
  } finally {
    service.close();
  }
});

test('an image file that cannot be written is tried again at the next change, and its error stays until it is written', { timeout: 30000 }, async () => {
  const directory = await realpath(await mkdtemp(join(tmpdir(), 'aislide-review-')));
  const { service, headers } = stubReview(undefined, { outputDirectory: directory });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const api = (path, options = {}) => http(`${url.origin}/api/decks/${deck_id}${path}`, { ...options, headers: { ...headers(url), ...options.headers } });
    const post = (path, value) => api(path, { method: 'POST', body: JSON.stringify(value), headers: { Origin: url.origin, 'Content-Type': 'application/json' } });
    const png = pngImage(40, 30);
    const added = async (text, name) => {
      const uploaded = await post('/attachments', { name, mime_type: 'image/png', data: png.toString('base64') });
      assert.equal(uploaded.status, 201, uploaded.body.toString());
      const { attachment } = JSON.parse(uploaded.body);
      return { attachment, place: join(directory, 'aislide-review', deck_id, `${attachment.id}.png`), add: async () => {
        const response = await post('/comments', { target: 'deck', text, attachments: [attachment.id] });
        assert.equal(response.status, 201, response.body.toString());
        return JSON.parse(response.body).comment;
      } };
    };
    const saveError = async () => JSON.parse((await api('')).body).save_error;
    const file = path => readFile(path).catch(() => undefined);
    // A folder in the place of the file of an image keeps the file from being written.
    const blocked = await added('Use the first image', 'first.png');
    await mkdir(blocked.place, { recursive: true });
    await blocked.add();
    await until(async () => (await saveError()) !== null, 'the error of the first image');
    // The file of a later image is written, and the error stays: the first file is still missing.
    const later = await added('Use the second image', 'second.png');
    const second = await later.add();
    await until(async () => (await file(later.place)) !== undefined, 'the file of the second image');
    assert.notEqual(await saveError(), null, 'the first file is still missing');
    // Once its place is free, the next change of the comments writes it, and the error goes.
    await rm(blocked.place, { recursive: true });
    assert.equal((await post(`/comments/${second.id}`, { action: 'resolve' })).status, 200);
    await until(async () => (await saveError()) === null, 'the error to go');
    assert.ok((await file(blocked.place)).equals(png));
  } finally {
    service.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test('the page reads an image file whose full path the user wrote, on this machine only and by its content', { timeout: 30000 }, async t => {
  const directory = await realpath(await mkdtemp(join(tmpdir(), 'aislide-files-')));
  const { service, headers } = stubReview();
  try {
    const deck_id = randomUUID();
    const opened = await service.open(deck_id);
    const url = new URL(opened.url);
    const read = path => http(`${url.origin}/api/decks/${deck_id}/files`, { method: 'POST', body: JSON.stringify({ path }), headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    const outcome = async path => {
      const response = await read(path);
      return [response.status, JSON.parse(response.body).code];
    };
    const files = {
      'logo.png': pngImage(4, 4),
      'photo.jpg': jpegHeader(32, 16),
      'motion.gif': Buffer.from('GIF89a\x01\x00\x01\x00\x00\x00\x00;', 'latin1'),
      'picture.webp': Buffer.concat([Buffer.from('RIFF'), Buffer.from([4, 0, 0, 0]), Buffer.from('WEBPVP8 ')]),
      'drawing.svg': Buffer.from(`${String.fromCharCode(0xfeff)}<!-- synthetic --><svg xmlns="http://www.w3.org/2000/svg"/>`),
      'named.png': Buffer.from('not an image'),
    };
    for (const [name, bytes] of Object.entries(files)) await writeFile(join(directory, name), bytes);
    for (const [name, type] of [['logo.png', 'image/png'], ['photo.jpg', 'image/jpeg'], ['motion.gif', 'image/gif'], ['picture.webp', 'image/webp'], ['drawing.svg', 'image/svg+xml']]) {
      const response = await read(join(directory, name));
      assert.deepEqual([response.status, response.headers['content-type'], response.body.equals(files[name])], [200, type, true], name);
    }
    // A path as Copy as path gives it, in quotes.
    assert.equal((await read(`"${join(directory, 'logo.png')}"`)).status, 200);
    // The content decides, not the name.
    assert.deepEqual(await outcome(join(directory, 'named.png')), [415, 'file_unreadable']);
    assert.deepEqual(await outcome(join(directory, 'missing.png')), [404, 'file_unreadable']);
    assert.deepEqual(await outcome(directory), [400, 'file_unreadable']);
    assert.deepEqual(await outcome('logo.png'), [400, 'file_unreadable']);
    assert.deepEqual(await outcome(''), [400, 'file_unreadable']);
    // The page reads in a request only the paths of the kind that the server reads, which the state of the page names: from the drive on
    // Windows, from the root elsewhere. A path of the other kind is not a full path here.
    const windows = process.platform === 'win32';
    assert.equal(opened.path_style, windows ? 'windows' : 'posix');
    assert.deepEqual(await outcome(windows ? '/Users/me/logo.png' : 'C:\\Pictures\\logo.png'), [400, 'file_unreadable']);
    // Network shares are not read.
    assert.deepEqual(await outcome('\\\\server\\share\\logo.png'), [403, 'file_unreadable']);
    assert.deepEqual(await outcome('//server/share/logo.png'), [403, 'file_unreadable']);
    // A link to a folder of this machine is followed: a junction on Windows, which takes no right to make, a symbolic link elsewhere.
    const folderLink = windows ? 'junction' : 'dir';
    await symlink(directory, join(directory, 'through'), folderLink);
    const through = await read(join(directory, 'through', 'logo.png'));
    assert.deepEqual([through.status, through.body.equals(files['logo.png'])], [200, true]);
    // Links that lead to each other end, as the system ends them.
    await symlink(join(directory, 'loop-b'), join(directory, 'loop-a'), folderLink);
    await symlink(join(directory, 'loop-a'), join(directory, 'loop-b'), folderLink);
    assert.deepEqual(await outcome(join(directory, 'loop-a', 'logo.png')), [400, 'file_unreadable']);
    // A link to a network share is refused before the system connects to the share, as it would to follow the link. A symbolic link on
    // Windows takes a right that an administrator has, as on the runners of CI.
    const linked = async (target, link, type) => {
      try { await symlink(target, link, type); return true; } catch (error) { if (error.code === 'EPERM') return false; throw error; }
    };
    const share = windows ? '\\\\aislide.invalid\\share' : '//aislide.invalid/share';
    if (await linked(share, join(directory, 'share'), 'dir')) {
      assert.deepEqual(await outcome(join(directory, 'share', 'logo.png')), [403, 'file_unreadable']);
      assert.ok(await linked(`${share}${windows ? '\\' : '/'}logo.png`, join(directory, 'remote.png'), 'file'));
      assert.deepEqual(await outcome(join(directory, 'remote.png')), [403, 'file_unreadable']);
      // A link written from the folder of the link.
      assert.ok(await linked('logo.png', join(directory, 'relative.png'), 'file'));
      assert.equal((await read(join(directory, 'relative.png'))).status, 200);
    } else t.diagnostic('No symbolic link can be made here: the links to a network share were not tried');
    await writeFile(join(directory, 'huge.png'), Buffer.concat([files['logo.png'], Buffer.alloc(REVIEW_LIMITS.file_bytes)]));
    assert.deepEqual(await outcome(join(directory, 'huge.png')), [413, 'file_unreadable']);
    await writeFile(join(directory, 'large.svg'), `<svg xmlns="http://www.w3.org/2000/svg"><!--${'x'.repeat(REVIEW_LIMITS.attachment_svg_bytes)}--></svg>`);
    assert.deepEqual(await outcome(join(directory, 'large.svg')), [413, 'file_unreadable']);
    const extra = await http(`${url.origin}/api/decks/${deck_id}/files`, { method: 'POST', body: JSON.stringify({ path: join(directory, 'logo.png'), name: 'x' }), headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    assert.equal(extra.status, 400);
  } finally {
    service.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test('a rebuild, and an undo or a redo over it, give the list of comments a new version, even when it is empty', { timeout: 30000 }, async () => {
  const { service, summary, headers, change } = stubReview(undefined, { slides: 2 });
  try {
    const [deck_id, other] = [randomUUID(), randomUUID()];
    const url = new URL((await service.open(deck_id)).url);
    await service.open(other);
    const get = (path, id = deck_id) => http(`${url.origin}/api/decks/${id}${path}`, { headers: headers(url) });
    // The page shows slides and comments of one making only. It reads the list again when that has a new version, so it finds the new making.
    const read = async id => {
      const [state, list] = [JSON.parse((await get('', id)).body), JSON.parse((await get('/comments', id)).body)];
      assert.deepEqual([list.making, list.version, list.comments], [state.making, state.comments_version, []]);
      return { making: state.making, version: state.comments_version };
    };
    const [opened, untouched] = [await read(), await read(other)];
    const first = summary.hash;
    const successors = { 'page-1': { slide_id: 'page-2', elements: {} }, 'page-2': null };
    change();
    service.rebuilt(deck_id, first, summary.hash, successors);
    const rebuilt = await read();
    assert.ok(rebuilt.making > opened.making && rebuilt.version > opened.version);
    // The same report again gives the same slides, and an edit leaves the names of the slides as they are.
    service.rebuilt(deck_id, summary.hash, summary.hash, successors);
    assert.deepEqual(await read(), rebuilt);
    const second = summary.hash;
    change();
    service.changed(deck_id);
    assert.deepEqual(await read(), rebuilt);
    // An undo goes back to the content before the rebuild, and a redo to the content after it. Both have a number that was never there: a page
    // that has read neither would else take comments of one making for those of another.
    const step = async (what, hash, names) => {
      summary.hash = hash;
      service.restored(deck_id, what, null, null, names && { names });
      return read();
    };
    assert.deepEqual(await step('undo', second, null), rebuilt);
    const back = await step('undo', first, undone(successors));
    assert.ok(back.making > rebuilt.making && back.version > rebuilt.version);
    const redone = await step('redo', second, successors);
    assert.ok(redone.making > back.making && redone.version > back.version);
    // An edit by hand that gives the content before the rebuild leaves the names as they are.
    summary.hash = first;
    service.changed(deck_id);
    assert.deepEqual(await read(), redone);
    assert.deepEqual(await read(other), untouched, 'another deck has makings of its own');

    // A closed deck leaves nothing behind, and a deck may be rebuilt before anybody reviews it.
    service.forget(deck_id);
    assert.equal((await get('')).status, 404);
    await service.open(deck_id);
    assert.deepEqual(await read(), opened);
    const unseen = randomUUID();
    service.rebuilt(unseen, first, second, successors);
    assert.equal((await get('', unseen)).status, 404);
    await service.open(unseen);
    assert.equal((await read(unseen)).making, rebuilt.making);
  } finally { service.close(); }
});

test('an undo or a redo goes by what the session says of the step: the names of a rebuild, the slides that are the same, or an edit by hand', { timeout: 30000 }, async () => {
  const { service, summary, headers, change } = stubReview(undefined, { slides: 2 });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const api = (path, options = {}) => http(`${url.origin}/api/decks/${deck_id}${path}`, { ...options, headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    const [, { id: slide_id, fingerprint: slide_fingerprint }] = JSON.parse((await api('/layout')).body).slides;
    assert.equal((await api('/comments', { method: 'POST', body: JSON.stringify({ slide_id, slide_fingerprint, text: 'Synthetic request' }) })).status, 201);
    const place = () => service.list(deck_id).comments[0].slide_id;
    const shown = (...texts) => ({ deck: { slides: texts.map((text, at) => ({ id: `page-${at + 1}`, elements: [{ id: 'title', type: 'text', text }] })) } });
    const [offices, training] = [shown('Costs', 'Offices'), shown('Costs', 'Training')];
    // Whether slides were made anew is for the session to say. Without the names, what a slide shows tells whether it is the same one.
    for (const [what, before, after, remade, expected] of [
      ['an edit by hand', offices, training, null, 'page-2'],
      ['a rebuild, and another slide', offices, training, {}, null],
      ['a rebuild, and the same slide', offices, shown('Costs of 2026', 'Offices'), {}, 'page-2'],
      ['a rebuild without the slide', offices, shown('Costs'), {}, null],
      ['a rebuild that changed no slide', offices, offices, {}, 'page-2'],
      ['a rebuild with its names', offices, training, { names: { 'page-1': { slide_id: 'page-2', elements: {} }, 'page-2': { slide_id: 'page-1', elements: {} } } }, 'page-1'],
      ['a rebuild whose names do not have the slide', offices, offices, { names: { 'page-1': { slide_id: 'page-1', elements: {} } } }, null],
    ]) {
      const first = summary.hash;
      change();
      service.restored(deck_id, 'redo', before, after, remade);
      assert.equal(place(), expected, what);
      service.changed(deck_id);
      assert.equal(place(), expected, what);
      summary.hash = first;
      service.restored(deck_id, 'undo', after, before, remade);
      assert.equal(place(), 'page-2', `${what}, and back`);
    }
  } finally { service.close(); }
});

test('a comment is followed over any number of rebuilds, and one whose slide the last of them left out comes back with an undo', { timeout: 30000 }, async () => {
  const { service, summary, headers, change } = stubReview(undefined, { slides: 3 });
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const api = (path, options = {}) => http(`${url.origin}/api/decks/${deck_id}${path}`, { ...options, headers: { ...headers(url), Origin: url.origin, 'Content-Type': 'application/json' } });
    const layout = async (query = '') => JSON.parse((await api(`/layout${query}`)).body);
    const first = await layout();
    for (const { id: slide_id, fingerprint: slide_fingerprint } of first.slides) {
      assert.equal((await api('/comments', { method: 'POST', body: JSON.stringify({ slide_id, slide_fingerprint, text: 'Synthetic request' }) })).status, 201);
    }
    const places = () => service.list(deck_id).comments.map(comment => comment.slide_id);
    // Each report has the last slide in front. The 75th one leaves that slide out for a new one, and so does the 145th: that of the first
    // comment, and that of the third.
    const turned = { 'page-1': { slide_id: 'page-2', elements: {} }, 'page-2': { slide_id: 'page-3', elements: {} }, 'page-3': { slide_id: 'page-1', elements: {} } };
    const without = [75, Infinity, 145];
    const expected = count => [0, 1, 2].map(comment => (count >= without[comment] ? null : `page-${(comment + count) % 3 + 1}`));
    const contents = [summary.hash];
    const names = count => (without.includes(count) ? { ...turned, 'page-3': null } : turned);
    for (let count = 1; count <= 150; count += 1) {
      const before = summary.hash;
      change();
      contents.push(summary.hash);
      service.rebuilt(deck_id, before, summary.hash, names(count));
      assert.deepEqual(places(), expected(count), `after ${count} rebuilds`);
      if (count !== 75 && count !== 150) continue;
      // The place before the last rebuild is known however many there were, also that of the slide which this one has left out.
      const after = summary.hash;
      summary.hash = before;
      service.restored(deck_id, 'undo', null, null, { names: undone(names(count)) });
      assert.deepEqual(places(), expected(count - 1), `${count} rebuilds and an undo`);
      summary.hash = after;
      service.restored(deck_id, 'redo', null, null, { names: names(count) });
      assert.deepEqual(places(), expected(count), `${count} rebuilds, an undo and a redo`);
    }
    // A page that still shows the first step gets no names for it: nothing tells where its slides are.
    assert.deepEqual((await layout(`?from=${first.step}`)).names, { [first.step]: {} });
    // A full undo history leads 30 steps back, here over the rebuild that left out the slide of a comment made long before.
    for (let count = 149; count >= 120; count -= 1) {
      summary.hash = contents[count];
      service.restored(deck_id, 'undo', null, null, { names: undone(names(count + 1)) });
      assert.deepEqual(places(), expected(count), `back to ${count} rebuilds`);
    }
  } finally { service.close(); }
});

test('the review page does not run in the async context of the call that opened the review', { timeout: 30000 }, async () => {
  // The MCP server tells its tool calls apart by such a context; a render of the page that ran in the context of the call that opened the
  // review would count as a request of that call (requestCore in tools/mcp.mjs).
  const calls = new AsyncLocalStorage();
  const seen = [];
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jg7EAAAAASUVORK5CYII=';
  const { service, summary, headers } = stubReview(async (_document, pages) => {
    seen.push(calls.getStore());
    return { images: [{ base64: png, mime_type: 'image/png', width: 1, height: 1 }], pages: pages.map(page_index => ({ page_index, image_index: 0, width: 1, height: 1 })) };
  });
  try {
    const deck_id = randomUUID();
    const url = new URL((await calls.run({ tool: 'open_review' }, () => service.open(deck_id))).url);
    assert.equal((await http(`${url.origin}/api/decks/${deck_id}/pages/0?hash=${summary.hash}`, { headers: headers(url) })).status, 200);
    assert.deepEqual(seen, [undefined]);
  } finally { service.close(); }
});

test('closing the review service stops its page server and cancels the renders under way', { timeout: 30000 }, async () => {
  const { service, state, summary, headers } = stubReview();
  const deck_id = randomUUID();
  const url = new URL((await service.open(deck_id)).url);
  const image = http(`${url.origin}/api/decks/${deck_id}/pages/0?hash=${summary.hash}`, { headers: headers(url) }).then(response => response.status, error => error.code);
  await until(() => state.renders.length === 1, 'the render');
  service.close();
  assert.equal(state.renders[0].aborted, true, 'the render under way is cancelled');
  assert.ok([500, 'ECONNRESET'].includes(await image), 'the request for the image ends');
  await assert.rejects(http(`${url.origin}/api/decks/${deck_id}`, { headers: headers(url) }), /ECONNREFUSED/);
  await assert.rejects(service.open(deck_id), /stopped/);
  // A service closed while its page server starts does not leave the call waiting.
  const starting = stubReview().service;
  const opening = starting.open(randomUUID());
  starting.close();
  await assert.rejects(opening, /stopped/);
});

test('the renders of a revision that the deck no longer shows stop and give their place in the core lane back', { timeout: 30000 }, async () => {
  // A render of the page takes a place in the core lane that the assistant's edits and previews take too (tools/mcp.mjs), and a batch
  // that the core refuses is tried again in parts. None of that goes on for a revision that the deck no longer shows.
  const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jg7EAAAAASUVORK5CYII=';
  const calls = [];
  let during;
  const { service, state, summary, headers, change } = stubReview((document, pages, signal) => new Promise((resolve, reject) => {
    const call = { revision: document.revision, pages, signal, resolve, reject };
    calls.push(call);
    signal.addEventListener('abort', () => reject(new Error('Operation cancelled')), { once: true });
    during?.(call);
  }), { slides: 4 });
  const refused = () => new Error('The core cannot draw these slides');
  const drawn = pages => ({ images: [{ base64: png, mime_type: 'image/png', width: 1, height: 1 }], pages: pages.map(page_index => ({ page_index, image_index: 0, width: 1, height: 1 })) });
  const of = revision => calls.filter(call => call.revision === revision).map(call => call.pages);
  try {
    const deck_id = randomUUID();
    const url = new URL((await service.open(deck_id)).url);
    const image = index => http(`${url.origin}/api/decks/${deck_id}/pages/${index}?hash=${summary.hash}`, { headers: headers(url) }).then(response => response.status, error => error.code);

    // The core refuses the batch of revision 1, and its first half is under way when the assistant changes the deck and the page asks for
    // the new revision: that render is cancelled, and the rest of the batch is not tried.
    const first = image(0);
    await until(() => calls.length === 1, 'the batch');
    calls[0].reject(refused());
    await until(() => calls.length === 2, 'the first half of the batch');
    assert.deepEqual(calls[1].pages, [0, 1]);
    change();
    const second = image(0);
    await until(() => calls.length === 3, 'the batch of the new revision');
    assert.equal(calls[1].signal.aborted, true, 'the render of the old revision is cancelled');
    assert.equal(await first, 409, 'the page reloads the state of the deck');
    assert.equal(calls[2].revision, 2);
    calls[2].resolve(drawn(calls[2].pages));
    assert.equal(await second, 200);
    assert.deepEqual(of(1), [[0, 1, 2, 3], [0, 1]]);

    // The deck changes while the core draws a half of a refused batch, before the page asks for the new revision: once the core refuses
    // that half too, nothing more of the old revision is drawn.
    change();
    let changed = false;
    during = call => {
      if (call.pages.length < 4 && !changed) { changed = true; change(); }
      call.reject(refused());
    };
    assert.equal(await image(0), 409);
    assert.deepEqual(of(3), [[0, 1, 2, 3], [0, 1]]);

    // A call of the assistant that may have changed the deck (tools/mcp.mjs) cancels the render under way for the revision before it at
    // once, before the page asks again; a call that left the deck as it was does not.
    during = undefined;
    let before = calls.length;
    const pending = image(0);
    await until(() => calls.length === before + 1, 'the batch of the next revision');
    service.changed(deck_id);
    assert.equal(calls.at(-1).signal.aborted, false, 'the deck is as it was');
    change();
    service.changed(deck_id);
    assert.equal(calls.at(-1).signal.aborted, true, 'the render of the old revision is cancelled at once');
    assert.equal(await pending, 409);

    // A deck that closes cancels the render under way for its page.
    before = calls.length;
    const last = image(0);
    await until(() => calls.length === before + 1, 'the batch of the last revision');
    state.closed.add(deck_id);
    service.forget(deck_id);
    assert.equal(calls.at(-1).signal.aborted, true, 'the render for the closed deck is cancelled');
    assert.equal(await last, 409);
  } finally { service.close(); }
});

test('open_review gives no URL for a deck that closes while the page server starts', { timeout: 30000 }, async () => {
  const { service, state, headers } = stubReview();
  try {
    // The first review starts the page server; the deck closes meanwhile.
    const closing = randomUUID();
    const opening = service.open(closing);
    state.closed.add(closing);
    service.forget(closing);
    await assert.rejects(opening, /Unknown deck handle/);
    // No review was left behind for it.
    const url = new URL((await service.open(randomUUID())).url);
    const response = await http(`${url.origin}/api/decks/${closing}`, { headers: headers(url) });
    assert.equal(response.status, 404);
    assert.match(JSON.parse(response.body).error, /No review is open/);
  } finally { service.close(); }
});

test('an open review page or a waiting wait_for_review does not keep the server running after its connection ends', { timeout: 120000 }, async () => {
  const deck = await reviewedDeck({ outputDirectory: false });
  const agent = new Agent({ keepAlive: true });
  try {
    const state = await deck.read('');
    assert.equal((await deck.api('', { agent })).status, 200);
    // The assistant still waits for the page, and the page asks for an image, when the client goes.
    const waiting = deck.client.callTool({ name: 'wait_for_review', arguments: { deck_id: deck.deck_id, timeout_seconds: 60 } }).catch(() => {});
    await until(async () => (await deck.read('')).ai_waiting, 'the wait');
    const image = deck.api(`/pages/0?hash=${state.hash}`).then(response => response.status, error => error.code);
    const pid = deck.transport.pid;
    const started = performance.now();
    await deck.client.close();
    // The client waits two seconds for the server to end by itself before it signals the process.
    assert.ok(performance.now() - started < 1900, `the server ended by itself (${Math.round(performance.now() - started)}ms)`);
    assert.throws(() => process.kill(pid, 0), /ESRCH/);
    // The image came before the end, or its render was cancelled with the connection.
    assert.ok([200, 'ECONNRESET', 'ECONNREFUSED'].includes(await image), 'the request for the image ends');
    await waiting;
  } finally {
    agent.destroy();
    await deck.client.close().catch(() => {});
  }
});
