import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import * as lucideExports from 'lucide-react';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { z } from 'zod';
import { contrastRatio, defaultThemeColors } from '../packages/client/index.mjs';
import { catalogIcon, catalogPicture, createIconNames, guidedNotes, guidedThemeColors, iconSchemas, pictureOnly, withExampleIcons } from './icon-names.mjs';
import { batch } from './testing/edits.mjs';

const metadata = JSON.parse(await readFile(new URL('../apps/studio/src/lucide-categories.json', import.meta.url), 'utf8'));
const library = async () => ({ icons: lucideExports.icons, exports: lucideExports, createElement, render: renderToStaticMarkup, metadata });
const signal = new AbortController().signal;

// Stands for create_graph_icon of the core: a picture that says what it shows, such as "shield-check 1976D2 1.8".
const describeSvg = (base64) => {
  const svg = Buffer.from(base64, 'base64').toString('utf8');
  return `${/class="lucide lucide-([a-z0-9-]+)/.exec(svg)[1]} ${/stroke="#([0-9A-F]{6})"/.exec(svg)[1]} ${/stroke-width="([\d.]+)"/.exec(svg)[1]}`;
};
const shows = (icon) => Buffer.from(icon.base64, 'base64').toString('utf8');
// The icons of a value in the order in which they stand in it.
const iconsIn = (value) => value && typeof value === 'object'
  ? Object.entries(value).flatMap(([key, item]) => key === 'icon' && item ? [item] : iconsIn(item)) : [];

const theme = (accent1, accent2, more) => ({ name: 'Synthetic', colors: { accent1, accent2, ...more }, fonts: {} });
// Two slides on masters with themes of their own, and one without a layout, which uses the first one.
const deck = {
  slides: [{ id: 'blue', layout_id: 'on-blue', background: '@lt1' }, { id: 'red', layout_id: 'on-red', background: '@lt1' }, { id: 'none', background: '@lt1' }, { id: 'dark', layout_id: 'on-dark', background: '@lt1', inherit_background: true }],
  design: {
    theme: theme('111111', '222222'),
    masters: [{ id: 'blue', background: '@lt1', theme: theme('0033AA', '005544') }, { id: 'red', background: '@lt1', theme: theme('AA0011', '664400') }, { id: 'plain', background: '@dk1' }],
    layouts: [{ id: 'on-blue', master_id: 'blue', background: null }, { id: 'on-red', master_id: 'red', background: null }, { id: 'on-dark', master_id: 'plain', background: null }],
  },
};
// A diagram that stands on a slide already, with a group in the accent.
const parts = [{ slide_id: 'blue', element_id: 'zoned', spec: { data: { kind: 'diagram', graph: { groups: [{ id: 'zone', fill: '@accent1' }, { id: 'pale', fill: '@lt2' }] } } } }];
const guided = { brand_color: '7A1FA2', slides: [] };

function fixture(more = {}) {
  const drawn = [];
  const read = [];
  const names = createIconNames({
    library, concurrency: 2, document: () => ({ deck, parts }),
    together: (abort, send) => Promise.all(send(abort)),
    guidedInput: (input, input_id) => input ?? (input_id === 'gi-stored' ? guided : assert.fail('Unknown input_id')),
    // What the core answers for the design of this deck.
    designTokens: async () => ({ layout_id: 'on-blue', master_graphics: false }),
    cloudIcons: async () => ({ icons: [{ id: 'aws/category/analytics', name: 'AWS Analytics' }, { id: 'azure/entra/id', name: 'Entra ID' }] }),
    cloudPictures: async (ids) => { read.push(ids); return { icons: ids.toReversed().map((id) => ({ id, base64: Buffer.from(id).toString('base64'), mime_type: 'image/png', alt: 'of the core' })) }; },
    vector: (asset_id) => asset_id === 'drawing' ? { sha256: 'of the drawing', base64: Buffer.from('<svg class="lucide lucide-own" stroke="#112233" stroke-width="1"/>').toString('base64'), mime_type: 'image/svg+xml' } : undefined,
    draw: async ({ base64, mime_type }) => { assert.equal(mime_type, 'image/svg+xml'); drawn.push(describeSvg(base64)); return { base64: Buffer.from(drawn.at(-1)).toString('base64'), mime_type: 'image/png', alt: 'of the core' }; },
    ...more,
  });
  return { ...names, drawn, read, shown: async (tool, input) => iconsIn(await names.resolve(tool, input, signal)).map(shows) };
}

const icon = { name: 'shield-check' };
const part = (data) => ({ version: 1, preset: 'any', title: 'Synthetic', data });
const cards = (more) => part({ kind: 'icon_cards', cards: [{ label: 'A', icon, ...more }, { label: 'B', icon: null }] });
const graph = (node, group) => ({ version: 1, title: 'Synthetic', nodes: [{ id: 'a', label: 'A', icon, ...node }, { id: 'b', label: 'B' }], ...(group ? { groups: [{ id: 'g', label: 'G', ...group }] } : {}) });

test('every tool that takes a part or a graph gets a picture for an icon by name, in the colors of its slide, theme or brand', async () => {
  const { shown, resolve, drawn } = fixture();
  const deck_id = 'open';
  for (const [tool, input, ...expected] of [
    ['apply_operations', batch('add_part', { deck_id, slide_id: 'blue', id: 'p', spec: cards() }), 'shield-check 0033AA 1.8'],
    ['apply_operations', batch('update_part', { deck_id, slide_id: 'red', id: 'p', spec: part({ kind: 'icon_rows', rows: [{ label: 'A', icon }] }) }), 'shield-check AA0011 1.8'],
    ['apply_operations', batch('add_part', { deck_id, slide_id: 'none', id: 'p', spec: part({ kind: 'icon_columns', items: [{ label: 'A', icon }] }) }), 'shield-check 0033AA 1.8'],
    ['create_part', { id: 'p', spec: part({ kind: 'step_cards', steps: [{ label: 'A', icon }], accent: '@accent3' }), theme: theme('123456', '654321', { accent3: '7711AA' }) }, 'shield-check 7711AA 1.8'],
    ['create_part', { id: 'p', spec: cards() }, `shield-check ${defaultThemeColors.accent1} 1.8`],
    ['create_part', { id: 'p', spec: part({ kind: 'comparison_panels', panels: [{ items: [{ text: 'A', icon }] }, { items: [{ text: 'B', icon }] }] }) }, `shield-check ${defaultThemeColors.dk2} 1.8`, `shield-check ${defaultThemeColors.accent1} 1.8`],
    ['create_part', { id: 'p', spec: part({ kind: 'diagram', graph: graph() }) }, `shield-check ${defaultThemeColors.accent1} 1.8`],
    ['create_graph', { id: 'g', spec: graph({}, { icon: { name: 'cloud', color: '@accent2' } }), theme: theme('123456', '654321') }, 'shield-check 123456 1.8', 'cloud 654321 1.8'],
    ['apply_operations', batch('add_graph', { deck_id, slide_id: 'red', id: 'g', spec: graph() }), 'shield-check AA0011 1.8'],
    ['apply_operations', batch('update_graph', { deck_id, slide_id: 'red', id: 'g', spec: graph({ stroke: '@accent2' }) }), 'shield-check 664400 1.8'],
    ['apply_graph', { deck_id, slide_id: 'red', id: 'g', operations: [{ op: 'put_node', node: graph().nodes[0] }, { op: 'put_group', group: { id: 'g', label: 'G', icon } }] }, 'shield-check AA0011 1.8', 'shield-check AA0011 1.8'],
    ['apply_operations', { deck_id, operations: [{ op: 'add_part', slide_id: 'blue', id: 'p', spec: cards() }, { op: 'add_graph', slide_id: 'red', id: 'g', spec: graph() }, { op: 'compose_slide', slide_id: 'none', id: 'c', spec: { title: 'T', blocks: [{ kind: 'part', spec: cards() }] } }] }, 'shield-check 0033AA 1.8', 'shield-check AA0011 1.8', 'shield-check 0033AA 1.8'],
    ['apply_operations', batch('compose_slide', { deck_id, slide_id: 'red', id: 'c', spec: { title: 'T', blocks: [{ kind: 'part', spec: cards() }, { kind: 'graph', input: graph() }] } }), 'shield-check 0033AA 1.8', 'shield-check 0033AA 1.8'],
    ['apply_operations', batch('compose_slide', { deck_id, slide_id: 'red', id: 'c', spec: { title: 'T', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec: cards({ accent: '@accent2' }) } } } }), 'shield-check 005544 1.8'],
    ['preview_recipe', { deck_id, slide_id: 'red', id: 'r', variant: 'icon-rows', input: { data: { kind: 'peer_concepts', peers: [{ label: 'A', icon }] } } }, 'shield-check 0033AA 1.8'],
    ['validate_guided_presentation', { input: { brand_color: 'AA0011', slides: [{ id: 'one', part: cards() }] } }, 'shield-check AA0011 1.8'],
    ['validate_guided_presentation', { input_id: 'gi-stored', replace_slides: [{ id: 'one', part: cards() }] }, 'shield-check 7A1FA2 1.8'],
    ['validate_guided_presentation', { input_id: 'gi-stored', add_slides: [{ id: 'new', part: cards() }], set: { brand_color: '00695C' } }, 'shield-check 00695C 1.8'],
    ['create_guided_presentation', { input: { slides: [{ id: 'one', part: cards() }] } }, 'shield-check 1976D2 1.8'],
    ['preview_slide_revision', { deck_id, slide_id: 'red', edits: [{ op: 'update_part', id: 'p', spec: cards() }, { op: 'update_graph', id: 'g', spec: graph() }] }, 'shield-check AA0011 1.8', 'shield-check AA0011 1.8'],
  ]) assert.deepEqual(await shown(tool, input), expected, `${tool} ${JSON.stringify(input).slice(0, 160)}`);
  // What stands beside the icon stays, the alt of the core's picture does not, and the input of the call is not changed.
  const input = { deck_id, slide_id: 'blue', id: 'p', spec: cards({ detail: 'Kept' }) };
  const before = structuredClone(input);
  const { operations: [{ spec }] } = await resolve('apply_operations', batch('add_part', input), signal);
  assert.deepEqual(input, before);
  assert.deepEqual(spec, { ...input.spec, data: { ...input.spec.data, cards: [{ label: 'A', icon: { base64: spec.data.cards[0].icon.base64, mime_type: 'image/png', alt: '', decorative: true }, detail: 'Kept' }, { label: 'B', icon: null }] } });
  assert.equal(new Set(drawn).size, drawn.length, 'equal icons are drawn once');
});

test('an input without a name is passed on as it is, without loading the library', async () => {
  const { resolve } = fixture({ library: () => assert.fail('The library was loaded') });
  const input = { deck_id: 'open', slide_id: 'blue', spec: cards({ icon: { asset_id: 'handle' } }) };
  const call = batch('add_part', input);
  assert.equal(await resolve('apply_operations', call, signal), call);
});

test('name, color and stroke width are taken in every spelling, and prepared pictures stay beside them', async () => {
  const { shown, resolve } = fixture();
  const input = (icons) => batch('add_part', { deck_id: 'open', slide_id: 'blue', spec: part({ kind: 'icon_cards', cards: icons.map((value) => ({ label: 'A', icon: value })) }) });
  assert.deepEqual(await shown('apply_operations', input([{ name: 'shield_check', color: 'abcdef' }, { name: 'ShieldCheck', color: '@accent2', stroke_width: 2.5 }, { name: 'fingerprint', color: '@hlink' }])),
    ['shield-check ABCDEF 1.8', 'shield-check 005544 2.5', `fingerprint-pattern ${defaultThemeColors.hlink} 1.8`]);
  const prepared = { base64: 'AAAA', mime_type: 'image/png', alt: 'Kept' };
  const icons = iconsIn(await resolve('apply_operations', input([prepared, icon, { asset_id: 'handle' }]), signal));
  assert.deepEqual([icons[0], icons[2]], [prepared, { asset_id: 'handle' }]);
  assert.equal(shows(icons[1]), 'shield-check 0033AA 1.8');
});

test('an icon by name is decorative unless it has a description or the client says that it means something', async () => {
  const { resolve } = fixture();
  for (const [given, expected] of [
    [{}, { alt: '', decorative: true }], [{ alt: ' ' }, { alt: '', decorative: true }], [{ decorative: true }, { alt: '', decorative: true }],
    [{ alt: 'A shield' }, { alt: 'A shield' }], [{ alt: 'A shield', decorative: false }, { alt: 'A shield', decorative: false }], [{ decorative: false }, { alt: 'Shield Check icon', decorative: false }],
    // The core refuses a decoration with a description, as for a prepared picture.
    [{ alt: 'A shield', decorative: true }, { alt: 'A shield', decorative: true }],
  ]) {
    const [{ base64: _picture, mime_type: _type, ...rest }] = iconsIn(await resolve('create_part', { spec: cards({ icon: { ...icon, ...given } }) }, signal));
    assert.deepEqual(rest, expected, JSON.stringify(given));
  }
});

test('an icon without a color takes one from its surroundings that is readable where it stands', async () => {
  const { shown } = fixture();
  const colorOf = async (slide_id, spec) => (await shown('apply_operations', batch('add_graph', { deck_id: 'open', slide_id, spec })))[0].split(' ')[1];
  const { lt1 } = defaultThemeColors;
  for (const [what, node, group, expected, slide_id = 'blue'] of [
    ['the outline of a node', { stroke: '@accent2' }, undefined, '005544'],
    ['the text color of a node', { fill: '@accent1', color: '@lt1', stroke: '@accent1' }, undefined, lt1],
    ['the default text color is not a choice', { color: '@dk1', stroke: 'AA3300' }, undefined, 'AA3300'],
    ['an outline too pale to see', { stroke: 'EEEEEE' }, undefined, '0033AA'],
    ['a node filled in the accent, with text in the default color', { fill: '@accent1' }, undefined, lt1],
    ['a pale node filled in yellow', { fill: 'FFDD55' }, undefined, '0033AA'],
    ['a node that is only its icon, on a dark slide', { presentation: 'icon' }, undefined, lt1, 'dark'],
    ['a node that is only its icon, in a pale group on a dark slide', { presentation: 'icon', group: 'g' }, { fill: '@lt1' }, '111111', 'dark'],
    ['a node that is only its icon, in a group in the accent', { presentation: 'icon', group: 'g' }, { fill: '@accent1' }, lt1],
  ]) assert.equal(await colorOf(slide_id, graph(node, group)), expected, what);
  for (const [what, group, expected] of [
    ['the accent on a group', {}, '0033AA'], ['the outline of a group', { stroke: '@accent2' }, '005544'], ['the heading of a group', { fill: '@dk1', header_color: '@lt1' }, lt1],
  ]) assert.equal(await colorOf('blue', { nodes: [{ id: 'a', label: 'A' }], groups: [{ id: 'g', label: 'G', icon, ...group }] }), expected, what);

  // apply_graph gives a node without its graph: the group behind it is the one that the call puts last, or else the one that the graph has.
  const node = (group) => ({ op: 'put_node', node: { id: 'n', label: 'N', icon, presentation: 'icon', ...(group ? { group } : {}) } });
  const group = (fill) => ({ op: 'put_group', group: { id: 'zone', label: 'Zone', ...(fill ? { fill } : {}) } });
  for (const [what, expected, ...operations] of [
    ['a group that the graph has', lt1, node('zone')], ['a pale one', '0033AA', node('pale')], ['no group', '0033AA', node()],
    ['a group that the call puts first', '0033AA', group('@lt1'), node('zone')], ['one that it puts later', '0033AA', node('zone'), group()],
    ['one that it puts twice', lt1, group('@lt1'), node('zone'), group('@dk1')],
  ]) assert.deepEqual(await shown('apply_graph', { deck_id: 'open', slide_id: 'blue', id: 'zoned', operations }), [`shield-check ${expected} 1.8`], what);
  assert.deepEqual(await shown('apply_graph', { deck_id: 'open', slide_id: 'red', id: 'zoned', operations: [group('@accent1'), node('zone')] }), [`shield-check ${lt1} 1.8`], 'a diagram that the deck does not list');

  // A pale brand color is darkened until it stands out from its own tint and keeps its hue; a brand color that is dark enough stays.
  const [, onPale] = (await shown('create_guided_presentation', { input: { brand_color: 'FFD54F', slides: [{ part: cards() }] } }))[0].split(' ');
  assert.equal(onPale, '99802F');
  assert.ok(contrastRatio(onPale, 'FFFAEA') >= 3);
  // On a theme with a dark page the core mixes its tints with the page, and a brand color that is too dark for them is lightened.
  const night = theme('1D5093', '4FD1B5', { dk1: 'F2F4F8', lt1: '12161D', dk2: 'B4BCC8', lt2: '1E2530' });
  for (const [what, data, expected, ground] of [
    ['rows', { kind: 'icon_rows', rows: [{ label: 'A', icon }] }, '4A73A9', '131D2B'], ['steps', { kind: 'step_cards', steps: [{ label: 'A', icon }] }, '4A73A9', '131D2B'],
    ['cards', { kind: 'icon_cards', cards: [{ label: 'A', icon }] }, '6185B3', '1E2B3E'],
    ['the right one of two panels', { kind: 'comparison_panels', panels: [{ items: [{ text: 'A' }] }, { items: [{ text: 'B', icon }] }] }, '6185B3', '1E2B3E'],
    ['layers, whose discs have the color of the page', { kind: 'stack', layers: [{ label: 'A', icon }] }, '4A73A9', '12161D'],
  ]) {
    const [, color] = (await shown('create_part', { spec: part(data), theme: night }))[0].split(' ');
    assert.equal(color, expected, what);
    assert.ok(contrastRatio(color, ground) >= 3, what);
  }
  // The icons of a recipe stand on rows or on cards, which are a little darker.
  const orange = fixture({ document: () => ({ deck: { slides: [{ id: 'one' }], design: { theme: theme('E8710A', 'E8710A'), masters: [], layouts: [] } } }) });
  for (const [variant, expected] of [['icon-rows', 'D16609'], ['icon-cards', 'BA5A08']]) {
    assert.deepEqual(await orange.shown('apply_recipe', { deck_id: 'open', slide_id: 'one', id: 'r', variant, input: { data: { kind: 'peer_concepts', peers: [{ label: 'A', icon }] } } }), [`shield-check ${expected} 1.8`], variant);
  }
  // Panels: their own accent, on the disc that they name.
  const panel = async (more) => (await shown('create_part', { spec: part({ kind: 'comparison_panels', panels: [{ items: [{ text: 'A', icon }], ...more }, { items: [{ text: 'B' }] }] }) }))[0].split(' ')[1];
  assert.equal(await panel({ accent: '@accent3' }), defaultThemeColors.accent3);
  assert.equal(await panel({ accent: '@accent3', icon_fill: '@accent3' }), lt1);
  assert.deepEqual(guidedThemeColors('ffd54f'), guidedThemeColors('FFD54F'));
});

test('an icon on the page itself takes a color for the page that its slide shows after the call', async () => {
  const node = graph({ presentation: 'icon' });
  const add = (slide_id) => ({ op: 'add_graph', slide_id, id: 'g', spec: node });
  const paint = (slide_id, color) => ({ op: 'set_slide_background', slide_id, color });
  const pattern = (slide_id) => ({ op: 'compose_slide', slide_id, id: 'c', spec: { title: 'T', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'graph', input: node } } } });
  const blocks = (slide_id) => ({ op: 'compose_slide', slide_id, id: 'c', spec: { title: 'T', blocks: [{ kind: 'graph', input: node }] } });
  const [onLight, onDark] = ['0033AA', defaultThemeColors.lt1];
  const template = { layout_id: 'on-blue', master_graphics: false };
  const preset = { layout_id: 'on-blue', master_graphics: true };
  for (const [what, tokens, expected, ...operations] of [
    ['painted before', template, [onDark], paint('blue', '@dk1'), add('blue')], ['painted later', template, [onDark], add('blue'), paint('blue', '@dk1')],
    ['painted twice', template, [onLight], paint('blue', '@dk1'), add('blue'), paint('blue', '@lt2')], ['another slide painted', template, [onLight, onDark], add('blue'), add('dark'), paint('red', '@dk1')],
    // A pattern puts the slide on the layout that the design tokens name. With a preset it shows the page of that layout, whatever it had before.
    ['a pattern on a painted slide of a preset', preset, [onLight], paint('blue', '@dk1'), pattern('blue')], ['a pattern, painted later', preset, [onDark], pattern('blue'), paint('blue', '@dk1')],
    ['a pattern on a slide with a dark layout', template, [onLight], pattern('dark')],
    // Without the graphics of a master a page on which its texts cannot be read gets the light color of its theme, here that of the design.
    ['a pattern on a painted slide of a template', template, [onLight], paint('blue', '@dk1'), pattern('blue')], ['a pattern in a template, painted later', template, [onDark], pattern('blue'), paint('blue', '@dk1')],
    ['patterns in a template whose layout is dark', { ...template, layout_id: 'on-dark' }, ['111111', '111111'], pattern('blue'), pattern('dark')],
    ['a pattern in a template without a layout for it', { ...template, layout_id: null }, ['111111'], pattern('dark')],
    // Blocks take the slide off its layout, and the first one stands for it.
    ['blocks on a slide with a dark layout', template, [onLight], blocks('dark')], ['blocks on a painted slide', preset, [onLight], paint('dark', '@dk1'), blocks('dark')],
  ]) {
    const { shown } = fixture({ designTokens: async () => tokens });
    assert.deepEqual((await shown('apply_operations', { deck_id: 'open', operations })).map((picture) => picture.split(' ')[1]), expected, what);
  }
  // The slides of a report are new and show the page of their layout, or the light one of its theme.
  const report = { deck_id: 'open', report: { sections: [{ title: 'T', layout: 'diagram', graph: { nodes: node.nodes } }] } };
  for (const [layout_id, expected] of [['on-blue', onLight], ['on-dark', '111111']]) assert.deepEqual(await fixture({ designTokens: async () => ({ ...template, layout_id }) }).shown('compile_report', report), [`shield-check ${expected} 1.8`], layout_id);

  // A new report has the colors of the default design where none is named, and those of a theme that is named with it, also in a deck.
  const presetColors = async (id) => ({ ...defaultThemeColors, accent1: id ? '0B5E4F' : '1D5093' });
  for (const [input, expected] of [[{}, '1D5093'], [{ design_preset: 'pop' }, '0B5E4F'], [{ theme: theme('7A1FA2', '222222') }, '7A1FA2'], [{ deck_id: 'open', theme: theme('7A1FA2', '222222') }, '7A1FA2']]) {
    const sections = [{ title: 'T', layout: 'columns', items: [{ label: 'A', icon }, { label: 'B' }] }];
    assert.deepEqual(await fixture({ presetColors }).shown('compile_report', { report: { sections }, ...input }), [`shield-check ${expected} 1.8`], JSON.stringify(input));
  }

  // Content on a slide in the color of a section slide gets the paper back.
  const accent = [{ id: 'section', background: '@accent1' }];
  const layouts = ['blank', 'title-content', 'two-columns', 'section'].map((id) => ({ id, master_id: 'master-1', background: null }));
  const starter = { theme: { colors: defaultThemeColors }, masters: [{ id: 'master-1', background: '@lt1' }], layouts };
  for (const [what, design, expected] of [['no design', undefined, defaultThemeColors.accent1], ['the starter design', starter, defaultThemeColors.accent1],
    ['another page', { ...starter, masters: [{ id: 'master-1', background: '@lt2' }] }, defaultThemeColors.accent1], ['a layout less', { ...starter, layouts: layouts.slice(1) }, defaultThemeColors.accent1]]) {
    const { shown } = fixture({ document: () => ({ deck: { slides: accent, design } }), designTokens: async () => ({ layout_id: 'blank', master_graphics: false }) });
    assert.deepEqual(await shown('apply_operations', { deck_id: 'open', operations: [pattern('section')] }), [`shield-check ${expected} 1.8`], what);
    assert.deepEqual(await shown('apply_operations', { deck_id: 'open', operations: [blocks('section')] }), [`shield-check ${expected} 1.8`], `${what}, blocks`);
  }
});

test('the core is asked for the design tokens only where the colors of an icon depend on them, and without the slides', async () => {
  const asked = [];
  const designTokens = async (sent) => { asked.push(sent); return { layout_id: 'on-blue', master_graphics: false }; };
  const spec = (primary) => ({ title: 'T', pattern: { id: 'focus/full' }, slots: { primary } });
  const compose = (value) => batch('compose_slide', { deck_id: 'open', slide_id: 'blue', id: 'c', spec: value });
  const single = { ...deck, width: 1280, height: 720, design: { ...deck.design, masters: deck.design.masters.slice(0, 1), layouts: deck.design.layouts.slice(0, 1) } };
  const { resolve } = fixture({ document: () => ({ deck: single, parts }), designTokens });
  const only = graph({ presentation: 'icon' });
  for (const input of [
    compose(spec({ kind: 'part', spec: cards() })), compose(spec({ kind: 'graph', input: graph() })),
    compose(spec({ kind: 'graph', input: graph({ presentation: 'icon', group: 'g' }, {}) })), compose({ title: 'T', blocks: [{ kind: 'graph', input: only }] }),
    compose(spec({ kind: 'graph', input: graph({ presentation: 'icon', icon: { ...icon, color: '@accent2' } }) })), batch('add_graph', { deck_id: 'open', slide_id: 'blue', id: 'c', spec: only }),
  ]) await resolve('apply_operations', input, signal);
  await resolve('create_graph', { id: 'g', spec: only }, signal);
  assert.deepEqual(asked, []);
  await resolve('apply_operations', compose(spec({ kind: 'graph', input: only })), signal);
  assert.deepEqual(asked.map(({ width, height, design, slides }) => ({ width, height, design, slides: slides.map(({ elements }) => elements) })), [{ width: 1280, height: 720, design: single.design, slides: [[]] }]);
  // Masters may have themes of their own, which change every color.
  await fixture({ designTokens }).resolve('apply_operations', compose(spec({ kind: 'part', spec: cards() })), signal);
  assert.equal(asked.length, 2);
});

test('an icon on a card stands out from the surfaces that cards have in the designs, whatever the theme makes of them', async () => {
  const { shown } = fixture();
  const over = (color, below, share, round) => [0, 2, 4].map((at) => round(parseInt(color.slice(at, at + 2), 16) * share + parseInt(below.slice(at, at + 2), 16) * (1 - share)).toString(16).padStart(2, '0')).join('');
  const panels = (at) => part({ kind: 'comparison_panels', panels: [0, 1].map((index) => ({ items: [{ text: 'A', ...(index === at ? { icon } : {}) }] })) });
  const colorOf = async (spec, colors) => (await shown('create_part', { spec, theme: { colors } }))[0].split(' ')[1];
  for (const [what, colors] of [
    ['white cards on a gray page', { dk1: '1D2935', lt1: 'E5E7EB', dk2: '465567', lt2: 'FFFFFF', accent1: '0EA5E9' }], ['dark cards on a dark page', { dk1: 'F9FAFB', lt1: '1F2937', dk2: 'D1D5DB', lt2: '0B1220', accent1: '2563EB' }],
    ['lighter cards on a dark page', { dk1: 'F2F4F8', lt1: '12161D', dk2: 'B4BCC8', lt2: '1E2530', accent1: '1D5093' }], ['a pale accent', { ...defaultThemeColors, accent1: 'CCFFCC' }],
  ]) {
    const { lt1, lt2, dk2, accent1 } = colors;
    for (const [place, spec, accent, surfaces] of [['a card', cards(), accent1, [lt2, lt1]], ['the left panel', panels(0), dk2, [lt2, lt1]], ['the right panel', panels(1), accent1, [over(accent1, lt1, 0.15, Math.round), lt2, lt1]]]) {
      const color = await colorOf(spec, colors);
      // Whichever way a program rounds the color that shows through.
      for (const surface of surfaces) for (const round of [Math.floor, Math.ceil]) { const ground = over(accent, surface, 0.14, round); assert.ok(contrastRatio(color, ground) >= 3, `${place}, ${what}: ${color} on ${ground}`); }
    }
  }
  // No color stands out from a light and from a dark surface. That of the cards in a deck without a preset decides.
  assert.equal(await colorOf(cards(), { dk1: '111827', lt1: 'FFFFFF', lt2: '1F2937', accent1: '2563EB' }), 'FFFFFF');
});

test('unknown names come in one error with their places and near names, and nothing is drawn', async () => {
  const { resolve, drawn } = fixture();
  const input = { deck_id: 'open', operations: [
    { op: 'add_part', slide_id: 'blue', spec: part({ kind: 'icon_cards', cards: [{ label: 'A', icon: { name: 'secure-shield' } }, { label: 'B', icon }, { label: 'C', icon: { name: 'secure-shield' } }] }) },
    { op: 'add_graph', slide_id: 'blue', spec: graph({ icon: { name: 'qqqq' } }) },
  ] };
  await assert.rejects(resolve('apply_operations', input, signal), { message: [
    '/operations/0/spec/data/cards/0/icon/name, /operations/0/spec/data/cards/2/icon/name: icon "secure-shield" is not in the installed Lucide library; near names: ShieldCheck, Shield, ShieldCog, ShieldHalf, ShieldKeyhole',
    '/operations/1/spec/nodes/0/icon/name: icon "qqqq" is not in the installed Lucide library; search for one with find_icons',
  ].join('\n') });
  await assert.rejects(resolve('layout_graph', { spec: graph({ icon: { name: 'databse' } }) }, signal), /^Error: \/spec\/nodes\/0\/icon\/name: icon "databse" .*near names: Database, /);
  assert.deepEqual(drawn, []);
});

test('a cloud icon goes in by its id, read once from the pack, in its own colors', async () => {
  const { resolve, shown, read, drawn } = fixture();
  const cloud = { name: 'aws/category/analytics' };
  const input = { deck_id: 'open', operations: [{ op: 'add_graph', slide_id: 'blue', spec: graph({ icon: { ...cloud, decorative: false } }) }, { op: 'add_part', slide_id: 'blue', spec: part({ kind: 'icon_cards', cards: [cloud, { name: 'azure/entra/id' }, icon].map((value) => ({ label: 'A', icon: value })) }) }] };
  const icons = iconsIn(await resolve('apply_operations', input, signal));
  assert.deepEqual(icons.slice(0, 3).map(shows), [cloud.name, cloud.name, 'azure/entra/id']);
  assert.deepEqual(icons.slice(0, 2).map(({ alt, decorative }) => [alt, decorative]), [['AWS Analytics', false], ['', true]]);
  assert.deepEqual([read, drawn.length], [[[cloud.name, 'azure/entra/id']], 1]);
  assert.deepEqual(await shown('create_part', { spec: part({ kind: 'icon_cards', cards: [{ label: 'A', icon: cloud }] }) }), [cloud.name]);
  assert.equal(read.length, 1);
  await assert.rejects(resolve('create_part', { spec: part({ cards: [{ icon: { name: 'aws/none' } }, { icon: { name: 'qqqq' } }] }) }, signal), { message: '/spec/data/cards/0/icon/name: icon "aws/none" is not in the catalog of cloud icons; search for one with find_icons\n/spec/data/cards/1/icon/name: icon "qqqq" is not in the installed Lucide library; search for one with find_icons' });
  const { graphIcon, namedIcon } = iconSchemas(fields);
  for (const schema of [graphIcon, namedIcon]) {
    assert.ok(schema.safeParse(cloud).success);
    assert.match(schema.safeParse({ ...cloud, color: '@accent1' }).error.issues[0].message, /^A cloud icon keeps its own colors/);
  }
});

test('the handle of an SVG in an icon field is drawn, other handles stay', async () => {
  const { vectors, drawn } = fixture();
  const input = { spec: part({ kind: 'icon_cards', cards: [{ asset_id: 'drawing', alt: 'Own' }, { asset_id: 'drawing' }, { asset_id: 'raster' }, icon].map((value) => ({ label: 'A', icon: value })) }) };
  const [first, second, ...others] = iconsIn(await vectors(input, signal));
  assert.deepEqual([shows(first), first.alt, first.mime_type, first.asset_id], ['own 112233 1', 'Own', 'image/png', undefined]);
  assert.deepEqual([shows(second), others], ['own 112233 1', [{ asset_id: 'raster' }, icon]]);
  assert.equal(drawn.length, 1);
  const plain = { spec: part({ cards: [{ icon }] }) };
  assert.equal(await vectors(plain, signal), plain);
});

test('an icon by name is the picture of add_picture, in the accent of its slide or what stands out there', async () => {
  const { resolve, drawn } = fixture();
  const placed = (slide_id, more) => ({ op: 'add_picture', slide_id, id: 'mark', icon: { ...icon, ...more }, alt: 'Protected' });
  const { operations } = await resolve('apply_operations', { deck_id: 'open', operations: [placed('blue'), placed('red'), placed('dark'), placed('blue', { color: '@accent2' }), placed('blue', { name: 'azure/entra/id' })] }, signal);
  for (const operation of operations) assert.deepEqual([Object.keys(operation).sort(), operation.alt], [['alt', 'base64', 'id', 'mime_type', 'op', 'slide_id'], 'Protected']);
  assert.deepEqual(operations.map(shows).map((text) => text.split(' ')[1]).filter(Boolean).slice(0, 2), ['0033AA', 'AA0011']);
  assert.equal(shows(operations[3]), 'shield-check 005544 1.8');
  assert.equal(shows(operations[4]), 'azure/entra/id');
  assert.ok(contrastRatio(shows(operations[2]).split(' ')[1], defaultThemeColors.dk1) >= 3, 'readable on the dark page');
  assert.equal(drawn.length, 4);
});

test('an icon is drawn once for all its uses, also in the next call, until 256 others have taken its place', async () => {
  const { shown, drawn } = fixture();
  const input = (icons) => ({ spec: part({ kind: 'icon_cards', cards: icons.map((value) => ({ label: 'A', icon: value })) }) });
  const first = await shown('create_part', input([icon, { name: 'ShieldCheck' }, { ...icon, alt: 'Described' }]));
  assert.deepEqual(drawn, [`shield-check ${defaultThemeColors.accent1} 1.8`]);
  assert.deepEqual(await shown('create_part', input([icon])), first.slice(0, 1), 'the call that applies a preview gets the same picture');
  assert.equal(drawn.length, 1);
  await shown('create_part', input([{ ...icon, color: '123456' }, { ...icon, stroke_width: 2 }]));
  assert.equal(drawn.length, 3, 'another color or stroke width is another picture');
  const others = Object.keys(lucideExports.icons).filter((name) => name !== 'ShieldCheck').slice(0, 255).map((name) => ({ name }));
  await shown('create_part', input([icon, ...others]));
  assert.equal(drawn.length, 258);
  await shown('create_part', input([icon]));
  assert.equal(drawn.length, 258, 'a use keeps an icon among the last 256');
  await shown('create_part', input([{ ...icon, color: '123456' }]));
  assert.equal(drawn.length, 259, 'the icons used longest ago are gone');
});

test('icons are drawn side by side as far as the core allows, and an aborted call or a failure ends the drawing', async () => {
  const wanted = Object.keys(lucideExports.icons).slice(0, 7);
  const input = { spec: part({ kind: 'icon_cards', cards: wanted.map((name) => ({ label: name, icon: { name } })) }) };
  // As sendTogether of the server: a failure cancels the other requests and is reported once they have ended.
  const together = async (outer, send) => {
    const others = new AbortController();
    const results = await Promise.allSettled(send(AbortSignal.any([outer, others.signal])).map((sent) => sent.catch((error) => { others.abort(); throw error; })));
    const failed = results.find(({ status }) => status === 'rejected');
    if (failed) throw failed.reason;
  };
  let running = 0;
  let most = 0;
  let started = 0;
  const onStart = new Map();
  const draw = async ({ base64 }, { signal: abort }) => {
    started += 1;
    most = Math.max(most, running += 1);
    onStart.get(started)?.();
    try {
      await new Promise((done, reject) => { const timer = setTimeout(done, 5); abort.addEventListener('abort', () => { clearTimeout(timer); reject(new Error('Operation cancelled')); }, { once: true }); });
      if (onStart.has('fail')) throw new Error('The core failed');
      return { base64, mime_type: 'image/png' };
    } finally { running -= 1; }
  };
  await fixture({ draw, together }).resolve('create_part', input, signal);
  assert.deepEqual([started, most, running], [7, 2, 0]);

  started = 0;
  const abort = new AbortController();
  onStart.set(4, () => abort.abort());
  await assert.rejects(fixture({ draw, together }).resolve('create_part', input, abort.signal), { message: 'Operation cancelled' });
  assert.ok(started <= 5 && running === 0, `${started} icons were started`);
  onStart.clear();

  started = 0;
  onStart.set('fail', undefined);
  await assert.rejects(fixture({ draw, together }).resolve('create_part', input, signal), { message: 'The core failed' });
  assert.ok(started <= 3 && running === 0, `${started} icons were started`);
});

test('layout_graph sends a small picture to the core and answers with the names', async () => {
  const { resolve, keepNames, drawn } = fixture();
  const prepared = { base64: 'AAAA', mime_type: 'image/png', alt: 'Kept' };
  const spec = { version: 1, title: 'T', nodes: [{ id: 'a', label: 'A', icon: { name: 'cloud', color: '@accent2' } }, { id: 'b', label: 'B', icon: prepared }, { id: 'c', label: 'C', icon: { name: 'database', alt: 'Records' } }] };
  const input = { input: spec };
  assert.equal(await resolve('layout_graph', input, signal), input, 'the names are checked and stay');
  let sent;
  const answer = await keepNames(spec, async (value) => { sent = value; return { ...value, nodes: value.nodes.toReversed().map((node) => ({ ...node, x: 0 })) }; });
  assert.deepEqual(sent.nodes[1].icon, prepared);
  for (const index of [0, 2]) {
    assert.deepEqual(Object.keys(sent.nodes[index].icon).sort(), ['alt', 'base64', 'mime_type']);
    assert.ok(sent.nodes[index].icon.base64.length < 100);
  }
  assert.deepEqual(answer.nodes, spec.nodes.toReversed().map((node) => ({ ...node, x: 0 })));
  assert.deepEqual(drawn, []);
  // A prepared icon stays what it is, also one that is just the picture that stood for a name in an earlier call.
  const again = { ...spec, nodes: [spec.nodes[0], { id: 'b', label: 'B', icon: sent.nodes[0].icon }, { id: 'd', label: 'D', icon: sent.nodes[2].icon }] };
  assert.deepEqual(await keepNames(again, async (value) => value), again);
});

test('a guided deck with icons by name gets readable notes, unless its input chooses them', () => {
  const input = { title: 'T', slides: [] };
  assert.equal(guidedNotes(input, false), input);
  assert.deepEqual(guidedNotes(input, true), { ...input, authoring: { ledger_notes: 'summary' } });
  for (const ledger_notes of ['full', 'summary', 'none']) {
    const chosen = { ...input, authoring: { ledger_notes } };
    assert.equal(guidedNotes(chosen, true), chosen);
  }
  assert.deepEqual(guidedNotes({ ...input, authoring: { context: 'reading', ledger_notes: null } }, true).authoring, { context: 'reading', ledger_notes: 'summary' });
  assert.deepEqual(guidedNotes({ ...input, authoring: {} }, true).authoring, { density: 'comfortable', ledger_notes: 'summary' }, 'an empty authoring asks for the default typography');
});

const fields = { base64: z.string().min(1), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().max(500), decorative: z.boolean(), asset_id: z.string(), color: z.string().regex(/^(?:[0-9a-fA-F]{6}|@accent[1-6])$/) };

test('an icon field takes one of its three forms, and a picture field refuses a name with what it wants', () => {
  const { graphIcon, graphPicture } = iconSchemas(fields);
  const prepared = { base64: 'AAAA', mime_type: 'image/png' };
  const accepts = (schema, value) => schema.safeParse(value).success;
  for (const value of [icon, { ...icon, color: '@accent1', stroke_width: 1, alt: 'A', decorative: false }, prepared, { ...prepared, alt: '', decorative: true }, { asset_id: 'handle' }, { asset_id: 'handle', mime_type: 'image/png' }]) assert.ok(accepts(graphIcon, value), JSON.stringify(value));
  for (const value of [{}, { ...icon, ...prepared }, { ...icon, asset_id: 'handle' }, { ...icon, mime_type: 'image/png' }, { ...prepared, asset_id: 'handle' }, { base64: 'AAAA' }, { ...prepared, color: '@accent1' }, { asset_id: 'handle', stroke_width: 2 }, { ...icon, stroke_width: 4 }, { ...icon, color: 'blue' }, { name: '' }, { ...icon, size: 24 }]) assert.ok(!accepts(graphIcon, value), JSON.stringify(value));
  for (const value of [prepared, { asset_id: 'handle' }]) assert.ok(accepts(graphPicture, value), JSON.stringify(value));
  const wants = /^This field takes a picture \(base64 with mime_type, or the asset_id of a registered PNG or JPEG\), not an icon by name/;
  assert.match(graphPicture.safeParse(icon).error.issues[0].message, wants);
  const block = z.object({ kind: z.literal('image'), base64: z.string() }, pictureOnly).strict();
  assert.match(block.safeParse({ kind: 'image', ...icon }).error.issues.find(({ code }) => code === 'unrecognized_keys').message, wants);
  assert.match(block.safeParse({ kind: 'image', base64: 'AAAA', nome: 'x' }).error.issues[0].message, /Unrecognized key/);

  // What a tool publishes: the fields once, and the picture as the icon without the name.
  const published = z.toJSONSchema(z.object({ icon: graphIcon.optional(), other: graphIcon, image: graphPicture }), { io: 'input', reused: 'ref' });
  const definitions = Object.values(published.$defs).filter(({ properties }) => properties?.base64);
  assert.equal(definitions.length, 1);
  assert.deepEqual(definitions[0].oneOf.map(({ required }) => required), [['name'], ['asset_id'], ['base64', 'mime_type']]);
  assert.deepEqual(published.properties.image.not, { required: ['name'] });
  assert.equal(published.properties.image.$ref, published.properties.other.$ref);
});

test('the catalog schemas offer the same forms, and the examples of the catalog use names of the library', () => {
  const picture = { type: 'object', additionalProperties: false, description: 'A picture.', properties: { base64: { type: 'string' }, asset_id: { type: 'string' } } };
  const published = catalogIcon(picture, fields.color);
  assert.deepEqual(Object.keys(published.properties), ['name', 'color', 'stroke_width', 'base64', 'asset_id']);
  assert.deepEqual(published.oneOf.map(({ required }) => required), [['name'], ['asset_id'], ['base64', 'mime_type']]);
  assert.match(published.description, /by name.*A picture\.$/);
  const card = { icon: { anyOf: [{ $ref: '#/$defs/GraphIcon' }, { type: 'null' }] }, image: { anyOf: [{ $ref: '#/$defs/GraphIcon' }, { type: 'null' }] } };
  catalogPicture(card);
  assert.deepEqual(card.icon.anyOf[0], { $ref: '#/$defs/GraphIcon' });
  assert.deepEqual(card.image.anyOf[0].not, { required: ['name'] });
  const column = { image: { $ref: '#/$defs/GraphIcon' }, label: { type: 'string' } };
  catalogPicture(column);
  assert.deepEqual(column.image.not, { required: ['name'] });

  const items = (count) => Array.from({ length: count }, (_, index) => ({ label: `${index}` }));
  const catalog = { version: 1, presets: [
    { id: 'list-horizontal/icon-cards', example: { title: 'T', data: { kind: 'icon_cards', cards: items(3) } } }, { id: 'list/icon-rows', example: { data: { kind: 'icon_rows', rows: items(3) } } },
    { id: 'list-horizontal/icon-columns', example: { data: { kind: 'icon_columns', items: items(3) } } }, { id: 'flow/cards', example: { data: { kind: 'step_cards', steps: items(3) } } },
    { id: 'contrast/panels', example: { data: { kind: 'comparison_panels', panels: [{ label: 'L', items: items(4) }, { label: 'R', items: items(4) }] } } }, { id: 'flow/process', example: { data: { kind: 'items', items: items(3) } } }, { id: 'flow/cards' },
  ] };
  const before = structuredClone(catalog);
  const shown = withExampleIcons(catalog);
  assert.deepEqual(catalog, before);
  assert.deepEqual(shown.presets.map((preset) => iconsIn(preset).length), [3, 3, 3, 3, 8, 0, 0]);
  assert.equal(shown.presets[0].example.title, 'T');
  const kebab = (name) => name.replace(/([a-z0-9])([A-Z])|([a-zA-Z])(\d)/g, '$1$3-$2$4').toLowerCase();
  const present = new Set(Object.keys(lucideExports.icons).map(kebab));
  for (const { name } of iconsIn(shown)) assert.ok(present.has(name), name);
});
