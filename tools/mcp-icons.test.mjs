import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import sharp from 'sharp';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { contrastRatio, defaultThemeColors } from '../packages/client/index.mjs';
import { requestCore } from './core-client.mjs';
import { guidedThemeColors } from './icon-names.mjs';
import { edit, register } from './testing/edits.mjs';

const coreEnvironment = process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined;

// A server with the real core. call gives the answer of a tool, coreCalls how often the last call asked the core, refused the text of an error.
async function realServer(run, profile = 'full') {
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', profile], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'icons-by-name', version: '1.0.0' });
  const server = {
    client,
    async call(name, input = {}) {
      const response = await client.callTool({ name, arguments: input });
      assert.ok(!response.isError, `${name}: ${JSON.stringify(response.content).slice(0, 2000)}`);
      server.coreCalls = response._meta?.aislide_timing?.core_calls;
      return JSON.parse(response.content[0].text);
    },
    async refused(name, input) {
      const response = await client.callTool({ name, arguments: input });
      assert.equal(response.isError, true, `${name} was accepted`);
      return response.content[0].text;
    },
  };
  try {
    await client.connect(transport);
    await run(server);
  } finally { await client.close(); }
}

const picturesIn = (elements) => elements.flatMap((element) => element.type === 'picture' ? [element] : picturesIn(element.children ?? []));
// The color that an icon is drawn in: that of a pixel which nothing shines through.
async function ink({ base64 }) {
  const { data, info } = await sharp(Buffer.from(base64, 'base64')).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  for (let at = 0; at < data.length; at += info.channels) if (data[at + 3] === 255) return data.subarray(at, at + 3).toString('hex').toUpperCase();
  return assert.fail('The icon has no opaque pixel');
}
const inks = (elements) => Promise.all(picturesIn(elements).map(ink));
const blend = (color, below, share) => [0, 2, 4].map((at) => Math.round(parseInt(color.slice(at, at + 2), 16) * share + parseInt(below.slice(at, at + 2), 16) * (1 - share)).toString(16).padStart(2, '0')).join('').toUpperCase();
// What lies under each picture: the fill of the last shape before it that covers its center, over what shines through that. `paint` gives the
// color of a theme slot.
function grounds(elements, background, paint = (color) => color) {
  const shapes = [];
  const found = [];
  const visit = (children, left, top, across, down) => {
    for (const element of children) {
      const box = { x: left + element.x * across, y: top + element.y * down, width: element.width * across, height: element.height * down };
      if (element.type === 'group') visit(element.children, box.x, box.y, box.width / element.view_width, box.height / element.view_height);
      else if (element.type === 'shape' && element.fill && element.fill !== 'none') shapes.push({ ...box, fill: element.fill, share: element.visual?.opacity ?? 1 });
      else if (element.type === 'picture') {
        const x = box.x + box.width / 2;
        const y = box.y + box.height / 2;
        const under = shapes.filter((shape) => x > shape.x && x < shape.x + shape.width && y > shape.y && y < shape.y + shape.height);
        found.push({ picture: element, fill: under.reduce((below, { fill, share }) => share === 1 ? paint(fill) : blend(paint(fill), below, share), paint(background)) });
      }
    }
  };
  visit(elements, 0, 0, 1, 1);
  return found;
}

// Every icon of a slide stands out from what lies under it, be that the page which the document gives the slide.
async function standOut({ slides, design }, slide_id, count, what) {
  const slide = slides.find(({ id }) => id === slide_id);
  const layout = design.layouts.find(({ id }) => id === slide.layout_id) ?? design.layouts[0];
  const master = design.masters.find(({ id }) => id === layout.master_id);
  const { colors } = master.theme ?? design.theme;
  const found = grounds(slide.elements, slide.inherit_background ? layout.background ?? master.background : slide.background, (color) => color.startsWith('@') ? colors[color.slice(1)] : color);
  assert.equal(found.length, count, what);
  for (const { picture, fill } of found) { const color = await ink(picture); assert.ok(contrastRatio(color, fill) >= 3, `${what}: ${color} on ${fill}`); }
}

const cards = (...icons) => ({ version: 1, preset: 'list-horizontal/icon-cards', title: 'Synthetic cards', data: { kind: 'icon_cards', cards: icons.map((icon, index) => ({ label: `Card ${index + 1}`, detail: 'A synthetic detail.', icon })) } });
const rows = (...icons) => ({ version: 1, preset: 'list/icon-rows', title: 'Synthetic rows', data: { kind: 'icon_rows', rows: icons.map((icon, index) => ({ label: `Row ${index + 1}`, detail: 'A synthetic detail.', ...(icon ? { icon } : {}) })) } });
const allNames = /shield-check|users-round|database-backup|"coins"|"cloud"|"radar"/;

test('parts, composed slides and graphs get icons by name in the colors of their slide, and the document keeps pictures', async () => {
  await realServer(async (server) => {
    const { call } = server;
    const { deck_id } = await call('create_presentation', { title: 'Synthetic icons', setup: { design_preset: 'public' } });
    await call('edit_slides', { deck_id, expected_revision: 0, operations: [{ op: 'insert', id: 'rows', after: 'slide-1', title: 'Rows' }, { op: 'insert', id: 'graph', after: 'rows', title: 'Graph' }] });
    const at = async () => { const { revision: expected_revision } = await call('get_deck_summary', { deck_id }); return { deck_id, expected_revision }; };
    await edit(call, 'add_part', { ...await at(), slide_id: 'slide-1', id: 'cards', spec: cards({ name: 'shield-check' }, { name: 'Coins', color: '@accent2' }, { name: 'users_round', alt: 'Three people' }) });
    await edit(call, 'compose_slide', { ...await at(), slide_id: 'rows', id: 'composed', spec: { title: 'Composed', blocks: [{ kind: 'part', spec: rows({ name: 'radar' }, { name: 'database-backup' }) }] } });
    await edit(call, 'add_graph', { ...await at(), slide_id: 'graph', id: 'graph', spec: { version: 1, title: 'Graph',
      nodes: [{ id: 'a', label: 'Client', x: 100, y: 200, icon: { name: 'users-round' } }, { id: 'b', label: 'Service', x: 600, y: 200, fill: '@accent1', color: '@lt1', icon: { name: 'cloud' } }], edges: [{ id: 'e', source: 'a', target: 'b' }],
      groups: [{ id: 'g', label: 'Zone', x: 560, y: 120, width: 300, height: 220, icon: { name: 'shield-check' } }] } });

    const document = await call('get_document', { deck_id });
    const { accent1, accent2, lt1 } = document.deck.design.theme.colors;
    assert.deepEqual(await inks(document.deck.slides[0].elements), [accent1, accent2, accent1]);
    assert.deepEqual(await inks(document.deck.slides[1].elements), [accent1, accent1]);
    // The group is drawn before the nodes, and a node with light text on the accent gets a light icon.
    assert.deepEqual(await inks(document.deck.slides[2].elements), [accent1, accent1, lt1]);
    assert.deepEqual(picturesIn(document.deck.slides[0].elements).map(({ alt }) => alt), ['', '', 'Three people']);
    assert.doesNotMatch(JSON.stringify(document), allNames);
    assert.ok(document.parts.length === 3 && document.parts.every(({ stale }) => !stale));

    const { issues } = (await call('preflight_presentation', { deck_id, checks: ['accessibility'] })).accessibility;
    const drawn = new Set(document.deck.slides.flatMap(({ elements }) => picturesIn(elements)).map(({ id }) => id));
    const about = issues.filter((issue) => drawn.has(issue.element_id));
    assert.deepEqual(about.filter(({ status }) => status !== 'manual_review'), [], 'an icon by name is no finding');
    assert.equal(about.length, drawn.size - 1, 'each decoration is listed once for a person to look at, as every decoration is');
  });
});

test('steps and metrics of a composed slide get icons by name in a color that stands out from the disc behind them', async () => {
  await realServer(async ({ call, refused }) => {
    const { theme } = await requestCore({ op: 'design_defaults' });
    const step = (label, icon) => ({ kind: 'cards', items: [{ label, detail: 'A synthetic detail.', ...(icon ? { icon } : {}) }] });
    const metric = (value, icon) => ({ kind: 'metric', value, label: 'Synthetic share', icon });
    const steps = { title: 'Steps', pattern: { id: 'sequence/steps-h' }, slots: { 'step-1': step('Collect', { name: 'database-backup' }), 'step-2': step('Check', { name: 'shield-check', alt: 'A shield' }), 'step-3': step('Share') } };
    const numbers = { title: 'Numbers', pattern: { id: 'columns/3' }, slots: { 'column-1': metric('42%', { name: 'users-round' }), 'column-2': metric('58%', { name: 'cloud' }), 'column-3': metric('7%', { name: 'radar', color: '@dk1' }) } };
    for (const accent1 of [theme.colors.accent1, 'FFD54F']) {
      const { deck_id } = await call('create_presentation', { title: 'Synthetic icons', setup: { theme: { ...theme, colors: { ...theme.colors, accent1 } } } });
      await call('edit_slides', { deck_id, expected_revision: 0, operations: [{ op: 'insert', id: 'numbers', after: 'slide-1', title: 'Numbers' }] });
      await edit(call, 'compose_slide', { deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'c', spec: steps });
      await edit(call, 'compose_slide', { deck_id, expected_revision: 2, slide_id: 'numbers', id: 'c', spec: numbers });
      const { deck } = await call('get_document', { deck_id });
      for (const [index, count] of [[0, 2], [1, 3]]) {
        const { elements } = deck.slides[index];
        const discs = elements.filter(({ id }) => id.endsWith('-icon-disc'));
        const icons = picturesIn(elements);
        assert.deepEqual([discs.length, icons.length], [count, count]);
        for (const [at, icon] of icons.entries()) {
          // icon-names.mjs repeats how the core mixes the disc: the accent color over the surface of the card.
          assert.deepEqual([discs[at].fill, discs[at].visual.opacity], ['@accent1', 0.14]);
          const ground = [0, 2, 4].map((from) => { const [below, above] = [theme.colors.lt2, accent1].map((color) => parseInt(color.slice(from, from + 2), 16)); return Math.round(below + (above - below) * 0.14).toString(16).padStart(2, '0'); }).join('');
          assert.ok(contrastRatio(await ink(icon), ground) >= 3, `${icon.id} on ${ground} (accent ${accent1})`);
        }
      }
      assert.deepEqual(picturesIn(deck.slides[0].elements).map(({ alt }) => alt), ['', 'A shield']);
      assert.equal(await ink(picturesIn(deck.slides[1].elements)[2]), theme.colors.dk1);
      const { issues } = (await call('preflight_presentation', { deck_id, checks: ['accessibility'] })).accessibility;
      assert.deepEqual(issues.filter(({ element_id, status }) => /-icon$/.test(element_id ?? '') && status !== 'manual_review'), [], 'an icon by name is no finding');
      assert.doesNotMatch(JSON.stringify(deck), allNames);
    }
    const { deck_id } = await call('create_presentation', { title: 'Synthetic icons' });
    const compose = (slots) => edit(call, 'compose_slide', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'c', spec: { ...steps, slots: { ...steps.slots, ...slots } } }, refused);
    assert.match(await compose({ 'step-3': step('Share', { name: 'secure-shield' }) }), /\/operations\/0\/spec\/slots\/step-3\/items\/0\/icon\/name: icon "secure-shield" is not in the installed Lucide library/);
  });
});

test('names that Lucide does not have, and names where a picture belongs, are refused with what to do, and the deck stays as it was', async () => {
  await realServer(async ({ call, refused }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic icons' });
    const at = { deck_id, expected_revision: 0 };
    const unknown = await edit(call, 'add_part', { ...at, slide_id: 'slide-1', id: 'cards', spec: cards({ name: 'secure-shield' }, { name: 'cloud' }, { name: 'databse' }) }, refused);
    assert.match(unknown, /\/operations\/0\/spec\/data\/cards\/0\/icon\/name: icon "secure-shield" is not in the installed Lucide library; near names: ShieldCheck, /);
    assert.match(unknown, /\/operations\/0\/spec\/data\/cards\/2\/icon\/name: icon "databse" .* near names: Database, /);
    const wants = /This field takes a picture \(base64 with mime_type, or the asset_id of a registered PNG or JPEG\), not an icon by name/;
    const image = { name: 'cloud' };
    const frame = { x: 0, y: 0, width: 100, height: 100 };
    assert.match(await edit(call, 'add_part', { ...at, slide_id: 'slide-1', id: 'steps', spec: { version: 1, preset: 'flow/cards', title: 'Steps', data: { kind: 'step_cards', steps: [{ label: 'First', image }, { label: 'Second' }] } } }, refused), wants);
    assert.match(await edit(call, 'add_part', { ...at, slide_id: 'slide-1', id: 'callouts', spec: { version: 1, preset: 'any', title: 'Callouts', data: { kind: 'screenshot_callouts', image, callouts: [{ x: 0.5, y: 0.5, label: 'Here' }] } } }, refused), wants);
    assert.match(await edit(call, 'add_picture', { ...at, slide_id: 'slide-1', id: 'picture', name: 'cloud', alt: 'Cloud', frame }, refused), wants);
    assert.match(await edit(call, 'compose_slide', { ...at, slide_id: 'slide-1', id: 'composed', spec: { title: 'Composed', pattern: { id: 'focus/image-caption' }, slots: { image: { kind: 'image', name: 'cloud', alt: 'Cloud' }, caption: { kind: 'label', text: 'Caption' } } } }, refused), wants);
    assert.equal((await call('get_deck_summary', { deck_id })).revision, 0);
  });
});

test('an SVG where a PNG or JPEG belongs is refused with the way that it goes in, and a batch says which file it refuses', async () => {
  await realServer(async ({ call, refused }) => {
    const svg = { base64: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4"/></svg>').toString('base64'), mime_type: 'image/svg+xml', name: 'logo.svg' };
    const png = { base64: (await sharp({ create: { width: 4, height: 4, channels: 3, background: '#336699' } }).png().toBuffer()).toString('base64'), mime_type: 'image/png', name: 'photo.png' };
    assert.match(await refused('register_assets', { assets: [png, svg, { ...png, mime_type: 'image/jpeg', name: 'wrong.jpg' }] }), /^assets\[2\] \(wrong\.jpg\): Invalid input: /);
    assert.match(await refused('register_assets', { assets: [png, { ...svg, base64: Buffer.from('<g/>').toString('base64') }] }), /^assets\[1\] \(logo\.svg\): Invalid input: /);
    assert.deepEqual((await call('get_deck_summary')).assets, []);
    const { assets: [{ asset_id }, { asset_id: photo }] } = await call('register_assets', { assets: [svg, png] });
    const { deck_id } = await call('create_presentation', { title: 'Synthetic pictures' });
    const at = { deck_id, expected_revision: 0, slide_id: 'slide-1' };
    const image = { asset_id, alt: 'Logo' };
    const steps = { version: 1, preset: 'flow/cards', title: 'Steps', data: { kind: 'step_cards', steps: [{ label: 'First', image }, { label: 'Second' }] } };
    const report = { title: 'Synthetic', subtitle: 'Report', period: '2026', source: 'Synthetic', sections: [{ layout: 'cover', title: 'Cover', body: [] }, { layout: 'image', title: 'Picture', body: ['Words'], image }, { layout: 'closing', title: 'End', body: [] }] };
    for (const [path, answer] of [
      ['/operations/0/asset_id', await edit(call, 'add_picture', { ...at, id: 'logo', ...image }, refused)],
      ['/operations/0/spec/data/steps/0/image/asset_id', await edit(call, 'add_part', { ...at, id: 'steps', spec: steps }, refused)],
      ['/report/sections/1/image/asset_id', await refused('compile_report', { report })],
      ['/image/asset_id', await refused('apply_image_edit', { ...at, id: 'logo', image: { asset_id, width: 640, height: 640 } })],
      ['/asset_id', await refused('segment_image', { asset_id })],
    ]) assert.equal(answer, `${path} takes image/png, image/jpeg, and the asset logo.svg is image/svg+xml. An SVG goes in with the tool add_asset, or in an icon field of a part, graph or report`);
    assert.match(await refused('prepare_assets', { assets: [{ asset_id: photo, params: {} }, { asset_id, params: {} }] }), /^assets\[1\] \(logo\.svg\): Preparation requires a registered PNG\/JPEG$/);
    const { revision } = await call('add_asset', { ...at, id: 'logo', alt: 'Logo', size: 64, asset_id });
    await edit(call, 'add_picture', { ...at, expected_revision: revision, id: 'photo', alt: 'Photo', asset_id: photo });
  });
});

test('every page of the icons can be read, the last one with the next_offset of the one before', async () => {
  await realServer(async ({ call }) => {
    const { total } = await call('find_icons');
    assert.ok(total > 3000, `${total} icons`);
    const { next_offset } = await call('find_icons', { offset: total - 15, limit: 10 });
    const last = await call('find_icons', { offset: next_offset });
    assert.deepEqual([last.icons.length, last.icons[0].library, last.next_offset], [5, 'gcp', null]);
  });
});

const guidedSlide = (id, headline, spec) => ({ id, section: 'Overview', headline, sentence_form: 'explanation', pattern_id: 'native-part', question: 'What does the platform do?', parent_message: 'governing', transition: 'Therefore',
  parallel_basis: 'capability', part: spec, support: [{ clause: headline, body_paths: ['/data'], evidence_ids: ['plan'] }], numbers: [] });
const guidedInput = (spec, more) => ({ version: 1, profile_id: 'technical-explainer', title: 'Synthetic icons', audience: 'Operations', purpose: 'Explain the platform', governing_message: 'The platform prevents and recovers.', language: 'en',
  brand_color: '1B5E20', evidence: [{ id: 'plan', kind: 'assumption', reference: 'Synthetic plan', statement: 'A plan for a test.' }], slides: [guidedSlide('rows', 'The platform covers prevention and recovery in one place', spec)], ...more });

test('a guided presentation with icons by name is validated, corrected and created, with readable notes', async () => {
  await realServer(async ({ call }) => {
    const create = async (input) => (await call('get_document', { deck_id: (await call('create_guided_presentation', input)).deck_id })).deck;
    const input = guidedInput(rows({ name: 'shield-check' }, { name: 'database-backup' }));
    const validation = await call('validate_guided_presentation', { input });
    assert.deepEqual([validation.ready, validation.issues], [true, []]);
    const deck = await create({ input_id: validation.input_id });
    assert.deepEqual(await inks(deck.slides[0].elements), ['1B5E20', '1B5E20']);
    // The full ledger would put the pictures, 6 KB each, into notes that hold 8000 characters.
    assert.match(deck.slides[0].notes, /^Authoring summary\n/);
    assert.deepEqual((await create({ input })).slides, deck.slides, 'the same deck from the input itself');
    assert.deepEqual(deck.design.theme.colors, guidedThemeColors('1B5E20'), 'the colors that the server expects of the core');

    // Icons that come with a correction. The input itself has the full notes of a deck without them.
    const plain = await call('validate_guided_presentation', { input: guidedInput(rows(null, null)) });
    assert.match((await create({ input_id: plain.input_id })).slides[0].notes, /^Profile: technical-explainer\n/);
    const corrected = await call('validate_guided_presentation', { input_id: plain.input_id, replace_slides: input.slides });
    assert.equal(corrected.ready, true, JSON.stringify(corrected.issues));
    assert.equal(corrected.input_id, validation.input_id, 'the input that was sent whole above');

    // An empty authoring asks for the default typography, with and without icons by name.
    const texts = ({ slides }) => slides[0].elements.filter(({ type }) => type === 'text').map(({ id, x, y, width, height, font_size }) => ({ id, x, y, width, height, font_size }));
    const typography = await create({ input: { ...input, authoring: {} } });
    assert.deepEqual(texts(typography), texts(await create({ input: guidedInput(rows(null, null), { authoring: {} }) })));
    assert.notDeepEqual(texts(typography), texts(deck));
  });
});

test('a correction of a stored outline draws its icons as the same outline sent whole does, also in another brand color', async () => {
  await realServer(async (server) => {
    const { call } = server;
    const validated = async (input) => { const { input_id, issues } = await call('validate_guided_presentation', input); assert.deepEqual(issues, []); return input_id; };
    const created = async (input_id) => (await call('get_document', { deck_id: (await call('create_guided_presentation', { input_id })).deck_id })).deck;
    const colors = async (input_id) => Promise.all((await created(input_id)).slides.map(({ elements }) => inks(elements)));
    // A picture that the client has prepared itself keeps its color. Its handle is released before the correction.
    const { asset_id } = await register(call, { base64: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="9" fill="#2E4057"/></svg>').toString('base64'), kind: 'svg' });
    const slides = (more = []) => [guidedSlide('first', 'The platform covers prevention and recovery in one place', rows({ name: 'shield-check' }, { asset_id })),
      guidedSlide('second', 'The platform watches its services and its users', rows({ name: 'radar', color: '@accent2' }, { name: 'users-round' })), ...more];
    const outline = (brand_color, more) => guidedInput(null, { brand_color, slides: slides(more) });
    const third = guidedSlide('third', 'The platform keeps a copy of the data', rows({ name: 'database-backup' }, { name: 'cloud', color: 'AA00AA' }));
    const stored = await validated({ input: outline('1B5E20') });
    const [recolored, extended, both] = await Promise.all([outline('8E24AA'), outline('1B5E20', [third]), outline('8E24AA', [third])].map((input) => validated({ input })));
    await call('close_asset', { asset_id });

    assert.equal(await validated({ input_id: stored, set: { brand_color: '8E24AA' } }), recolored);
    assert.equal(server.coreCalls, 1, 'the icons are drawn already');
    assert.deepEqual(await colors(recolored), [['8E24AA', '2E4057'], [guidedThemeColors('8E24AA').accent2, '8E24AA']]);
    assert.equal(await validated({ input_id: stored, add_slides: [third] }), extended);
    assert.equal(await validated({ input_id: extended, set: { brand_color: '8E24AA' } }), both);

    // Without icons by name nothing asks for the short notes any more.
    const plain = slides().map((slide) => ({ ...slide, part: rows(null, null) }));
    const cleared = await validated({ input_id: stored, replace_slides: plain });
    assert.equal(cleared, await validated({ input: { ...outline('1B5E20'), slides: plain } }));
    assert.match((await created(cleared)).slides[0].notes, /^Profile: technical-explainer\n/);
  });
});

test('a revision preview and its application draw an icon by name once and agree on the result', async () => {
  await realServer(async (server) => {
    const { call } = server;
    const { deck_id } = await call('create_presentation', { title: 'Synthetic icons' });
    await edit(call, 'add_part', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'rows', spec: rows(null, null) });
    const { revision: expected_revision, hash: expected_hash } = await call('get_document', { deck_id });
    const base = { deck_id, expected_revision, expected_hash };
    const preview = () => call('preview_slide_revision', { ...base, slide_id: 'slide-1', edits: [{ op: 'update_part', id: 'rows', spec: rows({ name: 'radar' }, { name: 'cloud' }) }], include_images: false });
    const first = await preview();
    const firstCalls = server.coreCalls;
    const second = await preview();
    assert.equal(second.candidate_hash, first.candidate_hash);
    assert.equal(server.coreCalls, firstCalls - 2, 'the two icons are kept');
    const applied = await call('apply_slide_revision', { ...base, candidate_id: second.candidate_id });
    assert.equal(applied.hash, first.candidate_hash);
    const { deck } = await call('get_document', { deck_id });
    assert.equal(picturesIn(deck.slides[0].elements).length, 2);
  });
});

test('layout_graph keeps the names, and add_graph draws them for its slide', async () => {
  await realServer(async (server) => {
    const { call } = server;
    const icon = { name: 'cloud', color: '@accent2' };
    const laidOut = await call('layout_graph', { input: { version: 1, title: 'Synthetic graph', columns: 2, nodes: [{ id: 'a', label: 'A', icon }, { id: 'b', label: 'B' }], edges: [{ id: 'e', source: 'a', target: 'b' }] } });
    assert.equal(server.coreCalls, 1);
    assert.deepEqual(laidOut.nodes[0].icon, icon);
    const spec = { ...laidOut, nodes: [laidOut.nodes[0], { ...laidOut.nodes[1], icon: { name: 'radar' } }] };
    const { deck_id } = await call('create_presentation', { title: 'Synthetic icons', setup: { design_preset: 'none' } });
    await edit(call, 'add_graph', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'graph', spec });
    assert.deepEqual(await inks((await call('get_document', { deck_id })).deck.slides[0].elements), [defaultThemeColors.accent2, defaultThemeColors.accent1]);
  });
});

test('an icon without a color stands out from what the core draws behind it, also in a theme with a pale accent', async () => {
  await realServer(async ({ call }) => {
    const { theme } = await requestCore({ op: 'design_defaults' });
    assert.deepEqual(theme.colors, defaultThemeColors, 'the default theme of the core');
    const pale = { ...theme, colors: { ...theme.colors, accent1: 'FFD54F' } };
    const icon = { name: 'shield-check' };
    const items = (count) => Array.from({ length: count }, (_, index) => ({ label: `Item ${index + 1}`, detail: 'A synthetic detail.', icon }));
    const panels = (left, right) => ({ kind: 'comparison_panels', panels: [left, right].map((more, index) => ({ label: `Panel ${index + 1}`, items: [{ text: 'A synthetic item', icon }, { text: 'Another one', icon }], ...more })) });
    const parts = [['list-horizontal/icon-cards', { kind: 'icon_cards', cards: items(3) }], ['list/icon-rows', { kind: 'icon_rows', rows: items(3) }], ['list-horizontal/icon-columns', { kind: 'icon_columns', items: items(3) }], ['flow/cards', { kind: 'step_cards', steps: items(3) }],
      ['contrast/panels', panels()], ['contrast/panels', panels({ accent: '@accent1' }, { accent: '@accent3', icon_fill: '@accent3' })]];
    const node = (id, x, more) => ({ id, label: id, x, y: 100, icon, ...more });
    const graph = { version: 1, title: 'Synthetic graph', nodes: [node('plain', 20), node('accent', 220, { fill: '@accent1' }), node('dark', 420, { fill: '@dk1' }), node('only', 620, { presentation: 'icon' }), node('inside', 860, { y: 340, presentation: 'icon', group: 'dark-group' })],
      groups: [{ id: 'dark-group', label: 'Dark', x: 820, y: 280, width: 300, height: 220, fill: '@dk2', header_color: '@lt1', icon }, { id: 'pale-group', label: 'Pale', x: 20, y: 280, width: 300, height: 220, icon }] };
    for (const used of [theme, pale]) {
      const paint = (color) => color.startsWith('@') ? used.colors[color.slice(1)] : color;
      const check = async (what, element, count) => {
        const found = grounds([element], '@lt1', paint);
        assert.equal(found.length, count, what);
        for (const { picture, fill } of found) {
          const color = await ink(picture);
          assert.ok(contrastRatio(color, fill) >= 3, `${what}: ${color} on ${fill} (accent ${used.colors.accent1})`);
        }
      };
      for (const [preset, data] of parts) await check(`${preset} ${JSON.stringify(data.panels?.[0].accent ?? '')}`, await call('create_part', { id: 'part', spec: { version: 1, preset, title: 'Synthetic part', data }, theme: used }), data.kind === 'comparison_panels' ? 4 : 3);
      await check('graph', await call('create_graph', { id: 'graph', spec: graph, theme: used }), 7);
    }
    // panelAccents in icon-names.mjs repeats the colors that the core gives to panels without colors of their own.
    const plain = await call('create_part', { id: 'part', spec: { version: 1, preset: 'contrast/panels', title: 'Synthetic part', data: panels() } });
    const { dk2, accent1 } = defaultThemeColors;
    assert.deepEqual(plain.children.filter(({ preset }) => preset === 'ellipse').map(({ fill }) => fill), ['@dk2', '@dk2', '@accent1', '@accent1']);
    assert.deepEqual(await inks([plain]), [dk2, dk2, accent1, accent1]);
  });
});

test('an icon on the page itself stands out from the page that its slide shows after the call', async () => {
  await realServer(async ({ call }) => {
    const graph = (...at) => ({ version: 1, title: 'Synthetic graph', nodes: ['users-round', 'cloud'].map((name, index) => ({ id: name, label: name, presentation: 'icon', icon: { name }, ...at[index] })), edges: [{ id: 'e', source: 'users-round', target: 'cloud' }] });
    const content = { kind: 'graph', input: graph() };
    const pattern = { op: 'compose_slide', id: 'c', spec: { title: 'Synthetic', pattern: { id: 'focus/full' }, slots: { primary: content } } };
    const blocks = { op: 'compose_slide', id: 'c', spec: { title: 'Synthetic', blocks: [content] } };
    const paint = (color) => ({ op: 'set_slide_background', color });
    for (const [design_preset, section] of [['public', 'preset-section'], ['none', 'section']]) {
      const slides = [['a pattern on a painted page', undefined, paint('@dk1'), pattern], ['a pattern on the page of a section', undefined, paint('@accent1'), pattern], ['blocks on a painted page', undefined, paint('@dk1'), blocks],
        ['a pattern, then the page', undefined, pattern, paint('@dk1')], ['a graph, then the page', undefined, { op: 'add_graph', id: 'g', spec: graph({ x: 200, y: 260 }, { x: 700, y: 260 }) }, paint('@dk1')],
        ['a pattern on an emptied section slide', section, pattern], ['blocks on an emptied section slide', section, blocks]].map(([what, layout_id, ...operations], index) => ({ what, id: `s${index}`, layout_id, operations }));
      const { deck_id } = await call('create_presentation', { title: 'Synthetic icons', setup: { design_preset } });
      await call('edit_slides', { deck_id, expected_revision: 0, operations: slides.map(({ id, layout_id }) => ({ op: 'insert', id, after: 'slide-1', title: 'Synthetic', layout_id })) });
      const { revision: expected_revision, hash: expected_hash, deck: inserted } = await call('get_document', { deck_id });
      const placeholders = (id) => inserted.slides.find((slide) => slide.id === id).elements.map((element) => element.id);
      await call('apply_operations', { deck_id, expected_revision, expected_hash, operations: slides.flatMap(({ id, operations }) =>
        [...(placeholders(id).length ? [{ op: 'remove_elements', ids: placeholders(id) }] : []), ...operations].map((operation) => ({ ...operation, slide_id: id }))) });
      const { deck } = await call('get_document', { deck_id });
      for (const { what, id } of slides) await standOut(deck, id, 2, `${what} (${design_preset})`);
    }
  });
});

test('icons on cards and in panels stand out in themes whose cards are lighter than a light page or that have a dark page', async () => {
  await realServer(async ({ call }) => {
    const icon = { name: 'shield-check' };
    const panels = { version: 1, preset: 'contrast/panels', title: 'Synthetic panels', data: { kind: 'comparison_panels', panels: ['Now', 'Then'].map((label) => ({ label, items: [{ text: 'A synthetic item', icon }, { text: 'Another one', icon }] })) } };
    const white = { lt1: 'E5E7EB', lt2: 'FFFFFF', accent1: '0EA5E9' };
    const night = { dk1: 'FFFFFF', lt1: '000000', dk2: 'C8C8C8', lt2: '2B2B2B', accent1: '0F6CBD' };
    // Cards and panels have a tint in the first design, a frame in the second one and a filled head in the last one.
    for (const [design_preset, colors] of [['trust', white], ['stylish', white], ['dynamic', night]]) {
      const { deck_id } = await call('create_presentation', { title: 'Synthetic icons', setup: { design_preset } });
      await call('edit_slides', { deck_id, expected_revision: 0, operations: [{ op: 'insert', id: 'panels', after: 'slide-1', title: 'Panels' }] });
      const { theme } = (await call('get_document', { deck_id })).deck.design;
      await call('apply_theme', { deck_id, expected_revision: 1, theme: { ...theme, colors: { ...theme.colors, ...colors } } });
      await edit(call, 'add_part', { deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'cards', spec: cards(icon, icon, icon) });
      await edit(call, 'add_part', { deck_id, expected_revision: 3, slide_id: 'panels', id: 'panels', spec: panels });
      const { deck } = await call('get_document', { deck_id });
      await standOut(deck, 'slide-1', 3, `cards of ${design_preset}`);
      await standOut(deck, 'panels', 4, `panels of ${design_preset}`);
    }
  });
});

test('the compact profile shows few tools, and the tools it exposes on demand take icons by name', async () => {
  await realServer(async ({ client, call }) => {
    const { tools } = await client.listTools();
    assert.ok(tools.length <= 11, `${tools.length} tools`);
    assert.ok(Buffer.byteLength(JSON.stringify(tools)) < 40 * 1024);
    const { inputSchema } = await call('get_tool_schema', { name: 'create_part', complete: true });
    const icons = Object.values(inputSchema.$defs).filter(({ properties }) => properties?.name && properties.base64);
    assert.equal(icons.length, 1, 'the schema holds the fields of an icon once');
    const { name } = icons[0].properties;
    assert.match((name.$ref ? inputSchema.$defs[name.$ref.split('/').at(-1)] : name).description, /^Lucide icon by name/);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic icons' });
    await edit(call, 'add_part', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'cards', spec: cards({ name: 'shield-check' }, { name: 'coins' }) });
    await call('get_tool_schema', { name: 'get_document' });
    assert.equal(picturesIn((await call('get_document', { deck_id })).deck.slides[0].elements).length, 2);
  }, 'compact');
});
