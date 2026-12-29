import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { z } from 'zod';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { ToolListChangedNotificationSchema } from '@modelcontextprotocol/sdk/types.js';
import { AjvJsonSchemaValidator } from '@modelcontextprotocol/sdk/validation/ajv';
import { askableNames, help, onRequest, publishedSchema, seldom } from './tool-schemas.mjs';

const json = schema => z.toJSONSchema(schema, { target: 'draft-2020-12', io: 'input', reused: 'ref' });
const validators = new AjvJsonSchemaValidator();
const accepts = (schema, value) => validators.getValidator(schema)(value).valid;

const id = z.string().min(1).max(80);
const color = z.string().regex(/^(?:[0-9a-fA-F]{6}|@(?:dk1|lt1|accent[1-6]))$/);
const glow = z.object({ color, size: z.number().min(0).max(100) }).strict().meta(onRequest('Its fields: ask for glow.', ['glow']));
const look = z.object({ fill: color.optional(), line: color.optional(), glow: glow.optional() }).strict();
const shape = z.discriminatedUnion('type', [
  z.object({ type: z.literal('text'), id, text: z.string().max(40), look: look.optional() }).strict(),
  z.object({ type: z.literal('rect'), id, look: look.optional() }).strict(),
  z.object({ type: z.literal('table'), id, rows: z.array(z.array(z.string())), look: look.optional() }).strict(),
]);
const data = z.discriminatedUnion('kind', [
  z.object({ kind: z.literal('steps'), steps: z.array(z.string().max(80)).min(2).max(5) }).strict(),
  z.object({ kind: z.literal('bars'), values: z.array(z.number()).min(1), unit: z.string() }).strict(),
]).meta(onRequest('The other fields depend on kind.'));
const operation = z.discriminatedUnion('op', [
  z.object({ op: z.literal('add'), slide_id: id, shapes: z.array(shape) }).strict(),
  z.object({ op: z.literal('add_part'), slide_id: id, data }).strict(),
  z.object({ op: z.literal('remove'), slide_id: id, ids: z.array(id) }).strict(),
]);
const batch = json(z.object({ deck_id: z.string().uuid(), operations: z.array(operation).min(1) }).strict());
const deck_id = '11111111-1111-4111-8111-111111111111';
const calls = {
  text: { op: 'add', slide_id: 's', shapes: [{ type: 'text', id: 'a', text: 'Words', look: { fill: '@accent1', glow: { color: 'FF0000', size: 4 } } }] },
  table: { op: 'add', slide_id: 's', shapes: [{ type: 'table', id: 'a', rows: [['x']] }] },
  steps: { op: 'add_part', slide_id: 's', data: { kind: 'steps', steps: ['One', 'Two'] } },
  bars: { op: 'add_part', slide_id: 's', data: { kind: 'bars', values: [1, 2], unit: 'h' } },
  remove: { op: 'remove', slide_id: 's', ids: ['a'] },
};
const views = [{}, { complete: true }, { only: ['table'] }, { only: ['steps'], narrow: true }, { only: ['add_part'], narrow: true }, { only: ['add', 'text'], narrow: true }, { only: ['glow'], narrow: true }, { only: ['bars'] }];

test('no published form of a schema contradicts a valid call, and none shows the marks', () => {
  for (const view of views) {
    const schema = publishedSchema(batch, { tool: 'batch', ...view });
    const text = JSON.stringify(schema);
    assert.ok(!text.includes('x-on-request'), JSON.stringify(view));
    assert.deepEqual(schema.properties.deck_id, { type: 'string', format: 'uuid' });
    for (const [name, call] of Object.entries(calls)) assert.ok(accepts(schema, { deck_id, operations: [call] }), `${JSON.stringify(view)}: ${name}`);
    for (const [, reference] of text.matchAll(/"\$ref":"#\/\$defs\/([^"]+)"/g)) assert.ok(schema.$defs[reference], reference);
    for (const name of Object.keys(schema.$defs ?? {})) assert.ok(text.includes(`#/$defs/${name}"`), `${name} is used`);
  }
});

test('fields that few calls need are named by their object, and one name asks for all of them', () => {
  const rare = seldom('mask', 'sites');
  const mask = z.enum(['ellipse', 'diamond']);
  const frame = z.object({ x: z.number(), mask: mask.optional().meta(rare), sites: z.array(z.number()).max(4).optional().meta(rare) }).strict().describe('A frame.');
  const schema = json(z.object({ frame, frames: z.array(frame), other: mask }).strict());
  const short = publishedSchema(schema, { tool: 'frames' });
  const text = JSON.stringify(short);
  assert.ok(!text.includes('x-on-request'));
  const of = view => { const published = publishedSchema(schema, { tool: 'frames', ...view }); return published.properties.frame.$ref ? published.$defs[published.properties.frame.$ref.split('/').at(-1)] : published.properties.frame; };
  assert.deepEqual([Object.keys(of({}).properties), of({}).description, of({}).additionalProperties], [['x'], 'A frame. Also mask, sites; get_tool_schema with only:["mask"] shows them.', undefined]);
  assert.deepEqual([...askableNames(schema)].sort(), ['mask', 'sites']);
  const call = { frame: { x: 1, mask: 'ellipse', sites: [1] }, frames: [{ x: 2 }], other: 'diamond' };
  for (const view of [{}, { only: ['mask'] }, { only: ['sites'], narrow: true }, { complete: true }]) assert.ok(accepts(publishedSchema(schema, { tool: 'frames', ...view }), call), JSON.stringify(view));
  for (const view of [{ only: ['mask'] }, { only: ['sites'], narrow: true }, { complete: true }]) {
    assert.deepEqual([Object.keys(of(view).properties), of(view).description, of(view).additionalProperties], [['x', 'mask', 'sites'], 'A frame.', false], JSON.stringify(view));
    assert.ok(!accepts(publishedSchema(schema, { tool: 'frames', ...view }), { ...call, frame: { x: 1, mask: 'square' } }), JSON.stringify(view));
  }
  assert.deepEqual(short.properties.other.enum ?? short.$defs[short.properties.other.$ref.split('/').at(-1)].enum, ['ellipse', 'diamond'], 'the same values elsewhere stay');
});

test('the text about a variant is given by every form but the list, which keeps a shorter one', () => {
  const schema = json(z.object({ operations: z.array(z.discriminatedUnion('op', [
    z.object({ op: z.literal('add'), id }).strict().describe('Short.').meta(help('Adds an object, and what it needs.')),
    z.object({ op: z.literal('remove'), id }).strict().meta(help('Removes an object.')),
  ])) }).strict());
  const texts = view => publishedSchema(schema, { tool: 'batch', ...view }).properties.operations.items.oneOf.map(({ description }) => description);
  assert.deepEqual(texts({ listed: true }), ['Short.', undefined]);
  for (const view of [{}, { complete: true }, { only: ['add', 'remove'], narrow: true }]) {
    assert.deepEqual(texts(view), ['Adds an object, and what it needs.', 'Removes an object.'], JSON.stringify(view));
    assert.ok(!JSON.stringify(publishedSchema(schema, view)).includes('x-help'));
  }
});

test('a brief union says where its variants are found, and names them only beside one that is asked for', () => {
  const brief = z.discriminatedUnion('kind', [
    z.object({ kind: z.literal('steps'), steps: z.array(z.string()).min(2) }).strict(),
    z.object({ kind: z.literal('bars'), values: z.array(z.number()) }).strict(),
  ]).meta(onRequest('Depends on kind: the catalog has examples.', undefined, { brief: true }));
  const schema = json(z.object({ spec: z.object({ data: brief }).strict() }).strict());
  const data = view => publishedSchema(schema, { tool: 'parts', ...view }).properties.spec.properties.data;
  assert.deepEqual(data({}), { type: 'object', properties: { kind: { type: 'string' } }, required: ['kind'], description: 'Depends on kind: the catalog has examples.' });
  assert.deepEqual(data({ only: ['steps'] }).oneOf.map(({ properties }) => properties.kind.const ?? properties.kind.enum), ['steps', ['bars']]);
  assert.equal(data({ complete: true }).oneOf.length, 2);
  assert.deepEqual([...askableNames(schema)].sort(), ['bars', 'steps']);
});

test('what is asked for is published with its rules, and the rest by name', () => {
  assert.deepEqual([...askableNames(batch)].sort(), ['add', 'add_part', 'bars', 'glow', 'rect', 'remove', 'steps', 'table', 'text']);
  const wrong = { ...calls.steps, data: { kind: 'steps', steps: ['One'] } };
  const refuses = (view, call) => !accepts(publishedSchema(batch, { tool: 'batch', ...view }), { deck_id, operations: [call] });
  // The short form names the kinds of data; asked for, a kind comes with its limits, and the others still by name.
  assert.equal(refuses({}, wrong), false);
  for (const view of [{ complete: true }, { only: ['steps'] }, { only: ['steps'], narrow: true }]) assert.equal(refuses(view, wrong), true, JSON.stringify(view));
  assert.equal(refuses({ only: ['bars'] }, wrong), false);
  assert.equal(refuses({}, { ...calls.steps, data: { kind: 'unknown' } }), true, 'a name that no variant has');
  // A narrow form shows the variants that lead to what is asked for.
  const narrow = publishedSchema(batch, { tool: 'batch', only: ['glow'], narrow: true });
  const operations = narrow.properties.operations.items.oneOf;
  assert.deepEqual(operations.map(({ properties }) => properties.op.const ?? properties.op.enum), ['add', ['add_part', 'remove']]);
  assert.match(operations[1].description, /get_tool_schema\(\{name:"batch",only:\["add_part"\]\}\)/);
  assert.equal(refuses({ only: ['glow'], narrow: true }, { op: 'add', slide_id: 's', shapes: [{ type: 'rect', id: 'a', look: { glow: { color: 'red', size: 4 } } }] }), true);
  assert.ok(JSON.stringify(narrow).length < JSON.stringify(publishedSchema(batch, { tool: 'batch', complete: true })).length);
});

test('names that are asked for together are all shown, whichever of them holds the others', () => {
  // Every name that a published form shows as a variant with its fields.
  const shown = (schema, only) => {
    const names = new Set();
    const step = node => {
      if (!node || typeof node !== 'object') return;
      for (const key of ['op', 'type', 'kind', 'rule']) if (node.properties?.[key]?.const !== undefined) names.add(node.properties[key].const);
      Object.values(node).forEach(step);
    };
    step(publishedSchema(schema, { tool: 'batch', only, narrow: true }));
    return [...names].sort();
  };
  assert.deepEqual(shown(batch, ['remove', 'table']), ['add', 'remove', 'table']);
  assert.deepEqual(shown(batch, ['table', 'remove']), ['add', 'remove', 'table'], 'in any order');
  assert.deepEqual(shown(batch, ['add', 'steps']), ['add', 'add_part', 'rect', 'steps', 'table', 'text']);
  assert.deepEqual(shown(batch, ['add', 'table']), ['add', 'table'], 'what an operation has itself opens no other');
  // An object that holds others of its kind has all their names, but only through the list that it stands in.
  const part = z.discriminatedUnion('type', [
    z.object({ type: z.literal('text'), look: look.optional() }).strict(),
    z.object({ type: z.literal('line'), length: z.number() }).strict(),
    z.object({ type: z.literal('group'), parts: z.lazy(() => z.array(part)) }).strict(),
  ]);
  const parts = json(z.object({ parts: z.array(part) }).strict());
  assert.deepEqual(shown(parts, ['group']), ['group']);
  assert.deepEqual(shown(parts, ['group', 'line']), ['group', 'line']);
  assert.deepEqual(shown(parts, ['group', 'glow']), ['group', 'text']);
  // The same in a union that is left out until it is asked for, with a name that stands only inside one of its variants.
  const bins = z.discriminatedUnion('rule', [z.object({ rule: z.literal('count'), count: z.number() }).strict(), z.object({ rule: z.literal('width'), width: z.number() }).strict()]);
  const spec = z.discriminatedUnion('kind', [
    z.object({ kind: z.literal('steps'), steps: z.array(z.string()).min(2) }).strict(),
    z.object({ kind: z.literal('histogram'), bins }).strict(),
    z.object({ kind: z.literal('bars'), values: z.array(z.number()) }).strict(),
  ]).meta(onRequest('The other fields depend on kind.'));
  const specs = json(z.object({ spec }).strict());
  assert.deepEqual(shown(specs, []), []);
  assert.deepEqual(shown(specs, ['steps']), ['steps']);
  assert.deepEqual(shown(specs, ['count']), ['count', 'histogram']);
  assert.deepEqual(shown(specs, ['steps', 'count']), ['count', 'histogram', 'steps']);
});

test('a definition stands where it is used unless a reference is shorter', () => {
  const small = z.boolean();
  const large = z.object({ first: z.string().max(4000).describe('A sentence that is long enough to be written once only'), second: z.number() }).strict();
  const schema = publishedSchema(json(z.object({ a: small, b: small, c: large, d: large, e: large }).strict()), {});
  assert.deepEqual(schema.properties.a, { type: 'boolean' });
  assert.deepEqual(Object.keys(schema.$defs), ['s1']);
  assert.deepEqual([schema.properties.c, schema.properties.d, schema.properties.e], Array(3).fill({ $ref: '#/$defs/s1' }));
  assert.equal(publishedSchema(json(z.object({ a: large }).strict()), {}).$defs, undefined, 'one use needs no reference');
  // A definition that holds itself keeps its reference.
  const tree = z.object({ name: z.string(), children: z.lazy(() => z.array(tree)) }).strict();
  const nested = publishedSchema(json(z.object({ tree }).strict()), {});
  assert.ok(accepts(nested, { tree: { name: 'a', children: [{ name: 'b', children: [] }] } }));
  assert.ok(!accepts(nested, { tree: { name: 'a', children: [{ name: 'b' }] } }));
});

test('the server lists short schemas, answers what is asked for and accepts what every form describes', { timeout: 180000 }, async context => {
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs')], stderr: 'pipe', env: process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined });
  const client = new Client({ name: 'tool-schemas', version: '1.0.0' });
  let changes = 0;
  client.setNotificationHandler(ToolListChangedNotificationSchema, () => { changes += 1; });
  const answer = async (name, input = {}) => {
    const result = await client.callTool({ name, arguments: input });
    const text = result.content[0].text;
    return result.isError ? { error: text } : JSON.parse(text);
  };
  const listed = async name => (await client.listTools()).tools.find(tool => tool.name === name)?.inputSchema;
  try {
    await client.connect(transport);
    const list = await client.listTools();
    assert.doesNotMatch(JSON.stringify(list), /x-on-request|x-help/);
    const basic = await listed('apply_operations');
    // Only what is asked for by name comes with its text, and with the limits of its fields.
    const operationsIn = ({ inputSchema }) => inputSchema.properties.operations.items.oneOf;
    assert.ok(operationsIn(await answer('get_tool_schema', { name: 'apply_operations' })).every(({ properties, description }) => properties.op.const === 'add_part' || !description));
    const [picture] = operationsIn(await answer('get_tool_schema', { name: 'apply_operations', only: ['add_picture'] }));
    assert.match(picture.description, /^Add a picture/);
    assert.equal(picture.properties.base64.maxLength, 1398104);
    const batchOf = operations => ({ deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations });
    const part = example => batchOf([{ op: 'add_part', slide_id: 'slide-1', id: 'part', spec: example }]);

    // One preset of every kind of data. Its example fits the first list, which only names the kind, and the data_schema of the catalog,
    // which refuses what the server would refuse.
    const catalog = await answer('part_catalog', { detail: 'full' });
    const examples = new Map([...catalog.presets, ...catalog.related].map(({ id, example }) => [example.data.kind, { id, example }]));
    assert.ok(examples.size > 40, `${examples.size} kinds`);
    let bytes = 0;
    for (const [kind, { id, example }] of examples) {
      assert.ok(accepts(basic, part(example)), `${kind}: the first list`);
      const { presets: [entry] } = await answer('part_catalog', { preset_id: id });
      assert.ok(accepts(entry.data_schema, example.data), `${kind}: data_schema`);
      assert.ok(!accepts(entry.data_schema, { ...example.data, unknown_field: 1 }), `${kind}: a field it does not have`);
      assert.ok(!JSON.stringify(entry.data_schema).includes('x-on-request'), kind);
      bytes += Buffer.byteLength(JSON.stringify(entry.data_schema));
    }
    context.diagnostic(JSON.stringify({ kinds: examples.size, mean_data_schema_bytes: Math.round(bytes / examples.size) }));

    // A tool of the first list answers what is asked for and stays in the list as it is.
    const swimlane = examples.get('swimlane');
    const asked = await answer('get_tool_schema', { name: 'apply_operations', only: [swimlane.id] });
    assert.ok(Buffer.byteLength(JSON.stringify(asked.inputSchema)) < 8192);
    assert.ok(accepts(asked.inputSchema, part(swimlane.example)));
    assert.ok(!accepts(asked.inputSchema, part({ ...swimlane.example, data: { ...swimlane.example.data, lanes: [] } })));
    assert.ok(accepts(asked.inputSchema, part(examples.get('milestones').example)), 'what it does not show is named');
    assert.deepEqual(await listed('apply_operations'), basic);
    assert.equal(changes, 0);
    const table = await answer('get_tool_schema', { name: 'apply_operations', only: ['table'] });
    const rows = value => batchOf([{ op: 'add_elements', slide_id: 'slide-1', elements: [{ type: 'table', id: 'table', x: 0, y: 0, width: 200, height: 100, rows: value, font_size: 20 }] }]);
    assert.ok(accepts(basic, rows([['a']])) && accepts(basic, rows([])) && accepts(table.inputSchema, rows([['a']])) && !accepts(table.inputSchema, rows([])));
    // Names that stand in different operations are answered together, in any order.
    const chart = fields => batchOf([{ op: 'update_chart', slide_id: 'slide-1', id: 'chart', ...fields }]);
    for (const only of [['update_chart', 'table'], ['table', 'update_chart']]) {
      const both = await answer('get_tool_schema', { name: 'apply_operations', only });
      assert.ok(accepts(both.inputSchema, rows([['a']])) && !accepts(both.inputSchema, rows([])), `${only}: the fields of a table`);
      assert.ok(accepts(both.inputSchema, chart({ kind: 'bar' })) && !accepts(both.inputSchema, chart({ kind: 'unknown' })), `${only}: the fields of update_chart`);
      assert.ok(accepts(both.inputSchema, part(swimlane.example)), 'what neither has is named');
    }

    // Another tool joins the list in its short form, and with its complete one on request.
    const short = await answer('get_tool_schema', { name: 'create_part' });
    assert.deepEqual(await listed('create_part'), short.inputSchema);
    const complete = await answer('get_tool_schema', { name: 'create_part', complete: true });
    assert.deepEqual(await listed('create_part'), complete.inputSchema);
    assert.ok(Buffer.byteLength(JSON.stringify(short.inputSchema)) * 8 < Buffer.byteLength(JSON.stringify(complete.inputSchema)));
    assert.equal(changes, 2);
    await answer('get_tool_schema', { name: 'create_part', only: ['milestones'] });
    assert.deepEqual(await listed('create_part'), complete.inputSchema, 'the list keeps the complete schema');

    assert.match((await answer('get_tool_schema', { name: 'create_part', only: ['nothing'] })).error, /create_part has no nothing; only takes .*milestones.*or a part preset/);
    assert.match((await answer('get_tool_schema', { name: 'undo', only: ['table'] })).error, /undo has no table; its schema is short/);
    assert.match((await answer('get_tool_schema', { name: 'create_part', only: ['milestones'], complete: true })).error, /only or complete, not both/);
  } finally { await client.close(); }
});
