import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
import { tmpdir } from 'node:os';
import { extname, join, resolve } from 'node:path';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { AjvJsonSchemaValidator } from '@modelcontextprotocol/sdk/validation/ajv';
import { answerFor, removedTools, tableForDocs } from './removed-tools.mjs';
import { register } from './testing/edits.mjs';

const coreEnvironment = process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined;
// What only the caller knows, in a form that every schema takes.
const known = { deck_id: randomUUID(), expected_revision: 0, expected_hash: 'a'.repeat(64), document_json: '{}', asset_id: randomUUID(), source_id: randomUUID(), attachment_ids: ['a0123456789abcdef'], assets: [{ path: 'logo.png' }], text: 'a slide' };
const removed = Object.keys(removedTools);

const exampleSvg = removedTools.create_asset.example.assets[0].base64;

async function server(run, args = []) {
  const client = new Client({ name: 'removed-tools', version: '1.0.0' });
  await client.connect(new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), ...args], stderr: 'pipe', env: coreEnvironment }));
  const send = (name, input = {}) => client.callTool({ name, arguments: input });
  const call = async (name, input) => {
    const { isError, content: [{ text }] } = await send(name, input);
    assert.ok(!isError, `${name}: ${text.slice(0, 2000)}`);
    return JSON.parse(text);
  };
  try { await run({ client, send, call }); } finally { await client.close(); }
}

test('a removed name is no tool, and its example is a call that the server takes', { timeout: 60000 }, async () => {
  await server(async ({ client }) => {
    const tools = new Map((await client.listTools()).tools.map(tool => [tool.name, tool.inputSchema]));
    const validators = new AjvJsonSchemaValidator();
    for (const [name, { tool, given, example, only }] of Object.entries(removedTools)) {
      assert.ok(!tools.has(name), `${name} is a tool`);
      assert.ok(tools.has(tool), `${name}: ${tool} is no tool`);
      const input = { ...Object.fromEntries(given.map(field => [field, known[field]])), ...example };
      if (name === 'edit_image') input.assets = [{ asset_id: known.asset_id, params: { grayscale: true } }];
      if (name === 'register_review_attachments') input.assets = [{ deck_id: known.deck_id, review_attachment: known.attachment_ids[0] }];
      const { valid, errorMessage } = validators.getValidator(tools.get(tool))(input);
      assert.ok(valid, `${name}: ${errorMessage}`);
      if (tool === 'apply_operations') assert.deepEqual(only, [...new Set(example.operations.map(({ op }) => op))], name);
    }
  }, ['--tool-profile', 'full', '--review-mode', 'on']);
});

test('the examples do their work in the core, and the answers of an old name change nothing', { timeout: 120000 }, async () => {
  const folder = await mkdtemp(join(tmpdir(), 'aislide-removed-'));
  await server(async ({ client, send, call }) => {
    const listed = (await client.listTools()).tools;
    let { deck_id, revision, hash } = await call('create_presentation', { title: 'Synthetic' });
    const apply = async operations => {
      const answer = await call('apply_operations', { deck_id, expected_revision: revision, expected_hash: hash, operations });
      ({ revision, hash } = answer);
      return answer;
    };
    ({ revision, hash } = await call('edit_slides', { deck_id, expected_revision: 0, operations: [{ op: 'insert', id: 's2', title: 'Edited' }, { op: 'insert', id: 'composed', title: 'Composed' }, ...Array.from({ length: 7 }, (_, index) => ({ op: 'insert', id: `more-${index}`, title: 'More' }))] }));
    for (const name of removed) {
      const expected = answerFor(name);
      // A call with arguments of any form is answered, and so is a question for the schema.
      for (const input of [{}, { deck_id, slide_id: 's2', unknown: [1] }]) assert.deepEqual(await send(name, input), { isError: true, content: [{ type: 'text', text: expected }] }, name);
      const asked = await send('get_tool_schema', { name });
      assert.deepEqual([asked.isError, asked.content[0].text], [true, expected], name);
      const found = await call('discover_tools', { query: name });
      assert.deepEqual(found.unavailable, [{ name, use: expected }], name);
      assert.ok(!found.tools.some(hit => hit.name === name), name);
      // The operation that took its place is the first hit, with the call for its fields.
      if (removedTools[name].only?.[0] === name) {
        assert.deepEqual([found.tools[0].operation, found.tools[0].tool], [name, 'apply_operations'], name);
        const { tool, arguments: input } = found.tools[0].show_with;
        const { inputSchema } = await call(tool, input);
        assert.ok(inputSchema.properties.operations.items.oneOf.some(({ properties, description }) => properties.op.const === name && description), name);
      }
    }
    assert.equal((await call('get_deck_summary', { deck_id })).revision, revision);
    assert.deepEqual((await client.listTools()).tools, listed, 'no old name is listed, and reading an operation lists nothing');
    assert.equal(answerFor('constructor'), undefined);
    assert.equal(answerFor('add_asset'), undefined);

    // The examples, in an order in which each finds what it names.
    const frame = { x: 40, y: 60, width: 120, height: 80 };
    const text = id => ({ type: 'text', id, ...frame, text: 'Words', font_size: 24, color: '@dk1', bold: false });
    await apply([{ op: 'add_elements', slide_id: 's2', elements: [text('t'), text('old'), { type: 'table', id: 'table', ...frame, width: 400, rows: [['A', 'B'], ['1', '2']], font_size: 16 },
      { type: 'chart', id: 'chart', ...frame, width: 500, height: 300, kind: 'column', categories: ['Q1'], series: [{ name: 'Orders', values: [1] }] },
      { type: 'connector', id: 'line', ...frame, color: '@dk1', stroke_width: 1, arrow: false }] }]);
    const example = name => removedTools[name].example.operations;
    await apply(example('add_elements'));
    await apply([{ op: 'set_surface', slide_id: 's2', ids: ['box'], surface: { fill: '@accent2' } }, { op: 'remove_elements', slide_id: 's2', ids: ['box'] },
      { op: 'add_elements', slide_id: 's2', elements: [{ ...text('box'), type: 'shape', preset: 'roundRect', fill: '@lt2', stroke: '@dk1', stroke_width: 1 }] }]);
    for (const name of ['set_frame', 'set_frames', 'set_text_style', 'set_surface', 'set_effects', 'set_text_padding', 'set_rich_text', 'set_slide_background', 'set_connector', 'add_picture', 'set_picture_crop', 'set_hyperlink', 'set_shape_adjustment',
      'update_chart', 'remove_elements', 'update_notes', 'set_table_headers', 'set_accessibility', 'add_part', 'update_part', 'add_graph', 'update_graph', 'add_object', 'add_diagram', 'set_proofing_language']) await apply(example(name));
    assert.deepEqual(example('create_object'), example('add_object'));
    const { composed, ...answer } = await apply(example('compose_slide').map(operation => ({ ...operation, slide_id: 'composed' })));
    assert.deepEqual([composed.map(({ slide_id }) => slide_id), answer.revision], [['composed'], revision]);
    assert.deepEqual(composed[0].element_ids, (await call('get_deck_summary', { deck_id, slide_id: 'composed' })).elements.filter(({ parent_id }) => !parent_id).map(({ id }) => id));
    assert.ok(composed[0].element_ids.includes('page-title'));

    // The graph is read with what its update has to pass, and an update without the hash is told where it stands.
    const { hash: read, revision: at, spec } = await call('get_document', { deck_id, slide_id: 's2', id: 'map' });
    assert.deepEqual([at, read], [revision, hash]);
    const operations = [{ op: 'update_graph', slide_id: 's2', id: 'map', spec: { ...spec.data.graph, title: 'Other path' } }];
    const refused = await send('apply_operations', { deck_id, expected_revision: at, operations });
    assert.ok(refused.isError && /the hash that the last edit or get_deck_summary gave.*expected_hash/s.test(refused.content[0].text), refused.content[0].text);
    ({ revision, hash } = await call('apply_operations', { deck_id, expected_revision: at, expected_hash: read, operations }));

    // The reads and checks, each with what its former tool answered.
    await call('export_file', { deck_id, filename: 'examples.pptx' });
    const { asset_id } = await register(call, { path: 'examples.pptx' });
    const now = (name, more = {}, instead = {}) => {
      const { tool, given, example } = removedTools[name];
      const values = { ...known, deck_id, expected_revision: revision, asset_id, ...more };
      return call(tool, { ...Object.fromEntries(given.map(field => [field, values[field]])), ...example, ...instead });
    };
    for (const name of ['transform_graph', 'format_text_element', 'replace_element_text', 'set_table_cell_text']) ({ revision, hash } = await now(name));
    const { slide, parts } = await call('get_document', { deck_id, slide_id: 's2' });
    const { text: words, format: { paragraphs: [{ runs: [{ style }] }] } } = slide.elements.find(({ id }) => id === 't');
    assert.deepEqual([words, style.bold, style.language, slide.elements.find(({ id }) => id === 'table').rows[1][1]], ['New words', true, 'ja-JP', '3']);
    assert.deepEqual(parts.find(({ element_id }) => element_id === 'map').spec.data.graph.nodes.map(({ id }) => id), ['app', 'store', 'cache']);
    const whole = await now('get_deck');
    assert.deepEqual([whole.revision, whole.hash, whole.deck.slides.length], [revision, hash, 10]);
    for (const name of ['list_decks', 'list_assets']) {
      const { decks, assets } = await now(name);
      assert.deepEqual([decks.map(deck => deck.deck_id), assets.map(asset => asset.asset_id)], [[deck_id], [asset_id]]);
    }
    assert.equal((await now('get_graph')).spec.data.graph.title, 'Other path');
    const session = await now('get_session_recovery');
    assert.deepEqual([session.format, session.document], ['aislide.session', whole]);
    const recovered = await now('recover_session', { document_json: JSON.stringify(session) });
    assert.deepEqual([recovered.revision, recovered.hash, recovered.can_undo], [revision, hash, true]);
    assert.equal((await now('verify_recovery', { document_json: JSON.stringify(whole) })).can_undo, false);
    assert.equal((await call('get_deck_summary', { deck_id: (await now('set_capacity_profile')).deck_id })).capacity_profile, 'standard');
    const checked = await now('validate_deck');
    assert.deepEqual(Object.keys(checked), ['deck_id', 'revision', 'hash', 'layout', 'measurements']);
    assert.deepEqual((await now('measure_layout')).measurements, checked.measurements);
    // The deck has more pages than one layout report takes: the first eight are checked, the other checks look at them all.
    const { layout, ...others } = await call('preflight_presentation', { deck_id, checks: ['layout', 'measurements', 'accessibility', 'personal_data'] });
    assert.deepEqual([layout, layout.page_scope], [checked.layout, { total: 10, selected: 8, unselected: 2 }]);
    assert.deepEqual(others.measurements, checked.measurements);
    assert.deepEqual((await call('preflight_presentation', { deck_id, options: { page_indices: [8, 9] } })).layout.page_scope, { total: 10, selected: 2, unselected: 8 });
    assert.ok((await now('check_accessibility')).accessibility.contrast_checked > 0);
    assert.equal((await now('inspect_document')).personal_data.findings.find(({ category }) => category === 'definition').managed_parts, whole.parts.length);
    for (const name of ['render_element_preview', 'compute_chart_presentation']) assert.equal((await now(name)).images.length, 1);
    // The catalogs and helpers.
    const profile = (await now('capacity_profiles')).limits.capacity_profiles;
    assert.deepEqual([profile.default, profile.large.slides], ['large', 256]);
    assert.ok((await now('design_capabilities')).fields.field_kinds.includes('slidenum'));
    const { shapes, charts, table } = (await now('object_catalog')).shapes;
    assert.deepEqual([shapes.find(({ id }) => id === 'roundRect').adjustments, charts.length, table], [{ adj: 16667 }, 24, { max_rows: 12, max_columns: 8 }]);
    assert.deepEqual(await now('provider_status'), await now('segmentation_status'));
    for (const model of Object.values((await now('provider_status')).models)) assert.equal(typeof model.configured, 'boolean');
    assert.equal((await now('sample_report')).name, 'compile_report');
    assert.equal(JSON.parse((await client.readResource({ uri: 'aislide://report/example' })).contents[0].text).sections.length, 12);
    assert.equal((await now('best_practice_profiles')).profiles.length, 4);
    assert.equal((await now('proposal_guide')).goals.length, 5);
    assert.equal((await now('recipe_catalog')).recipes.length, 10);
    assert.ok((await now('component_styles')).component_profile.roles.title.frame);
    assert.ok((await now('design_tokens')).frames.title);
    assert.equal((await now('design_presets')).presets.length, 7);
    assert.ok((await now('design_defaults')).presets[0].design.layouts[1].elements.length);
    const [diagram] = (await now('graph_catalog')).presets;
    assert.deepEqual([diagram.examples.length, diagram.limits.nodes, diagram.canvas.width, diagram.data_schema.properties.kind.const], [3, 48, 1152, 'diagram']);
    const proof = await now('import_proofing_dictionary');
    assert.deepEqual([proof.sample_dictionary, proof.issues.map(({ word }) => word)], [false, ['a']]);
    assert.equal((await now('set_layout_patterns')).total, 61);
    // Files in and out, and icons.
    const opened = await now('open_pptx');
    assert.deepEqual([opened.format, opened.slides], ['pptx', 10]);
    await call('close_deck', { deck_id: opened.deck_id });
    assert.deepEqual(Object.keys(await now('inspect_master_source')), ['asset_id', 'format', 'masters']);
    assert.deepEqual((await now('inspect_pptx_fonts')).fonts.fonts, []);
    assert.deepEqual((await now('list_fonts')).embedded_fonts, []);
    assert.ok((await now('export_pptx')).path.endsWith('deck.pptx'));
    assert.equal((await call('get_deck_summary', { deck_id })).last_export.revision, revision);
    await now('export_template');
    const template = await register(call, { path: 'deck.potx' });
    assert.ok((await now('inspect_template', { asset_id: template.asset_id })).template.layouts.length);
    const started = await now('import_template', { asset_id: template.asset_id });
    assert.deepEqual([started.format, started.revision, started.template_effects.removed], ['potx', 0, { transitions: 0, animations: 0 }]);
    await call('close_deck', { deck_id: started.deck_id });
    const { files: [pdf] } = await now('export_static');
    assert.deepEqual([pdf.filename, pdf.page_indices, (await readFile(pdf.path)).subarray(0, 5).toString()], ['deck.pdf', [0], '%PDF-']);
    await writeFile(join(folder, 'logo.png'), Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAAAAAA6fptVAAAACklEQVR4nGNgAAAAAgABSK+kcQAAAABJRU5ErkJggg==', 'base64'));
    const { assets: [logo] } = await now('register_asset');
    assert.deepEqual([logo.name, logo.width, logo.height], ['logo.png', 1, 1]);
    const { assets: [gray] } = await now('edit_image', { assets: [{ asset_id: logo.asset_id, params: { grayscale: true } }] });
    assert.deepEqual([gray.source_asset_id, gray.width], [logo.asset_id, 1]);
    const { assets: [vector] } = await now('create_asset');
    assert.deepEqual([vector.format, vector.width, vector.height], ['svg', 640, 640]);
    assert.equal((await now('create_graph_icon')).assets[0].asset_id, vector.asset_id);
    ({ revision, hash } = await call('add_asset', { deck_id, expected_revision: revision, slide_id: 's2', id: 'vector', asset_id: vector.asset_id, alt: 'A square', size: 64 }));
    await apply(example('lucide_icon_assets'));
    await apply([{ op: 'add_part', slide_id: 's2', id: 'marked', spec: { version: 1, preset: 'list/icon-rows', title: 'Marked', data: { kind: 'icon_rows', rows: [{ label: 'Own', icon: { asset_id: vector.asset_id } }, { label: 'Named', icon: { name: 'ShieldCheck' } }] } } }]);
    const pictures = new Map((await call('get_document', { deck_id, slide_id: 's2' })).slide.elements.filter(({ type }) => type === 'picture').map(picture => [picture.id, picture]));
    assert.equal(Buffer.from(pictures.get('vector').svg, 'base64').toString(), Buffer.from(exampleSvg, 'base64').toString());
    assert.deepEqual([pictures.get('mark').mime_type, pictures.get('mark').alt], ['image/png', 'Protected']);
    assert.equal((await now('lucide_icons')).icons[0].name, 'ShieldCheck');
    assert.ok((await now('architecture_icons')).icons.every(({ name }) => name.startsWith('azure/')));
    assert.ok((await now('architecture_icon_assets')).icons.some(({ name }) => name === 'aws/category/analytics'));
    const { source_id } = await call('ingest_source', { name: 'a.csv', format: 'csv', base64: Buffer.from('a,b\n1,2').toString('base64') });
    assert.equal((await now('close_source', { source_id })).closed, source_id);
    const { presets: [{ example: dashboard }] } = await call('part_catalog', { preset_id: 'interactive/dashboard' });
    await apply([{ op: 'add_part', slide_id: 'more-0', id: 'lab', spec: dashboard }]);
    for (const [index, name] of ['export_powerpoint_interactive', 'compile_interactive', 'powerpoint_addin_manifest', 'export_copilot_interactive'].entries())
      assert.equal((await now(name, {}, { filename: `lab-${index}.pptx` })).paths.length, name === 'export_copilot_interactive' ? 2 : 3, name);
    assert.equal((await now('replace_deck')).revision, revision + 1);
  }, ['--output-dir', folder, '--asset-dir', folder]);
  await rm(folder, { recursive: true, force: true });
});

test('a search finds what an operation or a tool is named and what it is for, the nearest first, with any word of the query', { timeout: 60000 }, async () => {
  await server(async ({ call }) => {
    const hits = async (query, more) => (await call('discover_tools', { query, ...more })).tools.map(hit => hit.name ?? `${hit.operation} (operation)`);
    for (const [query, ...first] of [['crop', 'set_picture_crop (operation)'], ['chart', 'update_chart (operation)'], ['notes', 'update_notes (operation)'], ['alt text', 'set_accessibility (operation)'], ['hyperlink', 'set_hyperlink (operation)'],
      ['background', 'set_slide_background (operation)'], ['part_catalog', 'part_catalog'], ['move', 'set_frame (operation)'], ['move element', 'set_frame (operation)'], ['add slide', 'edit_slides'], ['delete slide', 'edit_slides'], ['delete element', 'remove_elements (operation)']]) assert.deepEqual((await hits(query)).slice(0, first.length), first, query);
    for (const [query, ...expected] of [['part', 'part_catalog', 'add_part (operation)'], ['table', 'edit_table', 'add_elements (operation)'], ['image', 'add_picture (operation)', 'preset_photos'], ['swimlane', 'add_part (operation)'], ['resize', 'set_frame (operation)', 'resize_canvas'],
      ['diagram', 'add_graph (operation)', 'layout_graph'], ['text color', 'set_text_style (operation)']]) for (const name of expected) assert.ok((await hits(query)).includes(name), `${query}: ${name}`);
    // Plain words of somebody who asks for a change: the right one is among the first three.
    for (const [query, expected] of [['change the theme', 'apply_theme'], ['replace a word everywhere', 'replace_text'], ['align three boxes', 'edit_selection'], ['answer a comment', 'reply_comment'], ['resize to 4:3', 'resize_canvas'],
      ['page size', 'resize_canvas'], ['find and replace', 'replace_text'], ['logo', 'add_picture (operation)'], ['personal data', 'preflight_presentation'], ['open decks', 'get_deck_summary'],
      ['move a box', 'set_frame (operation)'], ['move a text', 'set_frame (operation)'], ['change the color of a box', 'set_surface (operation)'], ['list open decks', 'get_deck_summary'], ['open a file', 'open_presentation'], ['delete a slide', 'edit_slides'],
      ['theme colors', 'get_design'], ['design presets', 'get_design'], ['which shapes are there', 'authoring_capabilities'], ['limits', 'authoring_capabilities'], ['column layout', 'layout_patterns'], ['spelling dictionary', 'proof_text'], ['page recipes', 'recommend_recipes'],
      // What the tools that are gone were found by.
      ['proofing language', 'set_text_style (operation)'], ['insert an arrow', 'add_elements (operation)'], ['insert a text box', 'add_elements (operation)'], ['insert a table', 'add_elements (operation)'], ['insert chart', 'add_elements (operation)'],
      ['process diagram', 'add_part (operation)'], ['align nodes', 'apply_graph'], ['move a node', 'apply_graph'], ['graph operations', 'apply_graph'], ['provider', 'authoring_capabilities'], ['chart types', 'authoring_capabilities'],
      ['customer template', 'open_presentation'], ['import a template', 'open_presentation'], ['inspect font', 'inspect_file'], ['embedded fonts', 'get_design'], ['register a file', 'register_assets'], ['svg', 'register_assets'], ['edit an image', 'prepare_assets'], ['grayscale', 'prepare_assets'],
      ['close source', 'close_asset'], ['find an icon', 'find_icons'], ['azure icon', 'find_icons'], ['save the deck as pdf', 'export_file'], ['export png', 'export_file'], ['save a template', 'export_file'], ['add-in', 'export_interactive'], ['copilot', 'export_interactive'],
      ['開く', 'open_presentation'], ['書き出し', 'export_file'], ['アイコン', 'find_icons'], ['画像', 'preset_photos'],
      ['set cell text', 'edit_table'], ['bold word', 'format_text'], ['design tokens', 'get_design']]) assert.ok((await hits(query)).slice(0, 3).includes(expected), `${query}: ${await hits(query)}`);
    const { inputSchema } = await call('get_tool_schema', { name: 'apply_operations', complete: true });
    for (const { properties, description } of inputSchema.properties.operations.items.oneOf) assert.ok(description && (await hits(properties.op.const))[0] === `${properties.op.const} (operation)`, `${properties.op.const} has a text and is found`);
    // Without words the tools come first, and the operations end the list.
    const all = await call('discover_tools', { limit: 20 });
    assert.ok(all.tools.every(({ name }) => name));
    assert.equal((await hits('', { offset: all.total - 1 }))[0], 'remove_elements (operation)');
    const some = await call('discover_tools', { query: 'padding zzzz' });
    assert.deepEqual([some.tools[0].operation, some.unmatched_terms], ['set_text_padding', ['zzzz']]);
    const none = await call('discover_tools', { query: 'zzzz' });
    assert.deepEqual([none.total, none.tools, none.unmatched_terms], [0, [], ['zzzz']]);
  });
});

test('a tool whose mode is off is found with the way to switch it on', { timeout: 60000 }, async () => {
  await server(async ({ send, call }) => {
    const name = 'open_review';
    const [{ text }] = (await send(name, {})).content;
    assert.match(text, /--review-mode on/);
    const { tools, unavailable } = await call('discover_tools', { query: name });
    assert.deepEqual([unavailable, tools.some(hit => hit.name === name)], [[{ name, use: text }], false]);
    const asked = await send('get_tool_schema', { name });
    assert.deepEqual([asked.isError, asked.content[0].text], [true, text]);
  });
});

test('docs/api.md holds the table of the removed names', async () => {
  const text = (await readFile('docs/api.md', 'utf8')).replaceAll('\r\n', '\n');
  assert.ok(text.includes(`\n### Removed Tools\n`));
  assert.ok(text.includes(`\n${tableForDocs()}\n`), 'write tableForDocs() of tools/removed-tools.mjs into docs/api.md');
});

test('no text and no script calls a removed name a tool', { timeout: 60000 }, async () => {
  const files = async (folder, ...extensions) => (await readdir(folder, { recursive: true })).filter(file => extensions.includes(extname(file))).map(file => join(folder, file));
  const texts = new Map();
  for (const file of [...await files('docs', '.md'), ...await files('.github/skills', '.md'), ...await files('crates', '.rs'), ...(await files('tools', '.mjs')).filter(file => !/removed-tools/.test(file)), 'README.md', 'packages/client/README.md'])
    texts.set(file, (await readFile(file, 'utf8')).replaceAll('\r\n', '\n').replace(`${tableForDocs()}\n`, ''));
  await server(async ({ client }) => {
    for (const { name, description, inputSchema } of (await client.listTools()).tools) texts.set(`the tool ${name}`, `${description} ${JSON.stringify(inputSchema)}`);
    texts.set('the instructions', client.getInstructions());
    for (const { name } of (await client.listPrompts()).prompts) texts.set(`the prompt ${name}`, (await client.getPrompt({ name })).messages.map(({ content }) => content.text).join('\n'));
  }, ['--tool-profile', 'full', '--review-mode', 'on', '--proposal-mode', 'on']);
  const operations = new Set(Object.values(removedTools).flatMap(({ only = [] }) => only));
  // Requests and functions of the core keep their names, which its code and its docs may say, and so do methods of a library (.name). A client reads the other texts.
  const rust = [...texts].filter(([file]) => file.endsWith('.rs')).map(([, text]) => text).join('\n');
  const inCore = new Set(removed.filter(name => new RegExp(`\\bfn ${name}\\b|\\b${name.replace(/(?:^|_)([a-z])/g, (_, letter) => letter.toUpperCase())} \\{`).test(rust)));
  const forClients = where => /^the |skills/.test(where);
  // How a text speaks of a tool: "the tool x", "x tool", "call x", a tools/call request, a call in a script, a question for its schema.
  const asTool = name => new RegExp([`\\b[Tt]ools? \`?${name}\\b`, `\\b${name}\`?(?: MCP)? tools?\\b`, `\\bMCP(?::| tool|では|の)? ?\`?${name}\\b`, `\\b${name}\`?(?:による|では|で|を|が|は)`, `\\b[Cc]all(?:s|ed|ing)? \`?${name}\\b`, `"name": ?"${name}"`, `\\b(?:call|callTool|refused|invoke)\\(\\s*(?:\\{ ?name: ?)?'${name}'`, `\\{name:"${name}"`, `name: '${name}', arguments`].join('|'));
  for (const [where, text] of texts) for (const name of removed) {
    const found = (operations.has(name) || inCore.has(name) && !forClients(where) ? asTool(name) : new RegExp(`(?<!\\.)\\b${name}\\b`)).exec(text);
    assert.ok(!found, `${where}: ${found && text.slice(Math.max(0, found.index - 60), found.index + 80)}`);
  }
});
