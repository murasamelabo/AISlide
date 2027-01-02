import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile, readdir, symlink, truncate, mkdir, rename, realpath } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { ProgressNotificationSchema } from '@modelcontextprotocol/sdk/types.js';
import { InMemoryTransport } from '@modelcontextprotocol/sdk/inMemory.js';
import { guidedExamples } from './guided-demo.mjs';
import { registerHooks } from 'node:module';
import { randomUUID, createHash, randomBytes } from 'node:crypto';
import { crc32, deflateSync } from 'node:zlib';
import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { z } from 'zod';
import sharp from 'sharp';
import { coreLanes, requestCore } from './core-client.mjs';
import { batch, edit, editSchema, register, openFile, withFile, sdk } from './testing/edits.mjs';

const coreEnvironment = process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined;

function resolveSchemaRef(root, value) {
  const visited = new Set();
  while (typeof value?.$ref === 'string') {
    const ref = value.$ref;
    assert.ok(ref.startsWith('#/') && !visited.has(ref), `Invalid schema reference: ${ref}`);
    visited.add(ref);
    value = ref.slice(2).split('/').reduce((current, key) => current?.[key.replaceAll('~1', '/').replaceAll('~0', '~')], root);
    assert.ok(value, `Unresolved schema reference: ${ref}`);
  }
  return value;
}

async function feedbackMcpFixture(run, args = ['--tool-profile', 'full']) {
  // These tests were written against a core that runs one request at a time. A test of overlapping core work names its own concurrency.
  if (!args.includes('--core-concurrency')) args = [...args, '--core-concurrency', '1'];
  const registrations = new Map();
  const resources = new Map();
  const prompts = new Map();
  const calls = [];
  const lanes = coreLanes();
  const key = `aislide-feedback-${randomUUID()}`;
  const entry = new URL(`./mcp.mjs?${key}`, import.meta.url).href;
  const fixture = {
    McpServer: class extends McpServer {
      constructor(...args) { super(...args); fixture.instance = this; }
      registerTool(name, config, callback) { assert.equal(registrations.has(name), false, `Duplicate tool: ${name}`); registrations.set(name, { config, callback }); return super.registerTool(name, config, callback); }
      registerResource(name, uri, config, callback) { resources.set(uri, { config, callback }); return super.registerResource(name, uri, config, callback); }
      registerPrompt(name, config, callback) { prompts.set(name, { config, callback }); return super.registerPrompt(name, config, callback); }
      async connect() {}
    },
    StdioServerTransport: class {},
    MAX_REQUEST_BYTES: 100663296,
    coreConcurrency: value => lanes.concurrency(value),
    // The stand-in core applies the admission rule of the real core client (coreLanes): it asks the server's queue for a place, and a
    // request beyond what its lane runs at once is rejected instead of queued, so a test cannot pass on overlapping core work that the
    // real server does not have. A request is recorded when it starts.
    requestCore: async (request, options) => {
      // The real core client lets go of the encoded request when the server's queue says that the request waits. A test hears the
      // same word through fixture.queued.
      // A test that needs a request above the size that runs alone says so through fixture.bytes instead of building 16 MiB.
      const leave = await lanes.enter(request, fixture.bytes?.(request) ?? Buffer.byteLength(JSON.stringify(request)), { ...options, queued: () => fixture.queued?.(request) });
      calls.push({ request: structuredClone(request), signal: options?.signal });
      try { return await (fixture.onRequest ? fixture.onRequest(request, options) : fixture.answer(request)); } finally { leave(); }
    },
    // What the stand-in core answers when a test sets no onRequest.
    answer: request => {
      if (request.op === 'inspect_raster') {
        const bytes = Buffer.from(request.base64, 'base64');
        return { width: 1, height: 1, mime_type: request.mime_type, sha256: createHash('sha256').update(bytes).digest('hex'), byte_length: bytes.length };
      }
      if (request.op === 'create_presentation') return { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: request.title, width: 1280, height: 720, slides: [{ id: 'slide-1', title: request.title, background: 'FFFFFF', elements: [], notes: '' }] } };
      if (request.op === 'apply_operations' || request.op === 'import_slides') {
        assert.equal(request.expected_hash, request.document.hash);
        return { document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] } };
      }
      return { ready: true, op: request.op };
    },
  };
  globalThis[key] = fixture;
  const replacements = new Map([
    ['@modelcontextprotocol/sdk/server/mcp.js', ['McpServer']],
    ['@modelcontextprotocol/sdk/server/stdio.js', ['StdioServerTransport']],
    ['./core-client.mjs', ['requestCore', 'coreConcurrency', 'MAX_REQUEST_BYTES']],
  ]);
  const hooks = registerHooks({ resolve(specifier, context, nextResolve) {
    const names = context.parentURL === entry ? replacements.get(specifier) : undefined;
    if (!names) return nextResolve(specifier, context);
    const source = names.map(name => `export const ${name} = globalThis[${JSON.stringify(key)}].${name};`).join('\n');
    return { url: `data:text/javascript,${encodeURIComponent(source)}`, shortCircuit: true };
  } });
  const previousArgv = process.argv;
  try {
    process.argv = [...previousArgv.slice(0, 2), ...args];
    try { await import(entry); } finally { process.argv = previousArgv; }
    const call = async (name, input = {}, signal = new AbortController().signal) => {
      const tool = registrations.get(name);
      assert.ok(tool, `Missing tool: ${name}`);
      const parsed = tool.config.inputSchema.parse(input);
      const result = await tool.callback(parsed, { signal });
      assert.ok(!result.isError, JSON.stringify(result.content));
      return JSON.parse(result.content[0].text);
    };
    await run({ registrations, resources, prompts, calls, call, fixture });
  } finally { hooks.deregister(); delete globalThis[key]; }
}

test('issue35 paragraph schemas expose OOXML spacing and coordinate units', async () => {
  await feedbackMcpFixture(async ({ call }) => {
    const serialized = JSON.stringify(await call('get_tool_schema', { name: 'apply_operations', only: ['set_rich_text'] }));
    for (const unit of ['1/100 pt', '1200 = 12 pt', '1/1000 percent', '100000 = 100%', 'EMU', '1 px = 9525', '1 pt = 12700']) {
      assert.ok(serialized.includes(unit), `Missing rich paragraph unit: ${unit}`);
    }
  });
});

test('issue36 preflight schema exposes the inherited-only finding switch', async () => {
  await feedbackMcpFixture(async ({ registrations }) => {
    const schema = registrations.get('preflight_presentation').config.inputSchema;
    const input = { deck_id: '00000000-0000-4000-8000-000000000036', options: { page_indices: [0, 1], include_inherited: false } };
    assert.deepEqual(schema.parse(input), input);
    const jsonSchema = z.toJSONSchema(schema, { io: 'input' });
    assert.match(jsonSchema.properties.options.properties.include_inherited.description, /Default true/);
  });
});

test('issue83 preflight schema exposes the preview notice switch and rejects other keys', async () => {
  await feedbackMcpFixture(async ({ registrations }) => {
    const { config } = registrations.get('preflight_presentation');
    const input = { deck_id: '00000000-0000-4000-8000-000000000083', options: { page_indices: [0], include_preview_notices: false } };
    assert.deepEqual(config.inputSchema.parse(input), input);
    assert.throws(() => config.inputSchema.parse({ ...input, options: { include_preview_notice: false } }));
    assert.throws(() => config.inputSchema.parse({ ...input, options: { include_preview_notices: 'no' } }));
    const jsonSchema = z.toJSONSchema(config.inputSchema, { io: 'input' });
    assert.match(jsonSchema.properties.options.properties.include_preview_notices.description, /Default true.*CHART_PREVIEW/);
    assert.match(config.description, /chart parity notices.*element_ids.*include_preview_notices:false/);
  });
});

test('issue51 full tool-profile defaults detail to summary, omits filtered part_catalog schema and explains page_indices/detail on 9-page full requests', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-issue51-'));
  try {
    await feedbackMcpFixture(async ({ call, registrations, fixture }) => {
      const slides = Array.from({ length: 9 }, (_, index) => ({ id: `slide-${index + 1}`, title: `Slide ${index + 1}`, background: 'FFFFFF', elements: [], notes: '' }));
      const presets = [
        { id: 'vertical-flow/rail', category: 'vertical-flow', category_name: 'Vertical flow', name: 'Vertical rail steps', use_when: 'Ordered stages', avoid_when: 'Unordered topics', example: { version: 1, preset: 'vertical-flow/rail' } },
        ...Array.from({ length: 14 }, (_, index) => ({ id: `list/${index}`, category: 'list', category_name: 'List', name: `List ${index}`, use_when: 'Peers', avoid_when: 'Flows', example: { version: 1, preset: `list/${index}` } })),
      ];
      const pptxBytes = Buffer.from('PK\x03\x04synthetic');
      const pptxSha = createHash('sha256').update(pptxBytes).digest('hex');
      fixture.onRequest = async request => {
        if (request.op === 'create_presentation') return { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: request.title, width: 1280, height: 720, slides } };
        if (request.op === 'preview_presentation') {
          const selected = request.options?.page_indices ?? slides.map((_, index) => index);
          if (selected.length === 0 || selected.length > 8 || new Set(selected).size !== selected.length || selected.some(index => index < 0 || index >= slides.length)) {
            throw new Error('Invalid input: preview requires 1-8 unique existing page indices; select a smaller batch with options.page_indices');
          }
          return { revision: 0, hash: request.document.hash, pages: selected.map(page_index => ({ page_index, slide_id: `slide-${page_index + 1}`, image_index: 0 })), images: [{ base64: 'aW1hZ2U=', mime_type: `image/${request.options?.format ?? 'png'}`, width: 10, height: 10, byte_length: 5, sha256: 'b'.repeat(64) }], warnings: [], office_visual_parity: false };
        }
        if (request.op === 'prepare_delivery') {
          const selected = request.options?.page_indices ?? slides.map((_, index) => index);
          if (selected.length === 0 || selected.length > 8 || new Set(selected).size !== selected.length || selected.some(index => index < 0 || index >= slides.length)) {
            throw new Error('Invalid input: delivery visual selection requires 1-8 unique existing page indices (use options.page_indices); PPTX always contains the whole deck');
          }
          return {
            revision: 0, hash: request.document.hash,
            files: [{ kind: 'pptx', suffix: '.pptx', mime_type: 'application/vnd.openxmlformats-officedocument.presentationml.presentation', page_indices: slides.map((_, index) => index), byte_length: pptxBytes.length, sha256: pptxSha, base64: pptxBytes.toString('base64') }],
            manifest: { format: 'aislide.delivery', version: 1, producer: { name: 'aislide', version: '0.1.0', engine: 'aislide-core', contract_version: 1 }, document: { id: request.document.id, revision: 0, hash: request.document.hash, title: 'repro', slide_count: 9 }, options: { page_indices: selected }, files: [], preview_pages: [], multi_file_atomic: false, checks: { preflight_page_indices: request.options?.preflight_scope === 'all' ? slides.map((_, index) => index) : selected, static_render_page_indices: selected, office_visual_parity: false }, preflight: null, render_warnings: [], privacy: {}, limitations: [] },
          };
        }
        if (request.op === 'part_catalog') return { version: 1, presets, schema: { marker: 'FULL_SCHEMA' }, style: 'Synthetic', default_bounds: {} };
        throw new Error(`Unexpected request: ${request.op}`);
      };
      const { deck_id } = await call('create_presentation', { title: 'repro' });
      const preview = await call('preview_presentation', { deck_id, include_images: false });
      assert.deepEqual(preview.page_scope, { total: 9, selected: 8, unselected: 1 });
      const finalizedDefault = await call('finalize_presentation', { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'bundle-default', include_images: false });
      // Eight pages are on the sheet, and all nine are inspected.
      assert.deepEqual(finalizedDefault.page_scope, { total: 9, selected: 9, unselected: 0, drawn: 8 });
      const finalizedOptions = await call('finalize_presentation', { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'bundle-options', options: {}, include_images: false });
      assert.deepEqual(finalizedOptions.page_scope, { total: 9, selected: 9, unselected: 0, drawn: 8 });

      const previewTool = registrations.get('preview_presentation');
      const previewError = await previewTool.callback(previewTool.config.inputSchema.parse({ deck_id, detail: 'full', include_images: false }), { signal: new AbortController().signal });
      assert.equal(previewError.isError, true);
      assert.match(previewError.content[0].text, /options\.page_indices/);
      assert.match(previewError.content[0].text, /omit detail or set detail:"summary"/);

      const finalizeTool = registrations.get('finalize_presentation');
      const finalizeError = await finalizeTool.callback(finalizeTool.config.inputSchema.parse({ deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'bundle-full', detail: 'full', include_images: false }), { signal: new AbortController().signal });
      assert.equal(finalizeError.isError, true);
      assert.match(finalizeError.content[0].text, /options\.page_indices/);
      assert.match(finalizeError.content[0].text, /omit detail or set detail:"summary"/);
      assert.match(finalizeError.content[0].text, /PPTX always contains the whole deck/);

      for (const badArgs of [
        { deck_id, detail: 'full', options: { page_indices: [0, 0] }, include_images: false },
        { deck_id, detail: 'full', options: { page_indices: [99] }, include_images: false },
        { deck_id, detail: 'summary', options: { page_indices: [0, 0] }, include_images: false },
        { deck_id, detail: 'summary', options: { page_indices: [99] }, include_images: false },
      ]) {
        const badPreview = await previewTool.callback(previewTool.config.inputSchema.parse(badArgs), { signal: new AbortController().signal });
        assert.equal(badPreview.isError, true);
        assert.match(badPreview.content[0].text, /options\.page_indices/);
        assert.doesNotMatch(badPreview.content[0].text, /detail:"summary"|omit detail/);
      }
      for (const badArgs of [
        { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'bundle-dup', detail: 'full', options: { page_indices: [0, 0] }, include_images: false },
        { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'bundle-range', detail: 'summary', options: { page_indices: [99] }, include_images: false },
      ]) {
        const badFinalize = await finalizeTool.callback(finalizeTool.config.inputSchema.parse(badArgs), { signal: new AbortController().signal });
        assert.equal(badFinalize.isError, true);
        assert.match(badFinalize.content[0].text, /options\.page_indices/);
        assert.doesNotMatch(badFinalize.content[0].text, /detail:"summary"|omit detail/);
      }

      const defaultCatalog = await call('part_catalog', { query: 'vertical rail', limit: 5 });
      assert.equal(defaultCatalog.schema, undefined);
      assert.equal(defaultCatalog.presets[0].example, undefined);
      const filteredFullCatalog = await call('part_catalog', { query: 'vertical rail', detail: 'full' });
      assert.equal(filteredFullCatalog.schema, undefined);
      assert.ok(filteredFullCatalog.presets[0].example);
      const unfilteredFullCatalog = await call('part_catalog', { detail: 'full' });
      assert.deepEqual(unfilteredFullCatalog.schema, { marker: 'FULL_SCHEMA' });
    }, ['--tool-profile', 'full', '--output-dir', directory]);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test('issue145 finalize_presentation page_scope counts the pages the core recorded as rendered or preflighted, not the requested selection', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-issue145-'));
  try {
    await feedbackMcpFixture(async ({ call, calls, fixture }) => {
      const slides = Array.from({ length: 12 }, (_, index) => ({ id: `slide-${index + 1}`, title: `Slide ${index + 1}`, background: 'FFFFFF', elements: [], notes: '' }));
      const everyPage = slides.map((_, index) => index);
      const file = (kind, suffix, page_indices) => {
        const bytes = Buffer.from(`PK\x03\x04synthetic ${kind}`);
        return { kind, suffix, mime_type: 'application/octet-stream', page_indices, byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'), base64: bytes.toString('base64') };
      };
      // The stand-in core records a scope of its own for each part of a delivery. The real core preflights the pages it renders or
      // every page, so only a stand-in can show that page_scope is the union of what was recorded and not an echo of the request.
      let recorded;
      fixture.onRequest = async request => {
        if (request.op === 'create_presentation') return { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: request.title, width: 1280, height: 720, slides } };
        if (request.op === 'prepare_delivery') {
          const scope = typeof recorded === 'function' ? recorded(request.options) : recorded;
          return {
            revision: 0, hash: request.document.hash, files: [file('pptx', '.pptx', everyPage), ...scope.files],
            manifest: { format: 'aislide.delivery', version: 1, producer: { name: 'aislide', version: '0.1.0', engine: 'aislide-core', contract_version: 1 }, document: { id: request.document.id, revision: 0, hash: request.document.hash, title: 'scope', slide_count: slides.length }, options: request.options, files: [], preview_pages: [], multi_file_atomic: false, checks: { preflight_page_indices: scope.preflight, static_render_page_indices: scope.rendered, office_visual_parity: false }, preflight: null, render_warnings: [], privacy: {}, limitations: [] },
          };
        }
        throw new Error(`Unexpected request: ${request.op}`);
      };
      const { deck_id } = await call('create_presentation', { title: 'scope' });
      let deliveries = 0;
      const finalize = async (scope, options) => {
        recorded = scope;
        return call('finalize_presentation', { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: `scope-${deliveries += 1}`, options, include_images: false });
      };
      const requested = () => calls.findLast(entry => entry.request.op === 'prepare_delivery').request.options.page_indices;
      const scope = () => calls.findLast(entry => entry.request.op === 'prepare_delivery').request.options.preflight_scope;

      // Nothing per page: the key stays, and no page is reported as selected, with or without an explicit selection.
      assert.deepEqual((await finalize({ rendered: [], preflight: [], files: [] }, { preview: 'none', preflight: false })).page_scope, { total: 12, selected: 0, unselected: 12 });
      assert.equal(requested(), undefined, 'the manifest repeats the options, so nothing is selected that nobody looks at');
      assert.deepEqual((await finalize({ rendered: [], preflight: [], files: [] }, { preview: 'none', preflight: false, page_indices: [1, 3, 5] })).page_scope, { total: 12, selected: 0, unselected: 12 });
      assert.deepEqual(requested(), [1, 3, 5]);
      // Whole-deck files (PPTX, notes, source report) are not a page check.
      assert.deepEqual((await finalize({ rendered: [], preflight: [], files: [file('notes', '-notes.txt', everyPage), file('source_report', '-sources.json', everyPage)] }, { preview: 'none', preflight: false, notes: true, source_report: true })).page_scope, { total: 12, selected: 0, unselected: 12 });
      // Rendering only, preflight only, and both: a page in both is counted once.
      assert.deepEqual((await finalize({ rendered: [0, 1, 2], preflight: [], files: [file('preview', '-overview.png', [0, 1, 2])] }, { preflight: false })).page_scope, { total: 12, selected: 3, unselected: 9 });
      assert.deepEqual((await finalize({ rendered: [], preflight: [4, 5], files: [] }, { preview: 'none' })).page_scope, { total: 12, selected: 2, unselected: 10, drawn: 0 });
      assert.deepEqual((await finalize({ rendered: [0, 1, 2], preflight: [2, 3], files: [file('preview', '-overview.png', [0, 1, 2])] }, {})).page_scope, { total: 12, selected: 4, unselected: 8, drawn: 3 });
      // The pages of a rendered file count even where the checks do not list them.
      assert.deepEqual((await finalize({ rendered: [], preflight: [9], files: [file('pdf', '.pdf', [6, 7]), file('preview', '-page-012.png', [11])] }, { pdf: true, preview: 'pages' })).page_scope, { total: 12, selected: 4, unselected: 8, drawn: 3 });
      // An explicit selection still reaches the core, and the pages it records for that selection are the ones reported.
      const echo = options => ({ rendered: options.page_indices, preflight: options.page_indices, files: [file('preview', '-overview.png', options.page_indices)] });
      assert.deepEqual((await finalize(echo, { page_indices: [9, 10, 11] })).page_scope, { total: 12, selected: 3, unselected: 9 });
      assert.deepEqual([requested(), scope()], [[9, 10, 11], undefined]);
      assert.deepEqual((await finalize(echo, undefined)).page_scope, { total: 12, selected: 8, unselected: 4 });
      assert.deepEqual([requested(), scope()], [[0, 1, 2, 3, 4, 5, 6, 7], 'all']);
      // Only the drawn pages, all pages beside a selection, and no drawn page at all.
      await finalize(echo, { preflight_scope: 'selected' });
      assert.deepEqual([requested(), scope()], [[0, 1, 2, 3, 4, 5, 6, 7], 'selected']);
      await finalize(echo, { page_indices: [11], preflight_scope: 'all' });
      assert.deepEqual([requested(), scope()], [[11], 'all']);
      await finalize({ rendered: [], preflight: everyPage, files: [] }, { preview: 'none' });
      assert.deepEqual([requested(), scope()], [undefined, 'all']);
    }, ['--tool-profile', 'full', '--output-dir', directory]);
  } finally {
    await rm(directory, { recursive: true, force: true });
  }
});

test('issue145 finalize_presentation through the real core reports no selected page for a PPTX-only delivery and the recorded pages otherwise', { timeout: 300000 }, async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-issue145-core-'));
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'aislide-issue145-test', version: '1.0.0' });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const twelve = await call('compile_report', { report: await requestCore({ op: 'sample' }) });
    assert.equal(twelve.slides, 12);
    const single = await call('create_presentation', { title: 'Synthetic single page' });
    let deliveries = 0;
    const finalize = async (deck_id, options) => {
      const { revision, hash } = await call('get_deck_summary', { deck_id, limit: 1 });
      return call('finalize_presentation', { deck_id, expected_revision: revision, expected_hash: hash, name: `scope-${deliveries += 1}`, ...(options ? { options } : {}), include_images: false });
    };
    const firstEight = [0, 1, 2, 3, 4, 5, 6, 7];
    const allTwelve = [...firstEight, 8, 9, 10, 11];
    for (const [label, deck_id, total, options, rendered, preflight] of [
      ['PPTX only, 12 pages', twelve.deck_id, 12, { preview: 'none', preflight: false }, [], []],
      ['PPTX only, 1 page', single.deck_id, 1, { preview: 'none', preflight: false }, [], []],
      ['PPTX only with a selection', twelve.deck_id, 12, { preview: 'none', preflight: false, page_indices: [9, 10] }, [], []],
      ['preview only', twelve.deck_id, 12, { preflight: false }, firstEight, []],
      ['defaults, 12 pages', twelve.deck_id, 12, undefined, firstEight, allTwelve],
      ['preflight only', twelve.deck_id, 12, { preview: 'none' }, [], allTwelve],
      ['preflight of the drawn pages only', twelve.deck_id, 12, { preflight_scope: 'selected' }, firstEight, firstEight],
      ['preview and preflight of a selection', twelve.deck_id, 12, { page_indices: [9, 10, 11] }, [9, 10, 11], [9, 10, 11]],
      ['PDF only', twelve.deck_id, 12, { preview: 'none', preflight: false, pdf: true, page_indices: [0, 11] }, [0, 11], []],
      ['defaults, 1 page', single.deck_id, 1, undefined, [0], [0]],
    ]) {
      const delivery = await finalize(deck_id, options);
      assert.deepEqual(delivery.checks.static_render_page_indices, rendered, label);
      assert.deepEqual(delivery.checks.preflight_page_indices, preflight, label);
      const selected = new Set([...rendered, ...preflight]).size;
      assert.deepEqual(delivery.page_scope, { total, selected, unselected: total - selected, ...(rendered.length < selected ? { drawn: rendered.length } : {}) }, label);
      assert.deepEqual(delivery.files.filter(entry => !['pptx', 'notes', 'source_report'].includes(entry.kind)).flatMap(entry => entry.page_indices).filter(index => !rendered.includes(index)), [], label);
      if (!selected) assert.deepEqual(delivery.files.map(entry => entry.kind), ['pptx'], label);
      const recorded = JSON.parse(await readFile(delivery.manifest.path, 'utf8')).options.page_indices;
      assert.deepEqual(recorded ?? [], options?.page_indices ?? rendered, label);
    }
  } finally {
    await client.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test('issue52 catalog queries match all whitespace-separated terms in any order and return zero-match diagnostics, and a tool search matches any term', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const presets = [
      { id: 'vertical-flow/rail', category: 'vertical-flow', category_name: 'Vertical flow', name: 'Vertical rail steps', use_when: '2-5 ordered stages with one numbered vertical rail', avoid_when: 'Unordered topics', example: { version: 1, preset: 'vertical-flow/rail' } },
      { id: 'list/icon-rows', category: 'list', category_name: 'List', name: 'Icon explanation rows', use_when: '2-6 stacked statements', avoid_when: 'Sequences with handoffs; use vertical-flow/rail instead', example: { version: 1, preset: 'list/icon-rows' } },
      { id: 'flow/open-steps', category: 'flow', category_name: 'Flow', name: 'Open horizontal steps', use_when: '2-5 ordered stages', avoid_when: 'Branching processes', example: { version: 1, preset: 'flow/open-steps' } },
    ];
    const icons = [
      { id: 'azure/microsoft-sentinel', name: 'Azure Sentinel', provider: 'azure', categories: ['security', 'analytics'], aliases: ['microsoft sentinel', 'siem'] },
      { id: 'azure/key-vaults', name: 'Key Vaults', provider: 'azure', categories: ['security'], aliases: ['secrets'] },
      { id: 'azure/defender', name: 'Defender for Cloud', provider: 'azure', categories: ['security'], aliases: ['cspm'] },
      { id: 'azure/firewall', name: 'Azure Firewall', provider: 'azure', categories: ['security', 'networking'], aliases: ['fw'] },
      { id: 'azure/bastion', name: 'Azure Bastion', provider: 'azure', categories: ['security'], aliases: ['jumpbox'] },
      { id: 'azure/ddos', name: 'DDoS Protection', provider: 'azure', categories: ['security'], aliases: ['mitigation'] },
    ];
    const patterns = [
      { id: 'split/1-1', name: 'Balanced two-column split', ratio: '1:1', relationships: ['contrast', 'peers'], use_when: 'Compare two equal alternatives side by side', avoid_when: 'More than two peers' },
      { id: 'sequence/steps-h', name: 'Horizontal step sequence', ratio: 'equal', relationships: ['sequence'], use_when: 'Ordered process steps', avoid_when: 'Unordered peers' },
    ];
    fixture.onRequest = async request => {
      if (request.op === 'part_catalog') return { version: 1, presets, schema: { marker: 'FULL_SCHEMA' }, style: 'Synthetic', default_bounds: {} };
      if (request.op === 'architecture_icons') return { version: 1, release: 'synthetic', configured: true, message: 'Ready', providers: [{ id: 'azure', name: 'Azure', notice: 'Synthetic notice', archives: [{ id: 'a.zip' }] }], icons };
      if (request.op === 'layout_patterns') return { version: 1, patterns, guidance: ['Use frames unchanged'], tokens: {} };
      if (request.op === 'rank_layout_patterns') return { part: { preset: request.part, sensitivity: 'strict' }, patterns: [{ pattern_id: 'split/1-1', fit: 'stretch', distortion: 0, area_used: 0.8 }] };
      throw new Error(`Unexpected request: ${request.op}`);
    };

    const reorderedParts = await call('part_catalog', { query: 'rail steps vertical flow', detail: 'summary', limit: 5 });
    assert.equal(reorderedParts.total, 1);
    assert.equal(reorderedParts.presets[0].id, 'vertical-flow/rail');
    const verticalRailParts = await call('part_catalog', { query: 'vertical rail', detail: 'summary', limit: 5 });
    const railParts = await call('part_catalog', { query: 'rail', detail: 'summary', limit: 5 });
    assert.equal(verticalRailParts.total, 2);
    assert.equal(verticalRailParts.total, railParts.total);
    assert.equal((await call('part_catalog', { query: '  RAIL   STEPS ', detail: 'summary' })).total, 1);
    const blankQueryParts = await call('part_catalog', { query: '   ', detail: 'summary' });
    assert.equal(blankQueryParts.total, presets.length);
    assert.equal(blankQueryParts.match_mode, undefined);
    const blankFullParts = await call('part_catalog', { query: '   ', detail: 'full' });
    assert.deepEqual(blankFullParts.schema, { marker: 'FULL_SCHEMA' });

    const sentinelA = await call('find_icons', { library: 'azure', query: 'security sentinel', detail: 'summary' });
    const sentinelB = await call('find_icons', { library: 'azure', query: 'sentinel azure', detail: 'summary' });
    assert.equal(sentinelA.total, 1);
    assert.equal(sentinelA.icons[0].name, 'azure/microsoft-sentinel');
    assert.deepEqual(sentinelA.icons, sentinelB.icons);
    assert.deepEqual([sentinelA.cloud.configured, sentinelA.libraries, sentinelA.found], [true, [{ id: 'azure', name: 'Azure', notice: 'Synthetic notice' }], { azure: 1 }]);
    // Without a library all are searched: Lucide first, then the clouds, each with its number of hits, and one paging over them.
    const both = await call('find_icons', { query: 'security', limit: 3 });
    assert.deepEqual([both.found.azure, both.found.aws, both.total, both.icons[0].library, both.next_offset], [icons.length, 0, both.found.lucide + icons.length, 'lucide', 3]);
    const last = await call('find_icons', { query: 'security', offset: both.found.lucide - 1, limit: 2 });
    assert.deepEqual(last.icons.map(({ library }) => library), ['lucide', 'azure']);
    const everything = await call('find_icons', { detail: 'full' });
    assert.deepEqual([everything.icons.length, everything.next_offset, everything.libraries[1].archives.length], [everything.total, null, 1]);
    assert.deepEqual([everything.categories.azure.includes('networking'), everything.categories.lucide.includes('security')], [true, true]);
    assert.deepEqual((await call('find_icons', { library: 'azure', category: 'Networking' })).icons.map(({ name }) => name), icons.filter(({ categories }) => categories.includes('networking')).map(({ id }) => id));

    const patternsA = await call('layout_patterns', { query: 'contrast split', detail: 'summary' });
    const patternsB = await call('layout_patterns', { query: 'split contrast', detail: 'summary' });
    assert.equal(patternsA.total, 1);
    assert.deepEqual(patternsA.patterns, patternsB.patterns);

    const zeroParts = await call('part_catalog', { query: 'rail zzzz', detail: 'summary' });
    assert.equal(zeroParts.total, 0);
    assert.equal(zeroParts.match_mode, 'all_terms');
    assert.deepEqual(zeroParts.terms, ['rail', 'zzzz']);
    assert.deepEqual(zeroParts.unmatched_terms, ['zzzz']);
    assert.ok(zeroParts.partial_matches.length > 0 && zeroParts.partial_matches.length <= 5);
    assert.deepEqual(zeroParts.partial_matches[0], { id: 'vertical-flow/rail', name: 'Vertical rail steps', matched_terms: ['rail'] });

    const zeroIcons = await call('find_icons', { library: 'azure', query: 'security sentinel zzzz', detail: 'summary' });
    assert.equal(zeroIcons.total, 0);
    assert.equal(zeroIcons.match_mode, 'all_terms');
    assert.deepEqual(zeroIcons.unmatched_terms, ['zzzz']);
    assert.equal(zeroIcons.partial_matches.length, 5);
    assert.deepEqual(zeroIcons.partial_matches.map(entry => [entry.name, entry.matched_terms]), [
      ['azure/microsoft-sentinel', ['security', 'sentinel']],
      ['azure/key-vaults', ['security']],
      ['azure/defender', ['security']],
      ['azure/firewall', ['security']],
      ['azure/bastion', ['security']],
    ]);

    const zeroPatterns = await call('layout_patterns', { query: 'contrast zzzz', detail: 'summary' });
    assert.equal(zeroPatterns.total, 0);
    assert.equal(zeroPatterns.match_mode, 'all_terms');
    assert.deepEqual(zeroPatterns.unmatched_terms, ['zzzz']);
    assert.deepEqual(zeroPatterns.partial_matches[0], { id: 'split/1-1', name: 'Balanced two-column split', matched_terms: ['contrast'] });

    const zeroRankedPatterns = await call('layout_patterns', { part_preset: 'cycle/balanced', query: 'sequence', detail: 'summary' });
    assert.equal(zeroRankedPatterns.total, 0);
    assert.equal(zeroRankedPatterns.match_mode, 'all_terms');
    assert.deepEqual(zeroRankedPatterns.unmatched_terms, ['sequence']);
    assert.deepEqual(zeroRankedPatterns.partial_matches, []);

    const zeroRankedPartial = await call('layout_patterns', { part_preset: 'cycle/balanced', query: 'contrast zzzz', detail: 'summary' });
    assert.equal(zeroRankedPartial.total, 0);
    assert.equal(zeroRankedPartial.match_mode, 'all_terms');
    assert.deepEqual(zeroRankedPartial.unmatched_terms, ['zzzz']);
    assert.deepEqual(zeroRankedPartial.partial_matches, [{ id: 'split/1-1', name: 'Balanced two-column split', matched_terms: ['contrast'] }]);

    const someTools = await call('discover_tools', { query: 'part_catalog zzzz' });
    assert.equal(someTools.tools[0].name, 'part_catalog');
    assert.deepEqual(someTools.unmatched_terms, ['zzzz']);
  }, ['--tool-profile', 'full']);
});

test('issue60 compose_slide part blocks accept show_title in block and pattern modes', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations }) => {
    const created = await call('create_presentation', { title: 'Synthetic compose part show_title' });
    const partSpecValue = {
      version: 1,
      preset: 'interactive/summary',
      title: 'Interactive summary',
      subtitle: '',
      data: {
        kind: 'interactive',
        spec: {
          version: 1,
          template: 'summary',
          source: 'Synthetic source',
          groups: [],
          dimensions: [],
          items: [
            { id: 'item-1', label: 'Item 1', detail: 'First item detail.', action: 'Review item 1' },
            { id: 'item-2', label: 'Item 2', detail: 'Second item detail.', action: 'Review item 2' },
          ],
          initial_state: { selected_id: 'item-1', dimension: 0, scale: 'linear' },
        },
      },
    };
    const blockSpec = {
      title: 'Slide Title',
      blocks: [{ kind: 'part', show_title: false, spec: partSpecValue }],
    };
    await edit(call, 'compose_slide', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'block-part', spec: blockSpec });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'compose_slide', slide_id: 'slide-1', id: 'block-part', spec: blockSpec }]);

    const patternSpec = {
      title: 'Pattern Slide Title',
      pattern: { id: 'focus/full' },
      slots: { primary: { kind: 'part', show_title: false, spec: partSpecValue } },
    };
    await edit(call, 'compose_slide', { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'pattern-part', spec: patternSpec });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'compose_slide', slide_id: 'slide-1', id: 'pattern-part', spec: patternSpec }]);

    const composeSchema = editSchema(registrations, 'compose_slide');
    const accepted = spec => composeSchema.safeParse({ deck_id: created.deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'checked-part', spec }).success;
    assert.equal(accepted({ title: 'Slide', blocks: [{ kind: 'part', show_title: false, spec: partSpecValue }] }), true);
    assert.equal(accepted({ title: 'Slide', blocks: [{ kind: 'part', show_title: 'no', spec: partSpecValue }] }), false);
    assert.equal(accepted({ title: 'Slide', blocks: [{ kind: 'part', show_title: false, unknown_field: true, spec: partSpecValue }] }), false, 'part blocks stay strict');
    const inSlot = block => ({ title: 'Slide', pattern: { id: 'focus/full' }, slots: { primary: block } });
    assert.equal(accepted(inSlot({ kind: 'part', show_title: false, spec: partSpecValue })), true);
    assert.equal(accepted(inSlot({ kind: 'part', show_title: 'no', spec: partSpecValue })), false);
    assert.equal(accepted(inSlot({ kind: 'part', show_title: false, unknown_field: true, spec: partSpecValue })), false, 'slot parts stay strict');
  });
});

test('issue61 part_catalog schema matches MCP input validation and core constraints for IconColumn, GraphIcon and body_size', async () => {
  const client = new Client({ name: 'aislide-issue61-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const catalog = await call('part_catalog', { detail: 'full' });
    const defs = catalog.schema.$defs ?? catalog.schema.definitions;
    assert.ok(defs.IconColumn, 'schema defines IconColumn');
    assert.equal(defs.IconColumn.properties.detail_emphasis, undefined, 'IconColumn has no detail_emphasis');
    assert.equal(defs.IconColumn.properties.label.minLength, 1);
    assert.equal(defs.IconColumn.properties.label.maxLength, 48);
    assert.equal(defs.IconColumn.properties.detail.maxLength, 200);
    const iconColumnsVariant = defs.PartData.oneOf.find(variant => variant.properties?.kind?.const === 'icon_columns');
    assert.equal(iconColumnsVariant.properties.items.items.$ref, '#/$defs/IconColumn');
    assert.equal(iconColumnsVariant.properties.items.minItems, 2);
    assert.equal(iconColumnsVariant.properties.items.maxItems, 4);

    // Core describes the inline form only; every catalog schema this server republishes offers the icon by name and the asset handle as well.
    const guide = await call('best_practice_guide', { profile_id: 'technical-explainer' });
    for (const [source, schema] of [['part_catalog', catalog.schema], ['best_practice_guide', guide.input_schema]]) {
      const icon = (schema.$defs ?? schema.definitions).GraphIcon;
      assert.ok(icon.properties.asset_id, `${source}: GraphIcon schema documents asset_id`);
      const takes = value => new RegExp(icon.properties.asset_id.pattern).test(value);
      assert.deepEqual([randomUUID(), 'photo:meeting', 'photo:', 'meeting', 'https://example.com/a.jpg'].map(takes), [true, true, false, false, false], `${source}: a handle or a preset photo`);
      assert.equal(icon.properties.base64.minLength, 1, source);
      assert.equal(icon.properties.base64.maxLength, 1398104, source);
      assert.deepEqual(icon.properties.mime_type.enum, ['image/png', 'image/jpeg'], source);
      assert.equal(icon.properties.alt.maxLength, 500, source);
      assert.equal(icon.additionalProperties, false, source);
      assert.equal(icon.required, undefined, `${source}: the required fields live in the oneOf alternatives`);
      assert.deepEqual(icon.oneOf.map(form => form.required), [['name'], ['asset_id'], ['base64', 'mime_type']], source);
    }

    assert.equal(defs.ComparisonPanel.properties.body_size.minimum, 16);
    assert.equal(defs.ComparisonPanel.properties.body_size.maximum, 28);
    for (const kind of ['icon_cards', 'icon_rows', 'shift_rows', 'step_cards', 'screenshot_callouts']) {
      const variant = defs.PartData.oneOf.find(entry => entry.properties?.kind?.const === kind);
      assert.equal(variant.properties.body_size.minimum, 14, `${kind} minimum`);
      assert.equal(variant.properties.body_size.maximum, 22, `${kind} maximum`);
    }

    const rejected = await client.callTool({
      name: 'create_part',
      arguments: {
        id: 'unsupported-icon-col',
        spec: {
          version: 1,
          preset: 'list-horizontal/icon-columns',
          title: 'Icon Columns',
          subtitle: '',
          data: {
            kind: 'icon_columns',
            items: [
              { label: 'Item 1', detail: 'First item detail.', detail_emphasis: ['phrase'] },
              { label: 'Item 2', detail: 'Second item detail.' },
            ],
          },
        },
      },
    });
    assert.equal(rejected.isError, true);
    assert.match(rejected.content[0].text, /detail_emphasis/);

    const validColumns = await call('create_part', {
      id: 'valid-icon-col',
      spec: {
        version: 1,
        preset: 'list-horizontal/icon-columns',
        title: 'Icon Columns',
        subtitle: '',
        data: {
          kind: 'icon_columns',
          items: [
            { label: 'Item 1', detail: 'First item detail.' },
            { label: 'Item 2', detail: 'Second item detail.' },
          ],
        },
      },
    });
    assert.equal(validColumns.type, 'group');

    const square = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="4" height="4"><rect width="4" height="4" fill="red"/></svg>').toString('base64');
    const { asset_id } = await register(call, { base64: square, kind: 'svg' });
    const withIconHandles = await call('create_part', {
      id: 'icon-col-handles',
      spec: {
        version: 1,
        preset: 'list-horizontal/icon-columns',
        title: 'Icon Columns With Handles',
        subtitle: '',
        data: {
          kind: 'icon_columns',
          items: [
            { label: 'Item 1', detail: 'First item detail.', icon: { asset_id } },
            { label: 'Item 2', detail: 'Second item detail.', icon: { name: 'Bot' } },
          ],
        },
      },
    });
    assert.equal(withIconHandles.type, 'group');

    const created = await call('create_presentation', { title: 'Live compose part show_title' });
    await edit(call, 'compose_slide', {
      deck_id: created.deck_id,
      expected_revision: 0,
      slide_id: 'slide-1',
      id: 'repro-part',
      spec: {
        title: 'Slide Title',
        blocks: [
          {
            kind: 'part',
            show_title: false,
            spec: {
              version: 1,
              preset: 'interactive/summary',
              title: 'Interactive Summary',
              subtitle: '',
              data: {
                kind: 'interactive',
                spec: {
                  version: 1,
                  template: 'summary',
                  source: 'Synthetic source',
                  groups: [],
                  dimensions: [],
                  items: [
                    { id: 'item-1', label: 'Item 1', detail: 'First item detail.', action: 'Review item 1' },
                    { id: 'item-2', label: 'Item 2', detail: 'Second item detail.', action: 'Review item 2' },
                  ],
                  initial_state: { selected_id: 'item-1', dimension: 0, scale: 'linear' },
                },
              },
            },
          },
        ],
      },
    });
    const doc = await call('get_document', { deck_id: created.deck_id });
    assert.equal(doc.parts[0].spec.title, 'Interactive Summary');
    assert.equal(doc.parts[0].spec.layout.show_title, false);

    await feedbackMcpFixture(async ({ registrations }) => {
      const createPartSchema = registrations.get('create_part').config.inputSchema;
      for (const preset of catalog.presets) {
        const parsed = createPartSchema.safeParse({ id: 'catalog-ex', spec: preset.example });
        assert.equal(parsed.success, true, `preset ${preset.id} example failed MCP Zod validation: ${parsed.error?.message}`);
      }
      // MCP's own input schema rejects an emphasis in a column before any core call.
      const columns = catalog.presets.find(preset => preset.example.data.kind === 'icon_columns').example;
      const withEmphasis = phrases => ({ id: 'columns', spec: { ...columns, data: { ...columns.data, items: columns.data.items.map((item, index) => index === 0 ? { ...item, detail_emphasis: phrases } : item) } } });
      for (const phrases of [[], ['phrase']]) assert.equal(createPartSchema.safeParse(withEmphasis(phrases)).success, false);
    });
  } finally {
    await client.close();
  }
});

test('issue61 every GraphIcon site accepts a prepared asset handle through MCP and core lists no other site', async () => {
  const client = new Client({ name: 'aislide-issue61-sites', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const catalog = await call('part_catalog', { detail: 'full' });
    const defs = catalog.schema.$defs ?? catalog.schema.definitions;
    const mentionsIcon = node => Boolean(node) && typeof node === 'object' && (node.$ref === '#/$defs/GraphIcon' || Object.values(node).some(mentionsIcon));
    const advertised = new Set();
    for (const [name, definition] of Object.entries(defs)) {
      if (name === 'GraphIcon') continue;
      for (const owner of [definition, ...(definition.oneOf ?? [])]) {
        for (const [property, schema] of Object.entries(owner.properties ?? {})) if (mentionsIcon(schema)) advertised.add(`${name}.${property}`);
      }
    }
    // The schema offers the asset handle at every property typed GraphIcon, so each one must be resolved by MCP.
    // A new site in core fails the comparison below until it is added here and exercised.
    const partSites = {
      'ComparisonPanelItem.icon': ['comparison_panels', data => [data.panels[0].items[0], 'icon']],
      'IconCard.icon': ['icon_cards', data => [data.cards[0], 'icon']],
      'IconColumn.icon': ['icon_columns', data => [data.items[0], 'icon']],
      'IconRow.icon': ['icon_rows', data => [data.rows[0], 'icon']],
      'ImageColumn.image': ['image_columns', data => [data.items[0], 'image']],
      'PartData.image': ['screenshot_callouts', data => [data, 'image']],
      'StackLayer.icon': ['stack', data => [data.layers[0], 'icon']],
      'StepCard.icon': ['step_cards', data => [data.steps[0], 'icon']],
      'StepCard.image': ['step_cards', data => [data.steps[0], 'image']],
    };
    assert.deepEqual([...advertised].sort(), [...Object.keys(partSites), 'GraphGroup.icon', 'GraphNode.icon'].sort());

    const handle = { asset_id: (await register(call, { base64: (await sharp({ create: { width: 4, height: 4, channels: 3, background: 'red' } }).png().toBuffer()).toString('base64'), kind: 'png' })).asset_id, alt: 'Red' };
    for (const [site, [kind, locate]] of Object.entries(partSites)) {
      const spec = structuredClone(catalog.presets.find(preset => preset.example.data.kind === kind).example);
      const [holder, property] = locate(spec.data);
      holder[property] = { ...handle };
      assert.equal((await call('create_part', { id: 'site', spec })).type, 'group', site);
    }
    const node = { id: 'node', label: 'Node', x: 40, y: 140, width: 160, height: 80 };
    const graph = (nodes, groups) => ({ version: 1, title: '', nodes, edges: [], groups });
    await call('create_graph', { id: 'node-site', spec: graph([{ ...node, icon: { ...handle } }], []) });
    await call('create_graph', { id: 'group-site', spec: graph([node], [{ id: 'group', label: 'Group', x: 0, y: 88, width: 300, height: 200, icon: { ...handle } }]) });
  } finally {
    await client.close();
  }
});

test('issue127 an offset endpoint level with the other node center draws a straight connector through MCP', async () => {
  const client = new Client({ name: 'aislide-issue127', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    // The hub's right-side point at offset -0.4140625 lies at y = (0.5 - 0.4140625) * 512 = 44, level with the center of the card's left
    // side. Rounding it first left the route 0.0256 off the frame's corner, which the core rejected as no DrawingML connector preset.
    for (const route of ['straight', 'elbow']) {
      const spec = { version: 1, title: 'Repro', show_title: false, groups: [],
        nodes: [{ id: 'hub', label: 'Hub', kind: 'rectangle', x: 0, y: 0, width: 240, height: 512 }, { id: 'card', label: 'Card', kind: 'rectangle', x: 400, y: 0, width: 752, height: 88 }],
        edges: [{ id: 'e', source: 'hub', target: 'card', source_port: 'right', target_port: 'left', source_offset: -0.4140625, route }] };
      const graph = await call('create_graph', { id: 'repro', spec });
      const edge = graph.children.find(child => child.type === 'connector');
      assert.deepEqual(edge.routing.points, [[0, 0], [1, 0]], route);
    }
  } finally {
    await client.close();
  }
});

// Keywords of JSON Schema that bound what a caller may send; the MCP zod schema and the core schema must agree on each of them.
const boundKeywords = ['minLength', 'maxLength', 'minimum', 'maximum', 'exclusiveMinimum', 'exclusiveMaximum', 'minItems', 'maxItems'];
// zod publishes the safe integer range for an unbounded `.int()`, which is not a bound that anyone chose.
const zodIntegerRange = { minimum: -9007199254740991, maximum: 9007199254740991 };

/** Differences in bounds between two schemas that describe the same input: `core` as published by part_catalog and `mcp` as published by an MCP tool. */
function boundDifferences(core, coreRoot, mcp, mcpRoot) {
  const found = [];
  const open = (schema, root) => {
    let value = resolveSchemaRef(root, schema);
    // An optional or nullable value is a union with null; only the other branch carries bounds.
    for (let depth = 0; depth < 8; depth += 1) {
      const branches = (value.anyOf ?? value.oneOf)?.filter(branch => branch.type !== 'null');
      if (branches?.length !== 1) break;
      value = resolveSchemaRef(root, branches[0]);
    }
    return value;
  };
  const alternatives = (value, root) => (value.anyOf ?? value.oneOf)?.map(branch => resolveSchemaRef(root, branch));
  // `const: 1` and `minimum: 1, maximum: 1` bound a number in the same way.
  const bounded = value => typeof value.const === 'number' ? { ...value, minimum: value.const, maximum: value.const } : value;
  const walk = (left, right, path, depth) => {
    if (depth > 24) return;
    const a = bounded(open(left, coreRoot));
    const b = bounded(open(right, mcpRoot));
    const aBranches = alternatives(a, coreRoot);
    const bBranches = alternatives(b, mcpRoot);
    // A tagged union pairs its variants by `kind`; a variant on only one side is a difference of its own.
    if (aBranches?.length > 1 && aBranches.every(branch => branch.properties?.kind?.const !== undefined)) {
      for (const branch of aBranches) {
        const kind = branch.properties.kind.const;
        const match = bBranches?.find(candidate => candidate.properties?.kind?.const === kind);
        if (match) walk(branch, match, `${path}<${kind}>`, depth + 1);
        else found.push({ path: `${path}<${kind}>`, keyword: 'variant', detail: 'missing from the MCP schema' });
      }
      for (const branch of bBranches ?? []) {
        if (!aBranches.some(candidate => candidate.properties?.kind?.const === branch.properties?.kind?.const)) found.push({ path: `${path}<${branch.properties?.kind?.const}>`, keyword: 'variant', detail: 'only in the MCP schema' });
      }
      return;
    }
    // Other unions (such as an inline icon or an asset handle) contribute their properties but no bounds of their own.
    const shape = (value, branches) => ({ ...(branches ?? []).reduce((all, branch) => ({ ...all, ...branch.properties }), {}), ...value.properties });
    const union = value => (value.anyOf ?? value.oneOf)?.length > 1;
    if (!union(a) && !union(b)) {
      for (const keyword of boundKeywords) {
        const normalize = value => value === zodIntegerRange[keyword] ? undefined : value;
        const core = a[keyword];
        const mcp = normalize(b[keyword]);
        if (core !== mcp) found.push({ path, keyword, detail: `core ${core ?? 'none'}, MCP ${mcp ?? 'none'}` });
      }
      if (a.items && b.items) walk(a.items, b.items, `${path}[]`, depth + 1);
      // A tuple (a route point) bounds each position in prefixItems; a position that only one side publishes is a difference of its own.
      for (let index = 0; index < Math.max(a.prefixItems?.length ?? 0, b.prefixItems?.length ?? 0); index += 1) {
        const [coreItem, mcpItem] = [a.prefixItems?.[index], b.prefixItems?.[index]];
        if (coreItem && mcpItem) walk(coreItem, mcpItem, `${path}[${index}]`, depth + 1);
        else found.push({ path: `${path}[${index}]`, keyword: 'prefixItems', detail: coreItem ? 'missing from the MCP schema' : 'only in the MCP schema' });
      }
    }
    const aProperties = shape(a, aBranches);
    const bProperties = shape(b, bBranches);
    for (const name of Object.keys(aProperties)) {
      if (bProperties[name]) walk(aProperties[name], bProperties[name], `${path}.${name}`, depth + 1);
      else found.push({ path: `${path}.${name}`, keyword: 'property', detail: 'missing from the MCP schema' });
    }
    for (const name of Object.keys(bProperties)) if (!aProperties[name]) found.push({ path: `${path}.${name}`, keyword: 'property', detail: 'only in the MCP schema' });
  };
  walk(core, mcp, 'spec', 0);
  return found;
}

// Intentional differences, by path and keyword. An entry that no longer matches fails the test, so the list cannot rot.
const partSchemaDrift = [
  {
    reason: 'A reference is matched against the IDs that exist (a part preset against the catalog), so core publishes no length for it; MCP adds the ID bounds as a hint.',
    paths: {
      'spec.preset': ['minLength', 'maxLength'],
      'spec.data<interactive>.spec.initial_state.group_id': ['minLength', 'maxLength'],
      'spec.data<interactive>.spec.initial_state.selected_id': ['minLength', 'maxLength'],
      'spec.data<interactive>.spec.items[].group_id': ['minLength', 'maxLength'],
      'spec.data<swimlane>.flows[].from': ['minLength', 'maxLength'],
      'spec.data<swimlane>.flows[].to': ['minLength', 'maxLength'],
      'spec.data<sequence>.messages[].from': ['minLength', 'maxLength'],
      'spec.data<sequence>.messages[].to': ['minLength', 'maxLength'],
      'spec.data<sankey>.links[].from': ['minLength', 'maxLength'],
      'spec.data<sankey>.links[].to': ['minLength', 'maxLength'],
      'spec.data<architecture>.relations[].from': ['minLength', 'maxLength'],
      'spec.data<architecture>.relations[].to': ['minLength', 'maxLength'],
      'spec.data<tree>.nodes[].parent': ['maxLength'],
      'spec.data<diagram>.graph.edges[].source': ['minLength', 'maxLength'],
      'spec.data<diagram>.graph.edges[].target': ['minLength', 'maxLength'],
      'spec.data<diagram>.graph.nodes[].group': ['minLength', 'maxLength'],
      'spec.data<diagram>.graph.groups[].parent': ['minLength', 'maxLength'],
    },
  },
  {
    reason: 'An index is checked against the length of the list it points into; MCP publishes the largest index that any list length allows.',
    paths: {
      'spec.data<interactive>.spec.initial_state.dimension': ['maximum'],
      'spec.data<swimlane>.steps[].lane': ['maximum'],
      'spec.data<journey>.highlight': ['maximum'],
      'spec.data<network>.edges[].from': ['maximum'],
      'spec.data<network>.edges[].to': ['maximum'],
      'spec.data<timeline>.tasks[].start': ['maximum'],
      'spec.data<timeline>.tasks[].end': ['maximum'],
    },
  },
  {
    reason: 'Core also accepts an explicit empty list, which is the default; MCP asks for the whole set or none.',
    paths: {
      'spec.data<harvey_matrix>.legend': ['minItems'],
      'spec.data<raci>.legend': ['minItems'],
      'spec.data<risk_matrix>.zone_labels': ['minItems'],
    },
  },
];
const allowedPartSchemaDrift = difference => partSchemaDrift.some(entry => entry.paths[difference.path]?.includes(difference.keyword));

/** Runs `run(core, input)` with the part schema that part_catalog publishes and the create_part input schema that zod publishes. apply_operations, compose_slide and the other tools reuse the same part spec, so create_part stands for all of them. */
async function withPartSchemas(run) {
  const client = new Client({ name: 'aislide-issue67-drift', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  let core;
  try {
    await client.connect(transport);
    const result = await client.callTool({ name: 'part_catalog', arguments: { detail: 'full' } });
    assert.ok(!result.isError, JSON.stringify(result.content));
    core = JSON.parse(result.content[0].text).schema;
  } finally {
    await client.close();
  }
  await feedbackMcpFixture(async ({ registrations }) => {
    await run(core, z.toJSONSchema(registrations.get('create_part').config.inputSchema, { io: 'input' }));
  });
}

test('issue67 the MCP part input schema publishes the bounds that the core part schema publishes', async () => {
  await withPartSchemas(async (core, input) => {
    const found = boundDifferences(core, core, input.properties.spec, input);
    const unexplained = found.filter(difference => !allowedPartSchemaDrift(difference));
    assert.equal(unexplained.length, 0, `${unexplained.length} bounds differ between the MCP and core part schemas:\n${unexplained.map(difference => `${difference.path} ${difference.keyword}: ${difference.detail}`).join('\n')}`);
    const stale = partSchemaDrift.flatMap(entry => Object.entries(entry.paths).flatMap(([path, keywords]) => keywords.filter(keyword => !found.some(difference => difference.path === path && difference.keyword === keyword)).map(keyword => `${path} ${keyword}`)));
    assert.deepEqual(stale, [], 'every allowed difference still exists');
  });
});

test('issue67 the bounds comparison reports a drift at every depth, including each position of a tuple', async () => {
  await withPartSchemas(async (core, input) => {
    // A manual route point is the one tuple in the part schema: its x and y bounds live in prefixItems, not in items.
    const waypoints = root => {
      const variant = root.properties.spec.properties.data.oneOf.find(entry => entry.properties.kind.const === 'diagram');
      const graph = resolveSchemaRef(root, variant.properties.graph);
      return resolveSchemaRef(root, resolveSchemaRef(root, graph.properties.edges).items).properties.waypoints;
    };
    const unexplained = root => boundDifferences(core, core, root.properties.spec, root).filter(difference => !allowedPartSchemaDrift(difference)).map(({ path, keyword }) => ({ path, keyword }));
    assert.deepEqual(unexplained(input), [], 'the published schemas agree before any change');
    const route = 'spec.data<diagram>.graph.edges[].waypoints';
    for (const [name, change, expected] of [
      ['the x bound of a route point', points => { points.items.prefixItems[0].maximum += 1; }, { path: `${route}[][0]`, keyword: 'maximum' }],
      ['the y bound of a route point', points => { points.items.prefixItems[1].maximum += 1; }, { path: `${route}[][1]`, keyword: 'maximum' }],
      ['the lower x bound of a route point', points => { points.items.prefixItems[0].minimum -= 1; }, { path: `${route}[][0]`, keyword: 'minimum' }],
      ['the number of coordinates of a route point', points => { points.items.maxItems += 1; }, { path: `${route}[]`, keyword: 'maxItems' }],
      ['the number of route points', points => { points.maxItems += 1; }, { path: route, keyword: 'maxItems' }],
      ['a tuple position that MCP does not publish', points => { points.items.prefixItems.pop(); }, { path: `${route}[][1]`, keyword: 'prefixItems' }],
      ['a tuple position that only MCP publishes', points => { points.items.prefixItems.push({ type: 'number' }); }, { path: `${route}[][2]`, keyword: 'prefixItems' }],
    ]) {
      const changed = structuredClone(input);
      change(waypoints(changed));
      assert.deepEqual(unexplained(changed), [expected], name);
    }
  });
});

test('recipe MCP discovers semantic candidates and uses strict bounded input schemas', async () => {
  await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
    for (const name of ['recommend_recipes', 'preview_recipe', 'apply_recipe']) assert.ok(registrations.has(name), `Missing ${name}`);
    fixture.onRequest = async request => request.op === 'recipe_catalog' ? { version: 1, visual_quality_verified: false, recipes: [{ id: 'layer-role-map' }, { id: 'source-reading' }, { id: 'activity-outcome' }] } : { candidates: [{ recipe_id: 'source-reading', variant: 'visual-left', missing_inputs: ['image'], reason: 'Read the source', fallback: 'split-content' }] };
    const found = await call('discover_tools', { query: 'recipe', limit: 20 });
    assert.ok(JSON.stringify(found).includes('recommend_recipes'));
    assert.equal((await call('recommend_recipes')).recipes.length, 3);
    const candidates = await call('recommend_recipes', { intent: { relationship: 'evidence_reading', item_count: 2 } });
    assert.deepEqual(candidates.candidates[0].missing_inputs, ['image']);
    await call('recommend_recipes', { intent: { relationship: 'entity_instance', actual_relationship: 'entity_instance', item_count: 2, reader_goal: 'understand_relationship' } });
    await call('recommend_recipes', { intent: { relationship: 'evidence_reading', item_count: 2, source_dimensions: { width: 825, height: 290 }, reader_goal: 'trace_flow', needs_exact_positions: false } });
    const selection = { deck_id: randomUUID(), slide_id: 'slide-1', id: 'recipe', variant: 'shift-rows', input: { version: 1, title: 'Synthetic measures', source_caption: 'Synthetic only', takeaway: 'Define outcomes', data: { kind: 'activity_outcome', from_label: 'Activity', to_label: 'Outcome', changes: [{ activity: 'Work', outcome: 'Result', definition: 'Supplied definition' }, { activity: 'Review', outcome: 'Correction', definition: 'Explicit criteria' }], measurement_conditions: 'Synthetic conditions' } } };
    const preview = registrations.get('preview_recipe');
    assert.equal(preview.config.annotations.readOnlyHint, true);
    assert.equal(preview.config.inputSchema.safeParse(selection).success, true);
    assert.equal(preview.config.inputSchema.safeParse({ ...selection, input: { ...selection.input, takeaway_emphasis: { strength: 'strong', relationship: 'conditional' } } }).success, true);
    assert.equal(preview.config.inputSchema.safeParse({ ...selection, input: { ...selection.input, takeaway_emphasis: { style: 'outline', relationship: 'standalone' } } }).success, true);
    for (const style of ['closing', 'solid']) assert.equal(preview.config.inputSchema.safeParse({ ...selection, input: { ...selection.input, takeaway_emphasis: { style } } }).success, true, style);
    for (const takeaway_emphasis of [{ style: 'unknown' }, { strength: 'urgent' }, { relationship: 'guess' }, { extra: true }]) {
      assert.equal(preview.config.inputSchema.safeParse({ ...selection, input: { ...selection.input, takeaway_emphasis } }).success, false);
    }
    const apply = registrations.get('apply_recipe');
    assert.equal(apply.config.annotations.readOnlyHint, false);
    assert.equal(apply.config.inputSchema.safeParse(selection).success, false, 'Apply requires base and candidate anchors');
    const guarded = { ...selection, expected_revision: 0, expected_hash: 'a'.repeat(64), candidate_hash: 'b'.repeat(64) };
    assert.equal(apply.config.inputSchema.safeParse(guarded).success, true);
    for (const invalid of [{ ...selection, max_dimension: 159 }, { ...selection, variant: 'unknown' }, { ...selection, id: '../replace' }, { ...selection, document: {} }, { ...selection, input: { ...selection.input, title: 'x'.repeat(121) } }, { ...selection, input: { ...selection.input, data: { ...selection.input.data, measurement_conditions: '' } } }, { ...selection, input: { ...selection.input, data: { ...selection.input.data, changes: Array(4).fill(selection.input.data.changes[0]) } } }]) {
      assert.equal(preview.config.inputSchema.safeParse(invalid).success, false);
    }
  }, ['--tool-profile', 'compact']);
});

test('recipe MCP previews and applies registered source images without echoing their bytes', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-recipe-mcp-'));
  const base64 = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jg7EAAAAASUVORK5CYII=';
  try {
    await writeFile(join(directory, 'synthetic.png'), Buffer.from(base64, 'base64'));
    await feedbackMcpFixture(async ({ registrations, calls, call, fixture }) => {
      const created = await call('create_presentation', { title: 'Synthetic recipes' });
      const asset = await register(call, { path: 'synthetic.png' });
      const selection = { deck_id: created.deck_id, slide_id: 'slide-1', id: 'recipe', variant: 'visual-left', input: { version: 1, title: 'Synthetic source', source_caption: 'Synthetic source only', takeaway: 'Preserve the figure', notes: 'Notes retained', data: { kind: 'source_reading', image: { asset_id: asset.asset_id, alt: 'Synthetic evidence figure' }, readings: [{ label: 'Order', detail: 'Supplied reading' }, { label: 'Scope', detail: 'Supplied condition' }] } } };
      const before = await call('get_document', { deck_id: created.deck_id, history: true });
      fixture.onRequest = async request => {
        if (request.op === 'preview_recipe') return { recipe_id: 'source-reading', variant: request.variant, base_revision: request.document.revision, base_hash: request.document.hash, candidate_hash: 'b'.repeat(64), layout_checked: true, semantic_truth_verified: false, office_visual_parity_verified: false, preview: { revision: 1, hash: 'b'.repeat(64), pages: [{ slide_id: request.slide_id, page_index: 0, image_index: 0 }], images: [{ base64, mime_type: 'image/png', width: 1, height: 1, byte_length: Buffer.from(base64, 'base64').length, sha256: createHash('sha256').update(Buffer.from(base64, 'base64')).digest('hex') }], warnings: [], office_visual_parity: false } };
        assert.equal(request.op, 'apply_recipe');
        assert.equal(request.expected_hash, request.document.hash);
        assert.equal(request.candidate_hash, 'b'.repeat(64));
        return { document: { ...request.document, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] } };
      };
      const tool = registrations.get('preview_recipe');
      const response = await tool.callback(tool.config.inputSchema.parse(selection), { signal: new AbortController().signal });
      assert.equal(response.isError, undefined);
      assert.equal(response.content.filter(block => block.type === 'image').length, 1);
      assert.equal(response.content[1].data, base64);
      const metadata = JSON.parse(response.content[0].text);
      assert.equal(metadata.preview.images[0].base64, undefined);
      assert.equal(metadata.base_hash, 'a'.repeat(64));
      assert.equal(metadata.candidate_hash, 'b'.repeat(64));
      assert.equal(metadata.office_visual_parity_verified, false);
      const request = calls.at(-1).request;
      assert.equal(request.input.data.image.base64, base64);
      assert.equal(request.input.data.image.mime_type, 'image/png');
      assert.equal(request.input.data.image.asset_id, undefined);
      assert.deepEqual(await call('get_document', { deck_id: created.deck_id, history: true }), before);
      const applied = await call('apply_recipe', { ...selection, expected_revision: 0, expected_hash: metadata.base_hash, candidate_hash: metadata.candidate_hash });
      assert.equal(applied.revision, 1);
      assert.equal(applied.hash, metadata.candidate_hash);
      assert.equal(applied.can_undo, true);
      assert.equal(calls.at(-1).request.input.data.image.base64, base64);
      assert.ok(!JSON.stringify(applied).includes(base64));
    }, ['--tool-profile', 'compact', '--asset-dir', directory]);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('recipe MCP actual eight-variant workflow preserves input through PPTX reopen and one Undo', { timeout: 180000 }, async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-recipe-live-'));
  const sharp = (await import('sharp')).default;
  const image = await sharp({ create: { width: 360, height: 120, channels: 3, background: '#007f73' } }).png().toBuffer();
  await writeFile(join(directory, 'synthetic.png'), image, { flag: 'wx' });
  const client = new Client({ name: 'recipe-live-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'compact', '--asset-dir', directory, '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, argumentsValue = {}) => {
    const result = await client.callTool({ name, arguments: argumentsValue });
    assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text);
  };
  const inputs = [
    { version: 1, title: '\u5c64\u3068\u5f79\u5272\u306e\u5bfe\u5fdc', source_caption: 'Synthetic layer example; not product documentation.', takeaway: '\u89b3\u6e2c\u3092\u7406\u89e3\u3057\u3066\u304b\u3089\u884c\u52d5\u3059\u308b', notes: 'Synthetic notes\nLayer roles are supplied.', data: { kind: 'layer_role_map', layer_heading: '\u5c64', role_heading: '\u5f79\u5272', layers: [{ id: 'signals', label: '\u30b7\u30b0\u30ca\u30eb', role: '\u89b3\u6e2c\u3059\u308b\u60c5\u5831' }, { id: 'context', label: '\u30b3\u30f3\u30c6\u30ad\u30b9\u30c8', role: '\u8abf\u67fb\u306e\u7406\u89e3' }, { id: 'actions', label: '\u30a2\u30af\u30b7\u30e7\u30f3', role: '\u627f\u8a8d\u3055\u308c\u305f\u5bfe\u5fdc' }] } },
    { version: 1, title: '\u539f\u56f3\u3068\u8aad\u307f\u89e3\u304d', source_caption: 'Synthetic figure; not factual evidence.', takeaway: '\u539f\u56f3\u3068\u9069\u7528\u6761\u4ef6\u3092\u78ba\u8a8d\u3059\u308b', notes: 'Synthetic notes\nImage bytes must remain unchanged.', data: { kind: 'source_reading', image: { alt: 'Synthetic contained source figure' }, readings: [{ label: '\u9806\u5e8f', detail: '\u56f3\u306e\u9806\u5e8f\u3092\u78ba\u8a8d\u3059\u308b' }, { label: '\u6761\u4ef6', detail: '\u9069\u7528\u7bc4\u56f2\u3092\u63c3\u3048\u3066\u8aad\u3080' }] } },
    { version: 1, title: '\u6d3b\u52d5\u3068\u6210\u679c\u306e\u5b9a\u7fa9', source_caption: 'Synthetic measures; no effectiveness claim.', takeaway: '\u6210\u679c\u306e\u5b9a\u7fa9\u3092\u63c3\u3048\u3066\u6bd4\u8f03\u3059\u308b', notes: 'Synthetic notes\nNo measured values are inferred.', data: { kind: 'activity_outcome', from_label: '\u6d3b\u52d5', to_label: '\u6210\u679c', changes: [{ activity: '\u51e6\u7406\u4ef6\u6570', outcome: '\u66dd\u9732\u306e\u89e3\u6d88', definition: '\u5bfe\u8c61\u3068\u7d42\u4e86\u6761\u4ef6\u3092\u63c3\u3048\u308b' }, { activity: '\u30ec\u30d3\u30e5\u30fc\u4ef6\u6570', outcome: '\u30a2\u30af\u30bb\u30b9\u306e\u898b\u76f4\u3057', definition: '\u7bc4\u56f2\u3068\u5b8c\u4e86\u5224\u5b9a\u3092\u8a18\u9332\u3059\u308b' }], measurement_conditions: '\u67b6\u7a7a\u4f8b\u3002\u671f\u9593\u30fb\u5bfe\u8c61\u30fb\u7d42\u4e86\u6761\u4ef6\u306e\u78ba\u8a8d\u304c\u5fc5\u8981\u3002' } },
  ];
  inputs.push(
    { version: 1, title: 'Synthetic definition and instances', source_caption: 'Synthetic identity example.', takeaway: 'Definition and instance have distinct roles.', notes: 'Synthetic exact entity notes.', data: { kind: 'entity_instance_map', definition: { label: 'Definition', detail: 'Common configuration' }, relation_label: 'Creates', instances: [{ label: 'Tenant A', detail: 'Local permissions' }, { label: 'Tenant B', detail: 'Independent permissions' }] } },
    { version: 1, title: 'Synthetic screenshot interpretation', source_caption: 'Synthetic screen only.', takeaway: 'Inspect supplied locations.', notes: 'Synthetic exact screenshot notes.', data: { kind: 'screenshot_reading', image: { alt: 'Synthetic controls' }, callouts: [{ x: 0.2, y: 0.4, label: 'Subject', detail: 'Inspect the subject.' }, { x: 0.7, y: 0.6, label: 'Condition', detail: 'Inspect the condition.' }] } },
  );
  const cases = [[0, 'diagram-table'], [0, 'annotated-layers'], [1, 'visual-left'], [1, 'visual-right'], [2, 'shift-rows'], [1, 'visual-top'], [3, 'definition-instances'], [4, 'position-callouts']];
  for (const input of inputs) input.component_profile = 'technical_briefing';
  const previews = [];
  const selections = [];
  const content = element => [element.text ?? '', ...(element.children ?? []).map(content), ...(element.rows ?? []).flat()].join('');
  try {
    await client.connect(transport);
    assert.equal((await call('recommend_recipes')).recipes.length, 10);
    const missing = await call('recommend_recipes', { intent: { relationship: 'evidence_reading', item_count: 2 } });
    assert.ok(missing.candidates.every(candidate => candidate.missing_inputs.includes('image')));
    const created = await call('create_presentation', { title: 'Synthetic recipe workflow', setup: { design_preset: 'minimal', font_family: 'Yu Gothic' } });
    const deck_id = created.deck_id;
    const { roles } = (await call('get_design', { deck_id, component_profile: 'technical_briefing' })).component_profile;
    assert.equal(roles.title.font_size, 40);
    assert.equal(roles.source.frame.y, 650);
    await call('edit_slides', { deck_id, expected_revision: 0, operations: Array.from({ length: cases.length - 1 }, (_unused, index) => ({ op: 'insert', id: `slide-${index + 2}`, after: `slide-${index + 1}`, title: '' })) });
    const asset_id = (await register(call, { path: 'synthetic.png' })).asset_id;
    inputs[1].data.image.asset_id = asset_id;
    inputs[4].data.image.asset_id = asset_id;
    const wide = await call('recommend_recipes', { intent: { relationship: 'evidence_reading', item_count: 2, has_source_image: true, source_dimensions: { width: 360, height: 120 }, reader_goal: 'trace_flow' } });
    assert.equal(wide.candidates[0].variant, 'visual-top');
    const rejected = await call('recommend_recipes', { intent: { relationship: 'layers', actual_relationship: 'entity_instance', item_count: 2 } });
    assert.equal(rejected.status, 'no_suitable_recipe');
    assert.deepEqual(rejected.candidates, []);
    for (const [index, [inputIndex, variant]] of cases.entries()) {
      const selection = { deck_id, slide_id: `slide-${index + 1}`, id: `recipe${index + 1}`, input: inputs[inputIndex], variant };
      selections.push(selection);
      const before = await call('get_document', { deck_id, history: true });
      const response = await client.callTool({ name: 'preview_recipe', arguments: { ...selection, max_dimension: 1280 } });
      assert.ok(!response.isError, JSON.stringify(response.content));
      const candidate = JSON.parse(response.content[0].text);
      assert.equal(candidate.base_hash, before.document.hash);
      assert.equal(candidate.base_revision, before.document.revision);
      assert.equal(candidate.semantic_truth_verified, false);
      assert.equal(candidate.office_visual_parity_verified, false);
      const picture = response.content.find(block => block.type === 'image');
      assert.equal(picture.mimeType, 'image/png');
      const bytes = Buffer.from(picture.data, 'base64');
      const dimensions = await sharp(bytes).metadata();
      assert.ok(dimensions.width > 0 && dimensions.height > 0 && dimensions.width <= 1280);
      previews.push(bytes);
      assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
      const guarded = { ...selection, expected_revision: candidate.base_revision, expected_hash: candidate.base_hash, candidate_hash: candidate.candidate_hash };
      const mismatch = await client.callTool({ name: 'apply_recipe', arguments: { ...guarded, candidate_hash: '0'.repeat(64) } });
      assert.equal(mismatch.isError, true);
      assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
      const applied = await call('apply_recipe', guarded);
      assert.equal(applied.hash, candidate.candidate_hash);
      assert.equal(applied.revision, candidate.base_revision + 1);
      const after = await call('get_document', { deck_id });
      assert.equal(after.deck.slides[index].notes, selection.input.notes);
      const visible = after.deck.slides[index].elements.map(content).join('');
      for (const field of ['title', 'source_caption', 'takeaway']) assert.ok(visible.includes(selection.input[field]), `${variant} lost ${field}`);
      if (inputIndex === 1) {
        const retained = after.deck.slides[index].elements.find(element => element.type === 'picture');
        assert.equal(retained.base64, image.toString('base64'));
        assert.equal(retained.alt, inputs[1].data.image.alt);
        assert.ok(Math.abs(retained.width / retained.height - 3) < 0.001);
      }
      if (inputIndex === 2) assert.ok(visible.includes(selection.input.data.measurement_conditions));
      if (index === 0) {
        await call('undo', { deck_id });
        assert.equal((await call('get_document', { deck_id })).hash, before.document.hash);
        assert.equal((await client.callTool({ name: 'apply_recipe', arguments: guarded })).isError, true, 'Undo advances revision; old preview anchors must remain stale');
        const fresh = await call('preview_recipe', { ...selection, max_dimension: 640, include_images: false });
        assert.equal((await call('apply_recipe', { ...selection, expected_revision: fresh.base_revision, expected_hash: fresh.base_hash, candidate_hash: fresh.candidate_hash })).hash, candidate.candidate_hash);
      }
    }
    const saved = await call('export_file', { deck_id, filename: 'recipes-synthetic.pptx' });
    const bytes = await readFile(saved.path);
    assert.equal(bytes.subarray(0, 2).toString(), 'PK');
    assert.equal(createHash('sha256').update(bytes).digest('hex'), saved.sha256);
    const reopened = await openFile(call, bytes.toString('base64'));
    const restored = await call('get_document', { deck_id: reopened.deck_id });
    assert.equal(restored.deck.slides.length, cases.length);
    for (const [index, selection] of selections.entries()) {
      const slide = restored.deck.slides[index];
      assert.equal(slide.notes, selection.input.notes);
      const visible = slide.elements.map(content).join('');
      for (const field of ['title', 'source_caption', 'takeaway']) assert.ok(visible.includes(selection.input[field]), `reopen lost ${field}`);
      if (selection.input.data.kind === 'source_reading') assert.equal(slide.elements.find(element => element.type === 'picture').base64, image.toString('base64'));
      if (selection.input.data.kind === 'activity_outcome') assert.ok(visible.includes(selection.input.data.measurement_conditions));
    }
    assert.deepEqual(await readFile(join(directory, 'synthetic.png')), image);
    assert.deepEqual(await readFile(saved.path), bytes);
    if (process.env.AISLIDE_RECIPE_TEST_OUTPUT) {
      const destination = process.env.AISLIDE_RECIPE_TEST_OUTPUT;
      await mkdir(destination);
      await writeFile(join(destination, 'recipes-synthetic.pptx'), bytes, { flag: 'wx' });
      for (const [index, imageBytes] of previews.entries()) await writeFile(join(destination, `page-${String(index + 1).padStart(3, '0')}.png`), imageBytes, { flag: 'wx' });
      const tiles = await Promise.all(previews.map(imageBytes => sharp(imageBytes).resize(640, 360).toBuffer()));
      const sheet = await sharp({ create: { width: 1296, height: Math.ceil(cases.length / 2) * 368, channels: 3, background: '#d9dde2' } }).composite(tiles.map((input, index) => ({ input, left: index % 2 * 648, top: Math.floor(index / 2) * 368 }))).jpeg().toBuffer();
      await writeFile(join(destination, 'overview.jpg'), sheet, { flag: 'wx' });
      await writeFile(join(destination, 'proof.json'), JSON.stringify({ synthetic: true, model_inference: false, office_visual_parity_verified: false, slide_count: cases.length, pptx_sha256: saved.sha256, source_image_sha256: createHash('sha256').update(image).digest('hex'), variants: cases.map(([_inputIndex, variant]) => variant), preview_mutation: false, exact_candidate_verified: true, one_undo_verified: true, pptx_reopen_verified: true, shared_component_profile: true, rejected_relation_verified: true }, null, 2), { flag: 'wx' });
    }
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('recipe MCP applies the recipes that show one figure, with icons by name', { timeout: 180000 }, async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-figure-recipes-'));
  const client = new Client({ name: 'figure-recipe-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'compact', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, argumentsValue = {}) => {
    const result = await client.callTool({ name, arguments: argumentsValue });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  const page = data => ({ version: 1, title: 'Synthetic page', source_caption: 'Synthetic example; not evidence.', takeaway: 'The figure carries this message.', data });
  const peers = [{ label: 'Collect', detail: 'Signals from every source.', icon: { name: 'radar' } }, { label: 'Act', detail: 'A response that somebody owns.', icon: { name: 'zap' } }];
  const figures = [
    ['check-matrix', 'matrix/checks', { kind: 'option_comparison', criterion_heading: 'Criterion', options: [{ label: 'Build' }, { label: 'Buy', highlight: true }], criteria: [{ label: 'Runs in our region', cells: ['yes', 'partial'] }, { label: 'Price per user', cells: ['$12', '$9'] }] }],
    ['rated-matrix', 'matrix/harvey-balls', { kind: 'option_comparison', options: [{ label: 'Build' }, { label: 'Buy' }], criteria: [{ label: 'Coverage', cells: ['1', '4'] }, { label: 'Effort', cells: ['0', '3'] }], scale: ['None', 'Low', 'Medium', 'High', 'Full'] }],
    ['milestone-axis', 'flow/milestones', { kind: 'milestone_plan', events: [{ date: 'April', label: 'Kick-off', detail: 'Team and scope are agreed.' }, { date: 'June', label: 'Pilot result', emphasis: true }] }],
    ['dated-schedule', 'gantt-chart/schedule', { kind: 'milestone_plan', today: '2027-05-20', events: [{ date: '2027-06-30', label: 'Pilot result' }], tasks: [{ label: 'Run the pilot', start: '2027-04-12', end: '2027-06-25', status: 'active', progress: 0.5 }] }],
    ['swimlane', 'flow/swimlane', { kind: 'process_handoff', lanes: ['Requester', 'Reviewer'], steps: [{ id: 'ask', label: 'Request access', lane: 0 }, { id: 'check', label: 'Check the reason', lane: 1 }] }],
    ['icon-rows', 'list/icon-rows', { kind: 'peer_concepts', peers }],
    ['icon-cards', 'list-horizontal/icon-cards', { kind: 'peer_concepts', peers: peers.map(peer => ({ ...peer, points: ['Synthetic attribute'] })) }],
    ['layered-stack', 'layer/stack', { kind: 'architecture_overview', layers: [{ label: 'Channels', items: [{ label: 'Web' }], icon: { name: 'monitor' } }, { label: 'Data', emphasis: true }], side: { label: 'Identity' } }],
    ['container-diagram', 'correlation/c4-container', { kind: 'architecture_overview', system: 'Order system', elements: [{ id: 'clerk', label: 'Clerk', kind: 'person' }, { id: 'web', label: 'Web client', kind: 'container' }], relations: [{ from: 'clerk', to: 'web', label: 'Places orders' }] }],
  ];
  const pictures = element => [...(element.type === 'picture' ? [element] : []), ...(element.children ?? []).flatMap(pictures)];
  try {
    await client.connect(transport);
    const { recipes } = await call('recommend_recipes');
    const listed = recipes.slice(5).flatMap(recipe => recipe.variants.map(variant => [variant.id, variant.part]));
    assert.deepEqual(listed, figures.map(([variant, preset]) => [variant, preset]), 'the input schema takes every variant that the catalog lists');
    const { candidates } = await call('recommend_recipes', { intent: { relationship: 'milestones', item_count: 4, reader_goal: 'plan_actions' } });
    assert.deepEqual(candidates.map(candidate => candidate.variant), ['dated-schedule', 'milestone-axis']);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic figure recipes' });
    await call('edit_slides', { deck_id, expected_revision: 0, operations: figures.slice(1).map((_figure, index) => ({ op: 'insert', id: `slide-${index + 2}`, after: `slide-${index + 1}`, title: '' })) });
    for (const [index, [variant, preset, data]] of figures.entries()) {
      const selection = { deck_id, slide_id: `slide-${index + 1}`, id: `recipe${index + 1}`, input: page(data), variant };
      const preview = await call('preview_recipe', { ...selection, include_images: false });
      await call('apply_recipe', { ...selection, expected_revision: preview.base_revision, expected_hash: preview.base_hash, candidate_hash: preview.candidate_hash });
      const document = await call('get_document', { deck_id });
      const part = document.parts.find(entry => entry.slide_id === selection.slide_id);
      assert.deepEqual([part.spec.preset, part.stale], [preset, false], variant);
      const icons = pictures({ children: document.deck.slides[index].elements });
      assert.equal(icons.length, JSON.stringify(data).split('"icon"').length - 1, `${variant} draws each icon that was named`);
    }
    const saved = await call('export_file', { deck_id, filename: 'figure-recipes.pptx' });
    const reopened = await openFile(call, (await readFile(saved.path)).toString('base64'));
    assert.ok((await call('get_document', { deck_id: reopened.deck_id })).parts.every(part => part.stale === false), 'the figures stay editable parts in the exported file');
    // What a variant would leave out is refused with the variant that shows it, and the schema knows no other field.
    const refused = async (variant, data) => {
      const result = await client.callTool({ name: 'preview_recipe', arguments: { deck_id, slide_id: 'slide-1', id: 'refused', input: page(data), variant } });
      assert.equal(result.isError, true, variant);
      return result.content[0].text;
    };
    assert.match(await refused('icon-rows', { kind: 'peer_concepts', peers: peers.map(peer => ({ ...peer, tag: 'New' })) }), /peers\/0\/tag: icon-rows does not show it; use icon-cards/);
    assert.match(await refused('swimlane', { kind: 'process_handoff', lanes: ['Requester', 'Reviewer'], steps: [{ id: 'ask', label: 'Request access', lane: 0, owner: 'nobody' }, { id: 'check', label: 'Check the reason', lane: 1 }] }), /owner/);
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('compose_slide and a recipe make pages in a presentation that was saved and opened again', { timeout: 180000 }, async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-opened-pages-'));
  const client = new Client({ name: 'opened-pages-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'compact', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, argumentsValue = {}) => {
    const result = await client.callTool({ name, arguments: argumentsValue });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  const reopened = async (deck_id, filename) => (await openFile(call, (await readFile((await call('export_file', { deck_id, filename })).path)).toString('base64'))).deck_id;
  try {
    await client.connect(transport);
    const { deck_id: made } = await call('create_presentation', { title: 'Synthetic', setup: { design_preset: 'trust' } });
    const deck_id = await reopened(made, 'first.pptx');
    const { revision } = await call('edit_slides', { deck_id, expected_revision: 0, operations: [{ op: 'insert', id: 'page', title: 'New' }, { op: 'insert', id: 'recipe', title: 'New' }] });
    const before = await call('get_deck_summary', { deck_id });
    const spec = { title: 'What comes next', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec: { version: 1, preset: 'list-horizontal/icon-cards', title: '', data: { kind: 'icon_cards', cards: [{ label: 'Ask', icon: { name: 'radar' } }, { label: 'Check', icon: { name: 'zap' } }] } } } } };
    const composed = await call('apply_operations', { deck_id, expected_revision: revision, expected_hash: before.hash, operations: [{ op: 'compose_slide', slide_id: 'page', id: 'c', spec }, { op: 'update_notes', slide_id: 'page', notes: 'What to say here.' }] });
    assert.doesNotMatch(JSON.stringify(composed), /DESIGN_ARRANGEMENT_PLAIN/);
    await call('undo', { deck_id });
    assert.equal((await call('get_deck_summary', { deck_id })).hash, before.hash);
    await call('redo', { deck_id });
    const selection = { deck_id, slide_id: 'recipe', id: 'r', variant: 'icon-rows', input: { version: 1, title: 'Two peers', source_caption: 'Synthetic example.', takeaway: 'Both are needed.', data: { kind: 'peer_concepts', peers: [{ label: 'Collect', icon: { name: 'radar' } }, { label: 'Act', icon: { name: 'zap' } }] } } };
    const preview = await call('preview_recipe', { ...selection, include_images: false });
    await call('apply_recipe', { ...selection, expected_revision: preview.base_revision, expected_hash: preview.base_hash, candidate_hash: preview.candidate_hash });
    const { parts, deck } = await call('get_document', { deck_id: await reopened(deck_id, 'second.pptx') });
    assert.deepEqual(parts.map(part => [part.slide_id, part.stale]), [['page', false], ['recipe', false]]);
    assert.equal(deck.slides[1].notes, 'What to say here.');
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('issue22 MCP discovers bounded metadata detach without raw patch paths', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const tool = registrations.get('detach_part');
    assert.ok(tool);
    assert.equal(tool.config.annotations.readOnlyHint, false);
    assert.match(tool.config.description, /native|geometry/i);
    const found = await call('discover_tools', { query: 'detach_part' });
    assert.ok(JSON.stringify(found).includes('detach_part'));
    const created = await call('create_presentation', { title: 'Synthetic detach' });
    const input = { deck_id: created.deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), slide_id: 'slide-1', id: 'managed' };
    for (const invalid of [{ ...input, id: 'x'.repeat(41) }, { ...input, path: '/parts/0' }, { ...input, document: {} }]) {
      assert.equal(tool.config.inputSchema.safeParse(invalid).success, false);
    }
    fixture.onRequest = async request => ({ document: { ...request.document, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] } });
    const detached = await call('detach_part', input);
    assert.equal(calls.at(-1).request.op, 'detach_part');
    assert.equal(calls.at(-1).request.slide_id, input.slide_id);
    assert.equal(calls.at(-1).request.id, input.id);
    assert.equal(detached.revision, 1);
    assert.equal(detached.metadata_detached, true);
    assert.equal(detached.native_figures_retained, true);
  });
});

test('MCP answers of all kinds of edits carry what the core said about the edit', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic notices' });
    const warnings = [{ code: 'MANAGED_PART_STALE', page_index: 0, element_id: 'part', scope: 'slide', message: 'Synthetic stale part' }];
    const removed = [{ slide_id: 'slide-1', requested: ['shape'], cascaded: [] }];
    const dropped = [{ slide_id: 'slide-1', part_id: 'part', element_id: 'child', kind: 'accessibility', reason: 'Synthetic reason' }];
    const said = { render_warnings: warnings, diagnostics: { status: 'complete', findings: [] }, removed, dropped_review: dropped };
    fixture.onRequest = async request => ({ document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, ...said });
    const graph = { version: 1, title: '', show_title: false, columns: 2, nodes: [{ id: 'source', label: 'Source' }, { id: 'target', label: 'Target' }], edges: [{ id: 'flow', source: 'source', target: 'target' }] };
    let revision = 0;
    for (const [tool, input] of [
      ['apply_operations', { expected_hash: 'a'.repeat(64), operations: [{ op: 'compose_slide', slide_id: 'slide-1', id: 'c', spec: { title: 'Synthetic flow', blocks: [{ kind: 'graph', input: graph }] } }] }],
      ['apply_text_assist', { slide_id: 'slide-1', id: 'text', expected_text: 'Before', candidate: { text: 'After', source_sha256: 'c'.repeat(64) } }],
      ['apply_transaction', { operations: [{ op: 'replace', path: '/deck/title', value: 'Other' }] }],
      ['edit_elements', { slide_id: 'slide-1', operations: [{ op: 'remove', id: 'shape' }] }],
      ['apply_operations', { expected_hash: 'b'.repeat(64), operations: [{ op: 'update_notes', slide_id: 'slide-1', notes: 'Synthetic notes' }] }],
    ]) {
      const answer = await call(tool, { deck_id, expected_revision: revision++, ...input });
      const at = { revision, hash: 'b'.repeat(64), status: 'complete' };
      assert.deepEqual([answer.revision, answer.hash], [revision, at.hash], tool);
      assert.deepEqual([answer.renderWarnings, answer.graphDiagnostics, answer.removedElements, answer.droppedReview], [{ ...at, warnings }, { ...at, findings: [] }, { ...at, removed }, { ...at, dropped }], tool);
    }
    delete said.render_warnings; delete said.diagnostics; delete said.removed; delete said.dropped_review;
    assert.deepEqual(Object.keys(await edit(call, 'update_notes', { deck_id, expected_revision: revision, slide_id: 'slide-1', notes: 'Other notes' })), ['deck_id', 'revision', 'hash', 'can_undo']);
  });
});

test('issue16 MCP returns creation effect warnings outside graph diagnostics', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic effects' });
    const warning = { code: 'EFFECT_APPROXIMATION', page_index: 0, element_id: 'soft-0', message: 'Synthetic budget warning' };
    fixture.onRequest = async request => ({ document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, render_warnings: [warning] });
    const added = await edit(call, 'add_elements', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', elements: [{ type: 'text', id: 'soft-0', x: 20, y: 20, width: 200, height: 100, text: 'Synthetic', font_size: 24, color: '000000', bold: false }] });
    assert.deepEqual(added.renderWarnings, { revision: 1, hash: 'b'.repeat(64), status: 'complete', warnings: [warning] });
    assert.equal(added.graphDiagnostics, undefined);
    const changed = await call('apply_operations', { deck_id: created.deck_id, expected_revision: 1, expected_hash: 'b'.repeat(64), operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
    assert.equal(changed.renderWarnings.revision, 2);
    const resized = await edit(call, 'set_frame', { deck_id: created.deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'soft-0', frame: { x: 20, y: 20, width: 640, height: 390 } });
    assert.equal(resized.renderWarnings.revision, 3);
  });
});

test('MCP says what a change of the page or of a font leaves in an opened file as it is', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic objects' });
    let revision = 0;
    for (const [tool, input, code] of [['resize_canvas', { width: 960, height: 540, mode: 'scale' }, 'NATIVE_OBJECT_NOT_RESIZED'], ['replace_font', { from: 'Arial', to: 'Verdana' }, 'FONT_TEXT_KEPT']]) {
      const warnings = ['Formula', '\u{1f600}'.repeat(41)].map(element_id => ({ code, page_index: 0, element_id, message: 'Synthetic object' }));
      fixture.onRequest = async request => ({ document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, render_warnings: warnings });
      const changed = await call(tool, { deck_id: created.deck_id, expected_revision: revision++, ...input });
      assert.deepEqual(changed.renderWarnings, { revision, hash: 'b'.repeat(64), status: 'complete', warnings }, tool);
    }
  });
});

test('issue36 MCP mutation warnings distinguish matching IDs in different owners', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic scoped warnings' });
    const warnings = ['layout:shared', 'slide'].map(scope => ({ code: 'FONT_FALLBACK', page_index: 0, element_id: 'same-id', scope, message: 'Synthetic fallback' }));
    fixture.onRequest = async request => ({ document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, render_warnings: warnings });
    const changed = await call('apply_operations', { deck_id: created.deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
    assert.deepEqual(changed.renderWarnings.warnings, warnings);
  });
});

test('issue58 MCP returns the cascaded removals of a batch, and of each batch its own', async () => {
  await feedbackMcpFixture(async ({ call, registrations, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic cascade' });
    const removal = { slide_id: 'slide-1', requested: ['rect'], cascaded: ['connector'] };
    fixture.onRequest = async request => ({ document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, removed: [removal] });
    const first = await edit(call, 'remove_elements', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', ids: ['rect'] });
    assert.deepEqual(first.removedElements, { revision: 1, hash: 'b'.repeat(64), status: 'complete', removed: [removal] });
    const second = await edit(call, 'remove_elements', { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', ids: ['rect'] });
    assert.equal(second.removedElements.revision, 2);
    assert.deepEqual(second.removedElements.removed, [removal]);
    fixture.onRequest = async request => ({ document: { ...request.document, revision: request.document.revision + 1, hash: 'c'.repeat(64) }, receipt: { inverse: [] } });
    const untouched = await call('apply_operations', { deck_id: created.deck_id, expected_revision: 2, expected_hash: 'b'.repeat(64), operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
    assert.equal(untouched.removedElements, undefined);
    assert.match(registrations.get('apply_operations').config.description, /removedElements/);
    assert.match(JSON.stringify(await call('get_tool_schema', { name: 'apply_operations', only: ['remove_elements'] })), /children of a removed group.*connectors attached.*removedElements/);
  });
});

test('issue18 MCP exposes bounded template inspection and selection', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations, fixture }) => {
    const schema = registrations.get('open_presentation').config.inputSchema;
    const { asset_id } = await register(call, { base64: 'UEs=', kind: 'potx' });
    const selection = { include_sample_slides: false, layout_ids: ['ppt/slideLayouts/slideLayout1.xml'], strip_sections: true, source_sha256: 'c'.repeat(64) };
    assert.equal(schema.safeParse({ asset_id, template: selection }).success, true);
    for (const template of [{ unknown: true }, { layout_ids: Array(33).fill('layout') }, { master_names: Array(9).fill('Master') }, { source_sha256: 'not-a-hash' }, { include_sample_slides: 'false' }]) {
      assert.equal(schema.safeParse({ asset_id, template }).success, false);
    }
    fixture.onRequest = async request => {
      if (request.op === 'inspect_template') return { source_sha256: 'c'.repeat(64), layouts: [{ id: selection.layout_ids[0], name: 'Blank', master_id: 'master' }], masters: [{ id: 'master', name: 'Master' }] };
      if (request.op === 'design_tokens') return { theme_fonts: [] };
      assert.equal(request.op, 'import_template');
      return { warnings: [], document: { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: 'Selected template', width: 1280, height: 720, slides: [{ id: 'slide-1', title: '', background: 'FFFFFF', elements: [], notes: '' }] } } };
    };
    const inspected = await call('inspect_file', { asset_id, include: ['template'], capacity_profile: 'standard' });
    assert.equal(inspected.template.source_sha256, selection.source_sha256);
    assert.equal(calls.at(-1).request.capacity_profile, 'standard');
    await call('open_presentation', { asset_id, template: selection });
    assert.deepEqual(calls.filter(entry => entry.request.op === 'import_template').at(-1).request.options, selection);
  });
});

test('issue27 MCP returns template layout mappings without full-document payloads', async () => {
  await feedbackMcpFixture(async ({ call, calls, fixture }) => {
    fixture.onRequest = async request => {
      if (request.op === 'design_tokens') return { theme_fonts: [] };
      if (request.op === 'inspect_template') return {};
      assert.equal(request.op, 'import_template');
      return { warnings: [], document: { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [],
        deck: { version: 1, title: 'Synthetic template', width: 1280, height: 720,
          design: { masters: [{ id: 'master', name: 'Brand', elements: [{ base64: 'PRIVATE_MASTER_BYTES' }] }],
            layouts: [{ source_id: 'ppt/slideLayouts/slideLayout2.xml', id: 'title-content', name: 'Title and content', master_id: 'master', elements: [{ base64: 'PRIVATE_LAYOUT_BYTES' }] }] },
          slides: [{ id: 'slide-1', title: '', background: 'FFFFFF', elements: [], notes: 'PRIVATE_NOTES' }] } } };
    };
    const imported = await openFile(call, 'UEs=', { kind: 'potx' });
    assert.deepEqual(imported.masters, [{ id: 'master', name: 'Brand' }]);
    assert.deepEqual(imported.layouts, [{ source_id: 'ppt/slideLayouts/slideLayout2.xml', id: 'title-content', name: 'Title and content', master_id: 'master' }]);
    const count = calls.length;
    const summary = await call('get_deck_summary', { deck_id: imported.deck_id });
    assert.deepEqual(summary.layouts, imported.layouts);
    assert.deepEqual(summary.masters, imported.masters);
    assert.equal(calls.length, count);
    assert.doesNotMatch(JSON.stringify({ imported, summary }), /PRIVATE_|base64/);
  });
});

test('issue78 and issue79 a template that is opened reports theme fonts and template effects without failing when the report is unavailable', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations, fixture }) => {
    const created = id => ({ version: 1, id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: 'Template', width: 1280, height: 720, slides: [{ id: 'slide-1', title: '', background: 'FFFFFF', elements: [], notes: '' }] } });
    const fonts = [{ theme: 'Brand', slots: { minor: { east_asian: { state: 'empty', font: 'Yu Gothic', installed: true } } } }];
    const effects = { masters: 1, layouts: 2, removed: { transitions: 1, animations: 0 } };
    let [reportable, warnings] = [true, []];
    fixture.onRequest = async request => {
      if (request.op === 'import_template') return { document: created(request.id), warnings };
      if (request.op === 'design_tokens') return { theme_fonts: fonts };
      assert.equal(request.op, 'inspect_template');
      if (!reportable) throw new Error('inspection failed');
      return { import: effects };
    };
    const template = { strip_transitions: true, strip_animations: false };
    const imported = await openFile(call, 'UEs=', { kind: 'potx', template });
    assert.deepEqual(imported.theme_fonts, fonts);
    assert.deepEqual(imported.template_effects, effects);
    assert.equal('warnings' in imported, false);
    // The same selection and stripping run again on the original bytes, so the report matches what was imported.
    const inspection = calls.filter(entry => entry.request.op === 'inspect_template').at(-1).request;
    assert.deepEqual({ kind: inspection.kind, options: inspection.options }, { kind: 'potx', options: template });
    reportable = false;
    const unavailable = await openFile(call, 'UEs=', { kind: 'potx' });
    assert.match(unavailable.template_effects.unavailable, /inspection failed/);
    assert.deepEqual(unavailable.theme_fonts, fonts);
    // A THMX theme has no slide master transitions to report. What the file has otherwise than the deck shows it is told.
    warnings = ['THEME_COLORS_APPROXIMATED: synthetic'];
    const theme = await openFile(call, 'UEs=', { kind: 'thmx' });
    assert.equal('template_effects' in theme, false);
    assert.deepEqual(theme.warnings, warnings);
    const { asset_id } = await register(call, { base64: 'UEs=', kind: 'potx' });
    assert.equal(registrations.get('open_presentation').config.inputSchema.safeParse({ asset_id, template: { strip_transitions: 'yes' } }).success, false);
    assert.equal(registrations.get('inspect_file').config.inputSchema.safeParse({ asset_id, template: { strip_animations: true } }).success, true);
  });
});

test('issue78 MCP theme schema accepts the unset markers get_document returns and nothing else', async () => {
  await feedbackMcpFixture(async ({ registrations }) => {
    for (const name of ['apply_theme', 'set_master_theme']) {
      const schema = registrations.get(name).config.inputSchema;
      const base = { deck_id: '11111111-1111-4111-8111-111111111111', expected_revision: 0, ...(name === 'set_master_theme' ? { master_id: 'master-1' } : {}) };
      const theme = unset => ({ name: 'Template', colors: {}, fonts: { major: 'A', minor: 'B', east_asian: 'Yu Gothic', complex_script: 'Arial', ...(unset ? { unset } : {}) } });
      assert.equal(schema.safeParse({ ...base, theme: theme() }).success, true, name);
      // An edit marks a slot it named as written, and get_document returns that marker.
      for (const state of ['empty', 'absent', 'written']) assert.equal(schema.safeParse({ ...base, theme: theme({ minor: { east_asian: state } }) }).success, true, `${name} ${state}`);
      assert.equal(schema.safeParse({ ...base, theme: theme({ minor: { script_fonts: { Jpan: 'Yu Gothic' } } }) }).success, true, name);
      assert.equal(schema.safeParse({ ...base, theme: theme({ minor: { east_asian: 'specified' } }) }).success, false, name);
      assert.equal(schema.safeParse({ ...base, theme: theme({ middle: {} }) }).success, false, name);
      assert.equal(schema.safeParse({ ...base, theme: theme({ minor: { east_asian: 'empty', other: 'empty' } }) }).success, false, name);
    }
  });
});

test('issue28 MCP rejects misplaced page indices with actionable nesting guidance', async () => {
  await feedbackMcpFixture(async ({ registrations, fixture, calls }) => {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
    const client = new Client({ name: 'page-indices-guidance', version: '1.0.0' });
    try {
      await McpServer.prototype.connect.call(fixture.instance, serverTransport);
      await client.connect(clientTransport);
      for (const name of ['preview_presentation', 'preflight_presentation', 'finalize_presentation']) {
        const tool = registrations.get(name);
        const input = { deck_id: '11111111-1111-4111-8111-111111111111', ...(name === 'finalize_presentation' ? { expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'synthetic' } : {}) };
        const invalid = tool.config.inputSchema.safeParse({ ...input, page_indices: [0] });
        assert.equal(invalid.success, false);
        assert.match(invalid.error.message, /options\.page_indices/);
        assert.match(tool.config.description, /options\.page_indices/);
        assert.equal(tool.config.inputSchema.safeParse({ ...input, options: { page_indices: [0] } }).success, true);
        assert.equal(tool.config.inputSchema.safeParse({ ...input, unknown: true }).success, false);
        const response = await client.callTool({ name, arguments: { ...input, page_indices: [0] } });
        assert.equal(response.isError, true);
        assert.match(response.content[0].text, /options\.page_indices/);
      }
      assert.equal(calls.length, 0);
    } finally { await client.close(); }
  });
});

test('a value that fits no form of a union is told what is wrong with the form of its kind, or the kinds', async () => {
  await feedbackMcpFixture(async ({ registrations }) => {
    const told = block => editSchema(registrations, 'compose_slide').safeParse({ deck_id: randomUUID(), expected_revision: 0, slide_id: 's1', id: 'page', spec: { title: 'Page', pattern: { id: 'focus/full' }, slots: { primary: block } } }).error?.issues.map(({ path, message }) => [path.at(-1), message]);
    assert.equal(told({ kind: 'label', text: 'Words' }), undefined);
    assert.deepEqual(told({ kind: 'label', text: 5 }), [['primary', 'Invalid input: expected string, received number at text']]);
    assert.deepEqual(told({ kind: 'table' }), [['primary', 'Invalid input: expected array, received undefined at rows']]);
    const [[, kinds]] = told({ kind: 'gallery', images: [] });
    assert.match(kinds, /^Invalid option: expected one of "cards"\|.*"table"\|"chart" at kind$/);
  });
});

test('issue29 MCP exposes non-destructive partial surface and effects operations', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call }) => {
    const created = await call('create_presentation', { title: 'Synthetic appearance' });
    const input = { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', ids: ['rich'] };
    const surface = { fill: '225566', opacity: null, gradient: null };
    await edit(call, 'set_surface', { ...input, surface });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'set_surface', slide_id: 'slide-1', ids: ['rich'], surface }]);
    await edit(call, 'set_effects', { ...input, expected_revision: 1, effects: { glow: null } });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'set_effects', slide_id: 'slide-1', ids: ['rich'], effects: { glow: null } }]);
    for (const surface of [{}, { fill: null }, { stroke: null }, { opacity: -1 }, { unknown: true }]) {
      assert.equal(editSchema(registrations, 'set_surface').safeParse({ ...input, surface }).success, false);
    }
    for (const effects of [{}, { soft_edge: 101 }, { unknown: true }]) {
      assert.equal(editSchema(registrations, 'set_effects').safeParse({ ...input, effects }).success, false);
    }
    assert.match(registrations.get('apply_format').config.description, /kind:"filled"/);
    const table = registrations.get('edit_table').config.inputSchema;
    for (const op of ['update_format', 'replace_format']) {
      assert.equal(table.safeParse({ deck_id: created.deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'table', operations: [{ op, format: {} }] }).success, true);
    }
  });
});

test('issue29 MCP surfaces accepted mixed-run format painter warnings', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic mixed text' });
    fixture.onRequest = async request => {
      assert.equal(request.op, 'apply_format');
      return { document: { ...request.document, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] },
        render_warnings: [{ code: 'FORMAT_PAINTER_RUNS_UNIFIED', page_index: 0, element_id: 'rich', message: 'Use kind:"filled" for appearance-only edits.' }] };
    };
    const result = await call('apply_format', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', ids: ['rich'],
      style: { run: { bold: true }, paragraph: { runs: [] }, vertical: 'top' } });
    assert.equal(result.renderWarnings.status, 'complete');
    assert.equal(result.renderWarnings.revision, 1);
    assert.equal(result.renderWarnings.warnings[0].code, 'FORMAT_PAINTER_RUNS_UNIFIED');
  });
});

test('reference MCP registers guarded publication with default-deny entries', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const tool = registrations.get('set_references');
    assert.ok(tool);
    assert.equal(tool.config.annotations.readOnlyHint, false);
    const input = { deck_id: randomUUID(), expected_revision: 0, expected_hash: 'a'.repeat(64), options: { placement: 'auto', entries: [{ id: 'learn', name: 'Microsoft Learn', url: 'https://learn.microsoft.com/azure/', slide_ids: ['slide-1'] }] } };
    const parsed = tool.config.inputSchema.parse(input);
    assert.notEqual(parsed.options.entries[0].publish, true);
    for (const placement of ['auto', 'footnotes', 'appendix', 'appendix_only']) assert.equal(tool.config.inputSchema.safeParse({ ...input, options: { ...input.options, placement } }).success, true, placement);
    assert.match(tool.config.description, /appendix_only/);
    assert.match(tool.config.description, /page numbers/i);
    assert.match(tool.config.description, /bottom quarter/i);
    assert.equal(tool.config.inputSchema.safeParse({ ...input, options: { ...input.options, unknown: true } }).success, false);
    assert.equal(tool.config.inputSchema.safeParse({ ...input, options: { ...input.options, placement: 'automatic_appendix_only' } }).success, false);
    assert.equal(tool.config.inputSchema.safeParse({ ...input, options: { ...input.options, entries: [{ ...input.options.entries[0], caption: 'Private title' }] } }).success, false);
    input.options.placement = 'appendix_only';
    input.deck_id = (await call('create_presentation', { title: 'Synthetic reference test' })).deck_id;
    fixture.onRequest = async request => ({ document: { ...request.document, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, publication: { supplied: 1, published: 0, excluded: 1 } });
    const result = await call('set_references', input);
    assert.equal(calls.at(-1).request.op, 'set_references');
    assert.equal(calls.at(-1).request.expected_hash, input.expected_hash);
    assert.deepEqual(calls.at(-1).request.options, input.options);
    assert.equal(calls.length, 2);
    assert.equal(result.revision, 1);
    assert.deepEqual(result.publication, { supplied: 1, published: 0, excluded: 1 });
    assert.doesNotMatch(JSON.stringify(result), /learn\.microsoft/);
  }, []);
});

test('layout_graph MCP uses strict coordinate-free input and one pure core request', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call, fixture }) => {
    const tool = registrations.get('layout_graph');
    assert.ok(tool, 'Missing layout_graph tool');
    assert.equal(tool.config.annotations.readOnlyHint, true);
    assert.equal(tool.config.annotations.openWorldHint, false);
    assert.match(tool.config.description, /follows the arrows.*columns.*only for a plain grid/);
    assert.match(tool.config.description, /add_graph/);
    const input = { version: 1, title: 'Synthetic grid', columns: 2, nodes: [{ id: 'first', label: 'First', width: 200, height: 96, fill: '@accent2', detail: 'Detail', text_align: 'left', heading_bold: false }, { id: 'second', label: 'Second' }], edges: [{ id: 'link', source: 'first', target: 'second', label: 'Relationship', route: 'elbow', dashed: true }] };
    const schema = tool.config.inputSchema;
    assert.deepEqual(schema.parse({ input }), { input });
    const { columns, ...flow } = input;
    const arranged = { ...flow, direction: 'down', nodes: [{ ...input.nodes[0], group: 'inner' }, input.nodes[1]], groups: [{ id: 'outer', label: 'Outer' }, { id: 'inner', label: 'Inner', parent: 'outer', fill: '@lt2', padding: 12 }] };
    assert.deepEqual(schema.parse({ input: arranged }), { input: arranged });
    for (const change of [
      { columns: 0 }, { columns: 9 }, { columns: 1.5 }, { columns: null }, { direction: 'left' }, { direction: null },
      { version: 2 }, { groups: null }, { groups: [{ id: 'zone', label: 'Zone', x: 0, y: 0, width: 200, height: 200 }] }, { groups: Array(17).fill({ id: 'zone', label: 'Zone' }) }, { arranged: true }, { layout: 'hierarchical' },
      { nodes: [] }, { nodes: Array(49).fill(input.nodes[0]) }, { edges: Array(65).fill(input.edges[0]) },
      ...['x', 'y', 'group', 'parent', 'children', 'unknown'].map(field => ({ nodes: [{ ...input.nodes[0], [field]: 0 }] })),
      { nodes: [{ id: 'bad/id', label: 'Invalid' }] }, { nodes: [{ id: 'node', label: 'x'.repeat(161) }] },
      { nodes: [{ id: 'node', label: 'Invalid', width: 63 }] }, { nodes: [{ id: 'node', label: 'Invalid', height: 39 }] },
      { edges: [{ ...input.edges[0], unknown: true }] },
    ]) assert.equal(schema.safeParse({ input: { ...input, ...change } }).success, false, JSON.stringify(change).slice(0, 100));
    assert.equal(schema.safeParse({ input, unknown: true }).success, false);
    const minimal = { version: 1, title: 'Defaults', nodes: [{ id: 'only', label: 'Only' }] };
    assert.equal(schema.safeParse({ input: minimal }).success, true);
    assert.equal(registrations.get('create_graph').config.inputSchema.safeParse({ id: 'graph', spec: minimal }).success, false);
    const canonical = { version: 1, title: input.title, nodes: input.nodes.map((node, index) => ({ ...node, x: 180 + index * 576, y: 220 })), edges: input.edges, groups: [] };
    fixture.onRequest = async request => { assert.deepEqual(request, { op: 'layout_graph', input }); return canonical; };
    const controller = new AbortController();
    assert.deepEqual(await call('layout_graph', { input }, controller.signal), canonical);
    assert.equal(calls.length, 1);
    assert.equal(calls[0].signal, controller.signal);
    assert.equal((await call('get_deck_summary')).decks.length, 0);
  });
});

test('layout_graph MCP transport discovers an advanced strict schema and forwards canonical output', async () => {
  await feedbackMcpFixture(async ({ fixture, calls }) => {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
    const client = new Client({ name: 'layout-graph-regression', version: '1.0.0' });
    try {
      await McpServer.prototype.connect.call(fixture.instance, serverTransport);
      await client.connect(clientTransport);
      const invoke = (name, input) => client.callTool({ name, arguments: input });
      assert.equal((await client.listTools()).tools.some(tool => tool.name === 'layout_graph'), false);
      const discovered = JSON.parse((await invoke('discover_tools', { query: 'layout_graph' })).content[0].text);
      assert.deepEqual(discovered.tools.map(tool => [tool.name, tool.loaded, tool.read_only]), [['layout_graph', false, true]]);
      const detailed = JSON.parse((await invoke('get_tool_schema', { name: 'layout_graph' })).content[0].text);
      const listed = (await client.listTools()).tools.find(tool => tool.name === 'layout_graph');
      assert.deepEqual(listed.inputSchema, detailed.inputSchema);
      const root = detailed.inputSchema;
      const inputSchema = resolveSchemaRef(root, root.properties.input);
      const nodeSchema = resolveSchemaRef(root, resolveSchemaRef(root, inputSchema.properties.nodes).items);
      assert.equal(root.additionalProperties, false);
      assert.equal(inputSchema.additionalProperties, false);
      assert.equal(nodeSchema.additionalProperties, false);
      assert.deepEqual(nodeSchema.required, ['id', 'label']);
      for (const field of ['x', 'y']) assert.equal(Object.hasOwn(nodeSchema.properties, field), false);
      const groups = resolveSchemaRef(root, inputSchema.properties.groups);
      assert.equal(groups.maxItems, 16);
      assert.deepEqual(resolveSchemaRef(root, groups.items).required, ['id', 'label']);
      assert.deepEqual(resolveSchemaRef(root, inputSchema.properties.direction).enum, ['right', 'down']);
      assert.equal(resolveSchemaRef(root, inputSchema.properties.nodes).maxItems, 48);
      assert.equal(resolveSchemaRef(root, inputSchema.properties.edges).maxItems, 64);
      assert.equal(resolveSchemaRef(root, inputSchema.properties.columns).maximum, 8);
      const input = { version: 1, title: 'Transport grid', nodes: [{ id: 'only', label: 'Only' }] };
      for (const argumentsValue of [{ input, extra: true }, { input: { ...input, groups: [{ id: 'zone', label: 'Zone', x: 0 }] } }, { input: { ...input, nodes: [{ ...input.nodes[0], x: 0 }] } }, { input: { ...input, columns: 9 } }]) {
        const response = await invoke('layout_graph', argumentsValue);
        assert.equal(response.isError, true);
      }
      assert.equal(calls.length, 0);
      const canonical = { version: 1, title: input.title, subtitle: '', nodes: [{ ...input.nodes[0], x: 488, y: 260, width: 176, height: 80 }], edges: [], groups: [] };
      fixture.onRequest = async request => { assert.deepEqual(request, { op: 'layout_graph', input }); return canonical; };
      const response = await invoke('layout_graph', { input });
      assert.equal(response.isError, undefined);
      assert.deepEqual(JSON.parse(response.content[0].text), canonical);
      assert.equal(response._meta.aislide_timing.core_calls, 1);
      assert.equal(calls.length, 1);
      fixture.onRequest = async () => { throw new Error('grid does not fit existing node sizes'); };
      const failed = await invoke('layout_graph', { input });
      assert.equal(failed.isError, true);
      assert.match(failed.content[0].text, /grid does not fit existing node sizes/);
      assert.equal(calls.length, 2);
      assert.deepEqual(JSON.parse((await invoke('get_deck_summary', {})).content[0].text).decks, []);
    } finally { await client.close(); }
  }, []);
});

test('comparison panels MCP keeps strict paired rows and expands reusable image handles', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-comparison-panels-'));
  try {
    await writeFile(join(directory, 'indicator.png'), 'Synthetic raster fixture');
    await feedbackMcpFixture(async ({ call, calls, registrations }) => {
      const asset = await register(call, { path: 'indicator.png' });
      const created = await call('create_presentation', { title: 'Synthetic comparison' });
      const spec = { version: 1, preset: 'contrast/panels', title: '', data: { kind: 'comparison_panels', transition: false, panels: [{ label: 'Before', items: [{ text: 'Separate signals', icon: { asset_id: asset.asset_id } }] }, { label: 'After', items: [{ text: 'Shared signals', icon: { asset_id: asset.asset_id } }] }] } };
      const input = { deck_id: created.deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations: [{ op: 'add_part', slide_id: 'slide-1', id: 'comparison', spec }] };
      await call('apply_operations', input);
      const operation = calls.at(-1).request.operations[0];
      assert.equal(operation.spec.data.panels[0].items[0].icon.mime_type, 'image/png');
      assert.equal(operation.spec.data.panels[0].items[0].icon.base64, Buffer.from('Synthetic raster fixture').toString('base64'));
      assert.equal(operation.spec.data.panels[0].items[0].icon.asset_id, undefined);
      const schema = editSchema(registrations, 'add_part');
      const individual = { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'comparison', spec };
      for (const panels of [spec.data.panels.slice(0, 1), [...spec.data.panels, spec.data.panels[0]], [{ ...spec.data.panels[0], items: [] }, spec.data.panels[1]], [{ ...spec.data.panels[0], items: [...spec.data.panels[0].items, ...spec.data.panels[0].items] }, spec.data.panels[1]], [{ ...spec.data.panels[0], body_size: 8 }, spec.data.panels[1]], [{ ...spec.data.panels[0], invented: true }, spec.data.panels[1]]]) assert.equal(schema.safeParse({ ...individual, spec: { ...spec, data: { ...spec.data, panels } } }).success, false);
    }, ['--tool-profile', 'full', '--asset-dir', directory]);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('briefing parts MCP keeps strict data, finds Lucide icons and draws the handle of an SVG', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations, fixture }) => {
    const found = await call('find_icons', { library: 'lucide', query: 'shield check' });
    assert.deepEqual(found.libraries.map(({ id, license }) => [id, license]), [['lucide', 'ISC']]);
    assert.ok(found.icons.some(icon => icon.name === 'ShieldCheck'));
    const security = await call('find_icons', { library: 'lucide', category: 'security', limit: 5 });
    assert.ok(security.icons.length > 0 && security.icons.length <= 5 && security.icons.every(icon => icon.categories.includes('security')));
    assert.ok((await call('find_icons', { library: 'lucide' })).categories.lucide.includes('security'));
    for (const [query, expected] of [['list-checks', 'ListChecks'], ['list_checks', 'ListChecks'], ['ListChecks', 'ListChecks'], ['message-square', 'MessageSquare'], ['lock', 'Lock'], ['eye', 'Eye'], ['table', 'Table']]) {
      const result = await call('find_icons', { library: 'lucide', query, limit: 1 });
      assert.equal(result.icons[0]?.name, expected, query);
    }
    assert.ok(!(await call('find_icons', { library: 'lucide', query: 'eye', limit: 50 })).icons.some(icon => icon.name === 'BadgeJapaneseYen'));
    assert.equal(calls.length, 0);
    fixture.onRequest = async request => {
      if (request.op === 'create_asset') return { svg: request.base64, width: 640, height: 320.4 };
      if (request.op !== 'create_graph_icon') return fixture.answer(request);
      assert.equal(request.mime_type, 'image/svg+xml');
      const svg = Buffer.from(request.base64, 'base64').toString();
      return { base64: Buffer.from(`synthetic-png:${createHash('sha256').update(svg).digest('hex')}`).toString('base64'), mime_type: 'image/png', alt: request.alt };
    };
    const drawing = '<svg xmlns="http://www.w3.org/2000/svg" width="4" height="2"><rect width="4" height="2"/></svg>';
    const vector = await register(call, { base64: Buffer.from(drawing).toString('base64'), kind: 'svg' });
    assert.deepEqual([vector.format, vector.width, vector.height, vector.raster_cost], ['svg', 640, 320, undefined]);
    // The core makes an SVG of a metafile, and the deck keeps that one.
    const metafile = await register(call, { base64: Buffer.from(drawing).toString('base64'), kind: 'emf' });
    assert.deepEqual([metafile.asset_id, metafile.format, metafile.source_mime_type], [vector.asset_id, 'svg', 'image/emf']);
    const created = await call('create_presentation', { title: 'Synthetic briefing' });
    const icon = { asset_id: vector.asset_id, alt: 'Own drawing' };
    const spec = { version: 1, preset: 'list-horizontal/icon-cards', title: '', data: { kind: 'icon_cards', numbered: true, message: { text: 'Synthetic message' }, cards: [{ label: 'First', detail: 'Detail', icon }, { label: 'Second', points: ['One', 'Two'], tag: 'Tag' }] }, layout: { x: 48, y: 120, width: 1184, height: 540, show_title: false } };
    await call('apply_operations', { deck_id: created.deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations: [{ op: 'add_part', slide_id: 'slide-1', id: 'cards', spec }] });
    const forwarded = calls.at(-1).request.operations[0].spec.data.cards[0].icon;
    assert.deepEqual(forwarded, { base64: Buffer.from(`synthetic-png:${createHash('sha256').update(drawing).digest('hex')}`).toString('base64'), mime_type: 'image/png', alt: 'Own drawing' });
    fixture.onRequest = undefined;
    const schema = editSchema(registrations, 'add_part');
    const input = { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'briefing', spec };
    const valid = [
      spec,
      { ...spec, preset: 'list/icon-rows', data: { kind: 'icon_rows', boxed: true, rows: [{ label: 'A', detail: 'Detail', icon }, { label: 'B' }] } },
      { ...spec, preset: 'before-after/shift', data: { kind: 'shift_rows', from_label: 'Today', to_label: 'Next', rows: [{ from: 'A', to: 'B\nC', caption: 'c' }, { from: 'D', to: 'E', detail: 'Detail' }] } },
      { ...spec, preset: 'flow/cards', data: { kind: 'step_cards', step_label: 'PHASE', steps: [{ label: 'A', outcome: 'Result', image: icon }, { label: 'B', points: ['One'] }] } },
      { ...spec, preset: 'list/agenda', data: { kind: 'agenda', items: [{ label: 'A', meta: '10 min' }, { label: 'B', detail: 'Detail' }] } },
      { ...spec, preset: 'list-enumeration/screenshot-callouts', data: { kind: 'screenshot_callouts', image: icon, callouts: [{ x: 0.2, y: 0.4, label: 'Enable', detail: 'Detail' }, { x: 1, y: 0, label: 'Assign' }] } },
      { ...spec, preset: 'list-enumeration/screenshot-callouts', data: { kind: 'screenshot_callouts', image: icon, detail_views: true, callouts: [{ x: 0.2, y: 0.4, label: 'Enable', detail: 'Readable detail' }] } },
      { ...spec, preset: 'list-enumeration/screenshot-callouts', data: { kind: 'screenshot_callouts', image: icon, detail_views: true, callouts: [{ x: 0.2, y: 0.4, target_region: { x: 0.1, y: 0.3, width: 0.3, height: 0.2 }, label: 'Enable' }] } },
      { ...spec, preset: 'flow/open-steps', data: { kind: 'open_steps', steps: [{ label: 'A' }, { label: 'B', detail: 'Explain' }] } },
      { ...spec, preset: 'vertical-flow/rail', data: { kind: 'rail_steps', steps: [{ label: 'A' }, { label: 'B' }], accent: '@accent1' } },
      { ...spec, preset: 'flow/roadmap', data: { kind: 'roadmap', phases: [{ period: 'Now', label: 'A', points: ['One'], outcome: 'Done' }, { period: 'Later', label: 'B' }] } },
      { ...spec, preset: 'list-horizontal/icon-columns', data: { kind: 'icon_columns', items: [{ label: 'A', icon }, { label: 'B' }] } },
      { ...spec, preset: 'list-horizontal/fact-columns', data: { kind: 'fact_columns', items: [{ value: '0.04', unit: '%', label: 'A', qualifier: 'Own denominator' }, { value: 'Slow', label: 'B' }], columns: 2 } },
      { ...spec, preset: 'list-horizontal/image-columns', data: { kind: 'image_columns', items: [{ image: icon, label: 'A', caption: 'Evidence' }, { image: icon, label: 'B' }] } },
    ];
    for (const candidate of valid) assert.equal(schema.safeParse({ ...input, spec: candidate }).success, true, candidate.preset);
    const card = { label: 'Topic' };
    for (const data of [
      { ...spec.data, cards: Array(7).fill(card) }, { ...spec.data, columns: 5 }, { ...spec.data, cards: Array(5).fill(card), columns: 2 }, { ...spec.data, body_size: 30 },
      { ...spec.data, cards: [{ label: ' ' }, card] }, { ...spec.data, cards: [{ ...card, invented: true }, card] }, { ...spec.data, cards: [{ ...card, points: ['1', '2', '3', '4', '5'] }, card] },
      { ...spec.data, message: { text: 'x'.repeat(121) } }, { ...spec.data, cards: [{ label: 'A\r\nB' }, card] },
      { kind: 'agenda', items: [{ label: 'A', meta: 'two\nlines' }, { label: 'B' }] }, { kind: 'step_cards', step_label: 'X'.repeat(13), steps: [{ label: 'A' }, { label: 'B' }] },
      { kind: 'shift_rows', rows: Array(6).fill({ from: 'A', to: 'B' }) }, { kind: 'icon_rows', rows: [{ label: 'A' }] },
      { kind: 'screenshot_callouts', image: icon, callouts: [{ x: 1.2, y: 0.5, label: 'A' }] }, { kind: 'screenshot_callouts', image: icon, callouts: Array(7).fill({ x: 0.5, y: 0.5, label: 'A' }) },
      { kind: 'screenshot_callouts', callouts: [{ x: 0.5, y: 0.5, label: 'A' }] },
      { kind: 'screenshot_callouts', image: icon, detail_views: 'yes', callouts: [{ x: 0.5, y: 0.5, label: 'A' }] },
      { kind: 'screenshot_callouts', image: icon, callouts: [{ x: 0.5, y: 0.5, label: 'A', target_region: { x: 0.9, y: 0.4, width: 0.2, height: 0.2 } }] },
      { kind: 'screenshot_callouts', image: icon, callouts: [{ x: 0.5, y: 0.5, label: 'A', target_region: { x: 0.8, y: 0.4, width: 0.1, height: 0.2 } }] },
      { kind: 'open_steps', steps: [{ label: 'Only' }] },
      { kind: 'rail_steps', steps: Array(6).fill({ label: 'Too many' }) },
      { kind: 'roadmap', phases: [{ period: 'Now\nLater', label: 'A' }, { period: 'Later', label: 'B' }] },
      { kind: 'fact_columns', items: [{ value: '1\n2', label: 'A' }, { value: '3', label: 'B' }] },
      { kind: 'fact_columns', items: Array(6).fill({ value: '1', label: 'A' }), columns: 2 },
      { kind: 'image_columns', items: [{ label: 'A' }, { image: icon, label: 'B' }] },
    ]) assert.equal(schema.safeParse({ ...input, spec: { ...spec, data } }).success, false, JSON.stringify(data).slice(0, 80));
    const business = [
      ['list-horizontal/kpi-cards', { kind: 'kpi_cards', cards: [{ label: 'Revenue', value: '12.4', unit: 'B', delta: '+8%', status: 'good', comparison: 'Plan 12' }], columns: null }],
      ['horizontal-bar-graph/bullet', { kind: 'bullet_graphs', rows: [{ label: 'Margin', actual: 38, target: 40, ranges: [30, 36, 45], unit: '%', lower_is_better: false }] }],
      ['water-fall/variance', { kind: 'variance', total_label: 'Total', unit: 'M', rows: [{ label: 'A', plan: 1, actual: 2 }, { label: 'B', plan: -3, actual: -2 }] }],
      ['matrix/harvey-balls', { kind: 'harvey_matrix', columns: ['Speed', 'Cost'], rows: [{ label: 'A', levels: [0, 4] }, { label: 'B', levels: [2, 3] }], legend: ['0', '1', '2', '3', '4'] }],
      ['matrix/heatmap', { kind: 'heatmap', columns: ['Q1', 'Q2'], rows: [{ label: 'A', values: [1, 2] }, { label: 'B', values: [3, 4] }], unit: '%', midpoint: null }],
      ['matrix/raci', { kind: 'raci', roles: ['PM', 'Dev'], tasks: [{ label: 'Plan', assignments: ['A/R', 'C'] }, { label: 'Build', assignments: ['A', 'R'] }] }],
      ['matrix/risk', { kind: 'risk_matrix', risks: [{ id: 'R1', label: 'Delay', likelihood: 4, impact: 5, action: 'Mitigate' }], zone_labels: ['Critical', 'High', 'Medium', 'Low'] }],
      ['vertical-bar-graph/pareto', { kind: 'pareto', items: [{ label: 'A', value: 5 }, { label: 'B', value: 3 }, { label: 'C', value: 0 }], threshold: 0.8 }],
      ['line-graph/control-chart', { kind: 'control_chart', labels: ['1', '2', '3', '4', '5'], values: [1, 2, 1, 2, 1], upper: null }],
      ['tree/fishbone', { kind: 'fishbone', effect: 'Delay', categories: [{ label: 'People', causes: [{ text: 'Handover', focus: true }] }, { label: 'Process', causes: [{ text: 'Manual entry' }] }] }],
      ['flow/swimlane', { kind: 'swimlane', lanes: ['A', 'B'], steps: [{ id: 's1', label: 'Start', lane: 0, shape: 'event' }, { id: 's2', label: 'Do', lane: 1, column: 1 }], flows: [{ from: 's1', to: 's2', label: 'Go' }, { from: 's2', to: 's1', exception: true }] }],
      ['flow/sequence', { kind: 'sequence', participants: [{ id: 'user', label: 'User' }, { id: 'app', label: 'App' }], messages: [{ from: 'user', to: 'app', label: 'Open' }, { from: 'app', to: 'app', label: 'Check' }, { from: 'app', to: 'user', label: 'Show', reply: true }] }],
      ['flow/sankey', { kind: 'sankey', unit: 'k', nodes: [{ id: 'a', label: 'A' }, { id: 'b', label: 'B', color: '@accent2' }], links: [{ from: 'a', to: 'b', value: 3 }] }],
      ['flow/journey', { kind: 'journey', stages: ['One', 'Two'], rows: [{ label: 'Do', cells: ['a', 'b'], boxed: true }], emotions: [1, -1], emotion_notes: ['Good', 'Bad'], highlight: 1 }],
      ['correlation/c4-container', { kind: 'architecture', system: 'Shop', elements: [{ id: 'u', label: 'User', kind: 'person' }, { id: 'w', label: 'Web', kind: 'container', detail: 'UI' }], relations: [{ from: 'u', to: 'w', label: 'Uses' }] }],
    ];
    for (const [preset, data] of business) assert.equal(schema.safeParse({ ...input, spec: { ...spec, preset, data } }).success, true, preset);
    const figures = [
      ['gantt-chart/schedule', { kind: 'schedule', start: '2027-04-01', end: '2027-09-30', scale: 'month', today: '2027-06-25', tasks: [{ label: 'Plan', start: '2027-04-01', end: '2027-05-15', group: 'Prepare', status: 'done', owner: 'IT' }, { label: 'Build', start: '2027-05-17', end: '2027-08-31', status: 'active', progress: 0.4 }], milestones: [{ label: 'Approved', date: '2027-05-15', task: 'Plan' }, { label: 'Live', date: '2027-09-01' }], legend: false, words: { today: 'Now' } }],
      ['gantt-chart/schedule', { kind: 'schedule', scale: null, tasks: [{ label: 'Plan', start: '2027-04-01', end: '2027-05-15', progress: null }] }],
      ['flow/milestones', { kind: 'milestones', spacing: 'proportional', events: [{ date: '2027-01', label: 'Start' }, { date: '2027-04-15', label: 'Review', detail: 'Two\nlines', emphasis: true }] }],
      ['matrix/checks', { kind: 'checks', corner_label: 'Need', columns: [{ label: 'A' }, { label: 'B', highlight: true }], rows: [{ label: 'Sign-in', cells: ['yes', 'partial'] }, { label: 'Price', cells: ['$12', 'na'] }], legend: null, note: 'List prices', words: { partial: 'Planned' } }],
      ['matrix/quadrant', { kind: 'quadrant', x_axis: { label: 'Effort', low: 'Low', high: 'High' }, y_axis: { label: 'Benefit' }, quadrants: ['Do', 'Plan', 'Maybe', 'No'], highlight: 'top_left', items: [{ label: 'A', x: 0, y: 1, detail: 'Why', emphasis: true }] }],
      ['matrix/swot', { kind: 'swot', panels: [{ points: ['One'] }, { points: ['Two'] }, { points: ['Three'] }, { points: ['Four'], emphasis: true }], columns: ['Good', 'Bad'], rows: ['In', 'Out'] }],
      ['contrast/pros-cons', { kind: 'pros_cons', pros: ['One place'], cons: ['Training', 'Migration'], pros_label: 'For', cons_label: 'Against', verdict: 'Start small.' }],
      ['list/checklist', { kind: 'checklist', items: [{ label: 'Access', status: 'done', owner: 'IT', due: '2027-08-20' }, { label: 'Training', detail: 'One session is left.', due: 'Week 3' }], words: { owner: 'Who' } }],
      ['layer/stack', { kind: 'stack', layers: [{ label: 'Portal', items: [{ label: 'Search', emphasis: true }], icon: { name: 'globe' } }, { label: 'Data', detail: 'Shared' }], side: { label: 'Security', items: [{ label: 'Sign-in' }], position: 'left' } }],
      ['tree/org-chart', { kind: 'org_chart', nodes: [{ id: 'top', name: 'Board', role: 'Decides' }, { id: 'pmo', parent: 'top', name: 'Office', assistant: true }, { id: 'a', parent: 'top', name: 'Team A', emphasis: true }] }],
      ['list/code', { kind: 'code', code: '$ npm test\nok', language: 'Shell', caption: 'Check', style: 'terminal', line_numbers: true, highlight: [{ from: 1, to: 2 }], callouts: [{ line: 2, text: 'All tests pass.' }] }],
    ];
    for (const [preset, data] of figures) assert.equal(schema.safeParse({ ...input, spec: { ...spec, preset, data } }).success, true, `${preset} ${JSON.stringify(data).slice(0, 80)}`);
    for (const data of [
      { kind: 'schedule', tasks: [] }, { kind: 'schedule', tasks: Array(11).fill({ label: 'A', start: '2027-04-01', end: '2027-04-02' }) }, { kind: 'schedule', tasks: [{ label: 'A', start: '1 April', end: '2027-04-02' }] },
      { kind: 'schedule', tasks: [{ label: 'A', start: '2027-04-01', end: '2027-04-02', status: 'open' }] }, { kind: 'schedule', tasks: [{ label: 'A', start: '2027-04-01', end: '2027-04-02', progress: 40 }] }, { kind: 'schedule', scale: 'day', tasks: [{ label: 'A', start: '2027-04-01', end: '2027-04-02' }] },
      { kind: 'milestones', events: [{ date: 'Q1', label: 'One' }] }, { kind: 'milestones', events: [{ date: 'Q1', label: 'One\ntwo' }, { date: 'Q2', label: 'Two' }] }, { kind: 'milestones', spacing: 'even', events: [{ date: 'Q1', label: 'One' }, { date: 'Q2', label: 'Two' }] },
      { kind: 'checks', columns: [{ label: 'A' }], rows: [{ label: 'x', cells: ['yes'] }, { label: 'y', cells: ['no'] }] }, { kind: 'checks', columns: [{ label: 'A' }, { label: 'B' }], rows: [{ label: 'x', cells: [true, false] }, { label: 'y', cells: ['no', 'no'] }] },
      { kind: 'quadrant', x_axis: { label: 'X' }, y_axis: { label: 'Y' }, items: [{ label: 'A', x: 1.2, y: 0 }] }, { kind: 'quadrant', x_axis: { label: 'X' }, y_axis: { label: 'Y' }, highlight: 'left', items: [{ label: 'A', x: 1, y: 0 }] },
      { kind: 'swot', panels: Array(3).fill({ points: ['One'] }) }, { kind: 'swot', panels: Array(4).fill({ points: Array(5).fill('One') }) }, { kind: 'pros_cons', pros: [], cons: ['One'] }, { kind: 'pros_cons', pros: Array(7).fill('One'), cons: ['One'] },
      { kind: 'checklist', items: [{ label: 'A' }] }, { kind: 'checklist', items: [{ label: 'A', status: 'yes' }, { label: 'B' }] }, { kind: 'stack', layers: [{ label: 'A' }] }, { kind: 'stack', layers: [{ label: 'A', items: ['Search'] }, { label: 'B' }] },
      { kind: 'org_chart', nodes: [{ id: 'a', name: 'A' }] }, { kind: 'org_chart', nodes: [{ id: 'a a', name: 'A' }, { id: 'b', parent: 'a a', name: 'B' }] },
      { kind: 'code', code: '' }, { kind: 'code', code: 'x', style: 'dark' }, { kind: 'code', code: 'x', highlight: [{ from: 0, to: 1 }] }, { kind: 'code', code: 'x', callouts: [{ line: 19, text: 'x' }] },
    ]) assert.equal(schema.safeParse({ ...input, spec: { ...spec, data } }).success, false, JSON.stringify(data).slice(0, 120));
    for (const data of [
      { kind: 'kpi_cards', cards: [{ label: 'A', value: '1\n2' }] }, { kind: 'kpi_cards', cards: [{ label: 'A', value: '1', status: 'great' }] },
      { kind: 'bullet_graphs', rows: [{ label: 'A', actual: 1, target: 1, ranges: [0] }] }, { kind: 'bullet_graphs', rows: [{ label: 'A', actual: 1, target: 1, ranges: [1, 2, 3, 4] }] },
      { kind: 'raci', roles: ['PM', 'Dev'], tasks: [{ label: 'Plan', assignments: ['X', 'C'] }, { label: 'Build', assignments: ['A', 'R'] }] },
      { kind: 'risk_matrix', risks: [{ id: 'R100', label: 'Delay', likelihood: 4, impact: 5 }] }, { kind: 'risk_matrix', risks: [{ id: 'R1', label: 'Delay', likelihood: 6, impact: 5 }] },
      { kind: 'pareto', items: [{ label: 'A', value: -1 }, { label: 'B', value: 1 }, { label: 'C', value: 1 }] }, { kind: 'pareto', items: [{ label: 'A', value: 1 }, { label: 'B', value: 1 }, { label: 'C', value: 1 }], threshold: 1 },
      { kind: 'swimlane', lanes: ['A', 'B'], steps: [{ id: 'bad id', label: 'S', lane: 0 }, { id: 's2', label: 'T', lane: 1 }], flows: [{ from: 'bad id', to: 's2' }] },
      { kind: 'swimlane', lanes: ['A', 'B', 'C', 'D', 'E', 'F'], steps: [{ id: 's1', label: 'S', lane: 0 }, { id: 's2', label: 'T', lane: 1 }], flows: [{ from: 's1', to: 's2' }] },
      { kind: 'swimlane', lanes: ['A', 'B'], steps: [{ id: 's1', label: 'S', lane: 0, column: 7 }, { id: 's2', label: 'T', lane: 1 }], flows: [{ from: 's1', to: 's2' }] },
      { kind: 'control_chart', labels: Array.from({ length: 33 }, (_, index) => `W${index}`), values: Array.from({ length: 33 }, () => 1) },
      { kind: 'sequence', participants: [{ id: 'user', label: 'User' }], messages: [{ from: 'user', to: 'user', label: 'Open' }] },
      { kind: 'sequence', participants: [{ id: 'user', label: 'User' }, { id: 'app', label: 'App' }], messages: [] },
      { kind: 'sequence', participants: [{ id: 'user', label: 'User' }, { id: 'app', label: 'App' }], messages: Array(13).fill({ from: 'user', to: 'app', label: 'Open' }) },
      { kind: 'sequence', participants: [{ id: 'end user', label: 'User' }, { id: 'app', label: 'App' }], messages: [{ from: 'end user', to: 'app', label: 'Open' }] },
      { kind: 'sequence', participants: [{ id: 'user', label: 'User' }, { id: 'app', label: 'App' }], messages: [{ from: 'user', to: 'app', label: 'Open\nthe app' }] },
      { kind: 'sequence', participants: [{ id: 'user', label: 'User' }, { id: 'app', label: 'App' }], messages: [{ from: 'user', to: 'app', label: 'Open', async: true }] },
      { kind: 'sankey', nodes: [{ id: 'a', label: 'A' }, { id: 'b', label: 'B' }], links: [{ from: 'a', to: 'b', value: 0 }] },
      { kind: 'journey', stages: ['One', 'Two'], rows: [{ label: 'Do', cells: ['a', 'b'] }], emotions: [3, 0] },
      { kind: 'architecture', system: 'Shop', elements: [{ id: 'u', label: 'User', kind: 'robot' }, { id: 'w', label: 'Web', kind: 'container' }], relations: [{ from: 'u', to: 'w' }] },
      { kind: 'heatmap', columns: ['Q1', 'Q2'], rows: [{ label: 'A', values: [1, 2], extra: 1 }, { label: 'B', values: [3, 4] }] },
    ]) assert.equal(schema.safeParse({ ...input, spec: { ...spec, data } }).success, false, JSON.stringify(data).slice(0, 80));
  });
});

test('semantic authoring MCP forwards composition and single-source text with strict schemas', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations }) => {
    const created = await call('create_presentation', { title: 'Synthetic semantic input' });
    const spec = { title: 'Synthetic', footer: 'Example', blocks: [{ kind: 'cards', items: [{ label: 'First', detail: 'Detail' }, { label: 'Second' }] }] };
    await edit(call, 'compose_slide', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'content', spec });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'compose_slide', slide_id: 'slide-1', id: 'content', spec }]);
    const paragraphs = [{ runs: [{ text: 'Single source', style: { bold: true, alternative_language: 'ja-JP' } }] }];
    await edit(call, 'set_rich_text', { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'content-b0-c0', paragraphs });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'set_rich_text', slide_id: 'slide-1', id: 'content-b0-c0', paragraphs }]);
    const schema = editSchema(registrations, 'compose_slide');
    const input = { deck_id: created.deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'content', spec };
    for (const invalid of [{ ...spec, unknown: true }, { ...spec, blocks: [] }, { ...spec, style: { padding: 0 } }, { ...spec, blocks: [{ kind: 'cards', items: [{ label: 'First' }], x: 10 }] }]) assert.equal(schema.safeParse({ ...input, spec: invalid }).success, false);
    assert.equal(editSchema(registrations, 'set_rich_text').safeParse({ deck_id: created.deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'text', text: 'Duplicate source', paragraphs }).success, false);
    for (const language of ['', 'ja_JP', 'a'.repeat(65)]) {
      assert.equal(editSchema(registrations, 'set_rich_text').safeParse({ deck_id: created.deck_id, expected_revision: 2, slide_id: 'slide-1', id: 'text', paragraphs: [{ runs: [{ text: 'Invalid', style: { alternative_language: language } }] }] }).success, false);
    }
  });
});

test('semantic authoring MCP forwards pattern compositions, design tokens and preset report options', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic patterns', setup: { design_preset: 'trust' } });
    const spec = { title: '\u4e09\u3064\u306e\u67f1', footer: 'Synthetic', pattern: { id: 'columns/3' }, slots: {
      'column-1': { kind: 'cards', items: [{ label: 'Clarity', detail: 'One message' }] },
      'column-2': { kind: 'metric', value: '42%', label: 'Synthetic share' },
      'column-3': { kind: 'text', paragraphs: [{ runs: [{ text: '\u5408\u6210\u30c7\u30fc\u30bf' }] }] },
    } };
    await edit(call, 'compose_slide', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'pattern', spec });
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'compose_slide', slide_id: 'slide-1', id: 'pattern', spec }]);
    const schema = editSchema(registrations, 'compose_slide');
    const input = { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'pattern', spec };
    for (const valid of [
      { title: 'Quote', pattern: { id: 'text/quote' }, slots: { quote: { kind: 'quote', text: 'Synthetic words.', attribution: 'Synthetic source' } } },
      { title: 'Flow', pattern: { id: 'sequence/steps-h', count: 2, message_band: true }, slots: { 'step-1': { kind: 'cards', items: [{ label: 'A' }] }, 'step-2': { kind: 'cards', items: [{ label: 'B' }] }, message: { kind: 'label', text: 'Synthetic' } } },
      { title: 'Data', pattern: { id: 'compare/table-full' }, slots: { table: { kind: 'table', rows: [['A', 'B'], ['1', '2']] }, decision: { kind: 'callout', text: 'Synthetic' } } },
      { title: 'Emphasis', pattern: { id: 'compare/table-full' }, slots: { table: { kind: 'table', rows: [['A', 'B'], ['1', '2']] }, decision: { kind: 'emphasis', paragraphs: [{ runs: [{ text: 'Keep the condition visible.' }] }], emphasis: { strength: 'strong', relationship: 'conditional' } } } },
      { title: 'Chart', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'chart', chart: { kind: 'column', categories: ['A'], series: [{ name: 'Synthetic', values: [1], color: '@accent1' }] } } } },
      { title: 'Chart with its look', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'chart', chart: { kind: 'bar', categories: ['A', 'B'], series: [{ name: 'Synthetic', values: [1, 2] }], options: { style: { highlight: [1] } } } } } },
      { title: 'Lead', pattern: { id: 'focus/full', lead: true }, slots: { primary: { kind: 'table', rows: [['A', 'B'], ['1', '2']] }, 'lead-message': { kind: 'emphasis', paragraphs: [{ runs: [{ text: 'Read this first.' }] }], emphasis: { style: 'rule' } } } },
      { title: 'Closing', pattern: { id: 'focus/full', message_band: true }, slots: { primary: { kind: 'table', rows: [['A', 'B'], ['1', '2']] }, message: { kind: 'emphasis', paragraphs: [{ runs: [{ text: 'Decide the owner.' }] }], emphasis: { style: 'solid' } } } },
      { title: 'Folded', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec: { version: 1, preset: 'list/icon-rows', title: '', data: { kind: 'icon_rows', rows: [{ label: 'Scope', detail: 'Cover the rest with another control.', detail_emphasis: ['another control'] }, { label: 'Mode', detail: 'Review first.' }] } } } } },
      { title: 'Image', pattern: { id: 'focus/image-caption' }, slots: { image: { kind: 'image', asset_id: randomUUID(), alt: 'Synthetic' }, caption: { kind: 'label', text: 'Synthetic' } } },
    ]) assert.equal(schema.safeParse({ ...input, spec: valid }).success, true, JSON.stringify(valid).slice(0, 120));
    for (const invalid of [
      { ...spec, blocks: [{ kind: 'callout', text: 'Both modes' }] },
      { title: 'Icon columns', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec: { version: 1, preset: 'list-horizontal/icon-columns', title: '', data: { kind: 'icon_columns', items: [{ label: 'A', detail: 'Supplied.', detail_emphasis: ['Supplied'] }, { label: 'B' }] } } } } },
      { title: 'Too many phrases', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec: { version: 1, preset: 'list/icon-rows', title: '', data: { kind: 'icon_rows', rows: [{ label: 'A', detail: 'a b c d e', detail_emphasis: ['a', 'b', 'c', 'd', 'e'] }, { label: 'B' }] } } } } },
      { title: 'Unknown pattern option', pattern: { id: 'focus/full', lead_band: true }, slots: { primary: { kind: 'table', rows: [['A', 'B'], ['1', '2']] } } },
      { title: 'No slots', pattern: { id: 'columns/3' } },
      { title: 'No pattern', slots: spec.slots },
      { title: 'Legacy', blocks: [{ kind: 'statement', text: 'Pattern-only block' }] },
      { ...spec, slots: { 'Column 1': spec.slots['column-1'] } },
      { ...spec, slots: { image: { kind: 'image', base64: 'AAAA', mime_type: 'image/png', alt: '' } } },
      { ...spec, slots: { image: { kind: 'image', base64: 'AAAA', mime_type: 'image/png', alt: 'Both', asset_id: randomUUID() } } },
      { ...spec, slots: { metric: { kind: 'metric', value: '', label: 'Empty value' } } },
      { ...spec, pattern: { id: 'columns/3', unknown: true } },
      { title: 'Invalid emphasis', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'emphasis', paragraphs: [{ runs: [{ text: 'Supplied' }] }], emphasis: { strength: 'urgent' } } } },
    ]) assert.equal(schema.safeParse({ ...input, spec: invalid }).success, false, JSON.stringify(invalid).slice(0, 120));

    fixture.onRequest = request => request.op === 'design_tokens' ? { version: 1, source: 'preset:trust' } : { fonts: [] };
    assert.equal((await call('get_design', { deck_id: created.deck_id })).source, 'preset:trust');
    assert.deepEqual(calls.slice(-2).map(({ request }) => [request.op, request.deck.title]), [['design_tokens', 'Synthetic patterns'], ['list_fonts', 'Synthetic patterns']]);
    assert.equal(registrations.get('get_design').config.annotations.readOnlyHint, true);

    const generate = registrations.get('generate_report').config.inputSchema;
    assert.equal(generate.safeParse({ prompt: 'Synthetic', slide_count: 3, design_preset: 'trust', language: 'ja' }).success, true);
    for (const invalid of [{ design_preset: 'unknown' }, { language: 'fr' }]) assert.equal(generate.safeParse({ prompt: 'Synthetic', slide_count: 3, ...invalid }).success, false, JSON.stringify(invalid));
    fixture.onRequest = request => {
      if (request.op === 'compile') return { deck: { version: 1, title: 'Synthetic', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Synthetic', background: 'FFFFFF', elements: [], notes: '' }] }, issues: [], report: { ...request.report, sections: request.report.sections.map(section => ({ id: 's1', ...section })) } };
      if (request.op === 'new_document') return { version: 1, id: request.id, revision: 0, hash: 'c'.repeat(64), sources: [], bindings: [], parts: [], deck: request.deck };
      return { ready: true, op: request.op };
    };
    const report = { title: 'Synthetic', subtitle: '', period: '', source: 'Synthetic fixture', sections: [{ title: 'Statement', layout: 'statement', body: ['Synthetic'] }] };
    assert.deepEqual((await call('compile_report', { report, design_preset: 'minimal' })).sections, [{ id: 's1' }]);
    assert.equal(calls.filter(entry => entry.request.op === 'new_document').at(-1).request.report.sections[0].id, 's1', 'the document gets the report that the core answers with');
    assert.deepEqual(calls.filter(entry => entry.request.op === 'compile').at(-1).request.options, { design_preset: 'minimal' });
    await call('compile_report', { report });
    assert.equal('options' in calls.filter(entry => entry.request.op === 'compile').at(-1).request, false, 'the fixed layout sends no options');
    assert.equal(registrations.get('compile_report').config.inputSchema.safeParse({ report, design_preset: 'unknown' }).success, false);
  });
});

test('semantic authoring MCP forwards initial setup in one core request', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations }) => {
    const setup = { design_preset: 'minimal', font_family: 'Noto Sans CJK JP' };
    const created = await call('create_presentation', { title: 'Synthetic initial setup', setup });
    assert.equal(created.revision, 0);
    assert.equal(calls.length, 1);
    assert.deepEqual(calls[0].request.setup, setup);
    const schema = registrations.get('create_presentation').config.inputSchema;
    for (const invalid of [{ unknown: true }, { font_family: ' ' }, { font_family: 'bad\nfont' }, { design_preset: 'missing' }]) assert.equal(schema.safeParse({ title: 'Synthetic', setup: invalid }).success, false);
  });
});

test('semantic authoring MCP exposes strict text padding in elements and batches', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations }) => {
    const created = await call('create_presentation', { title: 'Synthetic padding' });
    const padding = { left: 24, right: 24, top: 16, bottom: 16 };
    const input = { deck_id: created.deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), slide_id: 'slide-1', ids: ['card'], padding };
    await edit(call, 'set_text_padding', input);
    assert.deepEqual(calls.at(-1).request.operations, [{ op: 'set_text_padding', slide_id: 'slide-1', ids: ['card'], padding }]);
    const schema = editSchema(registrations, 'set_text_padding');
    assert.equal(schema.safeParse({ ...input, padding: null }).success, true);
    assert.equal(schema.safeParse({ ...input, padding: { left: -1 } }).success, false);
    assert.equal(schema.safeParse({ ...input, padding: { left: 16, unknown: true } }).success, false);
    const element = { type: 'text', id: 'text', x: 0, y: 0, width: 300, height: 200, text: 'Synthetic', font_size: 24, color: '@dk1', bold: false, format: { padding } };
    assert.equal(editSchema(registrations, 'add_elements').safeParse({ deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', elements: [element] }).success, true);
  });
});

test('roundtrip feedback MCP rejects process constraints at exact input paths before core execution', async () => {
  await feedbackMcpFixture(async ({ registrations, calls }) => {
    const schema = registrations.get('compile_report').config.inputSchema;
    const report = { title: 'Synthetic limits', subtitle: '', period: '', source: 'Synthetic fixture', sections: [{ title: 'Process', layout: 'process', body: ['First', 'x'.repeat(81)] }] };
    const invalid = schema.safeParse({ report });
    assert.equal(invalid.success, false);
    const issue = invalid.error.issues.find(issue => issue.path.join('.') === 'report.sections.0.body.1');
    assert.ok(issue, JSON.stringify(invalid.error.issues));
    assert.match(issue.message, /actual=81.*limit=80/);
    assert.equal(calls.length, 0);
    for (const scalar of ['x', '\u754c', '\u{1f680}']) {
      report.sections[0].body[1] = scalar.repeat(80);
      assert.equal(schema.safeParse({ report }).success, true);
    }
    report.sections[0].body = ['Only one'];
    const tooFew = schema.safeParse({ report });
    assert.equal(tooFew.success, false);
    assert.ok(tooFew.error.issues.some(issue => issue.path.join('.') === 'report.sections.0.body'));
    report.sections[0].layout = 'columns';
    report.sections[0].body = ['\u{1f680}'.repeat(240)];
    assert.equal(schema.safeParse({ report }).success, true);
    report.sections[0].body[0] += 'x';
    assert.equal(schema.safeParse({ report }).success, false);
    const section = z.toJSONSchema(schema, { io: 'input' }).properties.report.properties.sections.items;
    assert.equal(section.properties.body.items.maxLength, 240);
    const processRule = section.allOf.find(rule => rule.if?.properties?.layout?.const === 'process');
    assert.equal(processRule.then.properties.body.minItems, 2);
    assert.equal(processRule.then.properties.body.items.maxLength, 80);
  });
});

test('roundtrip feedback MCP sends notes headers and accessibility in one guarded batch', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic metadata batch' });
    const operations = Array.from({ length: 25 }, (_, index) => ({ op: 'update_notes', slide_id: `slide-${index + 1}`, notes: `Synthetic notes ${index + 1}` }));
    operations.push(...Array.from({ length: 7 }, (_, index) => ({ op: 'set_table_headers', slide_id: `slide-${index + 1}`, element_id: 'table', policy: 'first_row' })));
    operations.push(...Array.from({ length: 5 }, (_, index) => ({ op: 'set_accessibility', slide_id: `slide-${index + 1}`, element_id: 'picture', metadata: { description: `Synthetic alternative ${index + 1}`, decorative: false } })));
    const before = calls.length;
    const result = await call('apply_operations', { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations });
    assert.equal(calls.length, before + 1);
    assert.deepEqual(calls.at(-1).request.operations, operations);
    assert.equal(result.revision, 1);
    assert.equal(result.can_undo, true);
    const schema = registrations.get('apply_operations').config.inputSchema;
    for (const operation of [
      { op: 'update_notes', slide_id: 'slide-1', notes: 'x'.repeat(8001) },
      { op: 'set_table_headers', slide_id: 'slide-1', element_id: 'table', policy: 'all' },
      { op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture' },
      { op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture', metadata: { unknown: true } },
    ]) assert.equal(schema.safeParse({ deck_id, expected_revision: 1, expected_hash: result.hash, operations: [operation] }).success, false);
    assert.equal(schema.safeParse({ deck_id, expected_revision: 1, expected_hash: result.hash, operations: [{ op: 'update_notes', slide_id: 'slide-1', notes: '\u{1f680}'.repeat(8000) }, { op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture', metadata: null }] }).success, true);
  });
});

test('roundtrip feedback MCP timings count core calls without duplicating document content', async () => {
  await feedbackMcpFixture(async ({ registrations, fixture, calls }) => {
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const created = await invoke('create_presentation', { title: 'Synthetic timed operation' });
    const timings = created._meta.aislide_timing;
    assert.equal(timings.core_calls, 1);
    assert.ok(timings.core_roundtrip_ms >= 0);
    assert.ok(timings.handler_elapsed_ms >= timings.core_roundtrip_ms);
    assert.deepEqual(Object.keys(timings).sort(), ['core_calls', 'core_roundtrip_ms', 'handler_elapsed_ms']);
    const { deck_id } = JSON.parse(created.content[0].text);
    const state = await invoke('get_deck_summary', { deck_id });
    assert.equal(state._meta.aislide_timing.core_calls, 0);
    assert.equal(state._meta.aislide_timing.core_roundtrip_ms, 0);
    assert.equal(calls.length, 1);
    const pending = Promise.withResolvers();
    const started = Promise.withResolvers();
    fixture.onRequest = async () => { started.resolve(); return pending.promise; };
    const first = invoke('register_assets', { assets: [{ base64: 'c3ludGhldGlj', mime_type: 'image/png' }] });
    await started.promise;
    const concurrent = await invoke('get_deck_summary', { deck_id });
    assert.equal(concurrent._meta.aislide_timing.core_calls, 0);
    pending.reject(new Error('Synthetic core failure'));
    const failed = await first;
    assert.equal(failed.isError, true);
    assert.equal(failed._meta.aislide_timing.core_calls, 1);
    assert.ok(failed._meta.aislide_timing.handler_elapsed_ms >= failed._meta.aislide_timing.core_roundtrip_ms);
    assert.ok(Buffer.byteLength(JSON.stringify(failed._meta)) < 256);
    assert.doesNotMatch(JSON.stringify(failed._meta), /Synthetic|base64|deck_id|sha256/);
  }, []);
});

test('retest preview contention explains sequential recovery for reads and edits', async () => {
  await feedbackMcpFixture(async ({ call, calls, fixture, registrations }) => {
    const created = await call('create_presentation', { title: 'Synthetic preview contention' });
    const pending = Promise.withResolvers();
    const started = Promise.withResolvers();
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    fixture.onRequest = async () => { started.resolve(); return pending.promise; };
    const preview = invoke('preview_presentation', { deck_id: created.deck_id });
    await started.promise;
    const before = calls.length;
    try {
      const readBusy = await invoke('preview_presentation', { deck_id: created.deck_id });
      assert.equal(readBusy.isError, true);
      const readPayload = JSON.parse(readBusy.content[0].text);
      assert.equal(readPayload.code, 'busy');
      assert.equal(readPayload.retryable, true);
      assert.equal(readPayload.active_tool, 'preview_presentation');
      assert.equal(readPayload.revision, created.revision);
      assert.doesNotMatch(readPayload.message, /planned edit/i);

      const editBusy = await invoke('apply_operations', { deck_id: created.deck_id, expected_revision: created.revision, expected_hash: created.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
      assert.equal(editBusy.isError, true);
      const editPayload = JSON.parse(editBusy.content[0].text);
      assert.equal(editPayload.code, 'busy');
      assert.equal(editPayload.retryable, true);
      assert.equal(editPayload.active_tool, 'preview_presentation');
      assert.match(editPayload.message, /busy.*revision\/hash.*planned edit/i);
      assert.equal(calls.length, before);
    } finally {
      pending.reject(new Error('Synthetic preview stopped'));
      await preview;
    }
    assert.equal((await call('get_deck_summary', { deck_id: created.deck_id })).revision, created.revision);
  }, ['--busy-timeout-ms', '0']);
});

test('roundtrip feedback skill and initialization expose the short safe authoring path', async () => {
  const skillUrl = new URL('../.github/skills/aislide-authoring/SKILL.md', import.meta.url);
  const skill = (await readFile(skillUrl, 'utf8')).replace(/^\uFEFF/, '');
  assert.match(skill, /^---\r?\nname: aislide-authoring\r?\ndescription: '[^\r\n]+'\r?\n---/);
  assert.ok(Buffer.byteLength(skill) < 6000);
  for (const text of ['asset_id', 'apply_operations', 'set_table_headers', 'set_accessibility', 'update_notes', '80 Unicode', 'Serialize core-backed AISlide calls', 'aislide_timing', 'unmet requirements']) assert.ok(skill.includes(text), text);
  for (const path of ['../../../docs/api.md', '../../../docs/authoring/README.md']) assert.ok((await readFile(new URL(path, skillUrl), 'utf8')).length > 0);
  await feedbackMcpFixture(async ({ fixture, prompts, resources }) => {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
    const client = new Client({ name: 'short-path-instructions', version: '1.0.0' });
    try {
      await McpServer.prototype.connect.call(fixture.instance, serverTransport);
      await client.connect(clientTransport);
      const instructions = client.getInstructions();
      assert.ok(Buffer.byteLength(instructions) < 1536);
      // A client that defers its tools shows no more than the first words.
      assert.match(instructions.slice(0, 160), /compile_report.*design_preset.*Prefer explanatory visuals by default/);
      for (const text of ['Serialize core-backed AISlide calls', 'apply_operations', 'asset_id', 'get_deck_summary', 'unmet requirements', 'at most 8 decks stay open']) assert.ok(instructions.includes(text), text);
      for (const text of ['Prefer explanatory visuals by default', 'Explicit user exclusions override this default', 'never force decoration']) assert.ok(instructions.includes(text), text);
      for (const text of ['bounded cross-slide', 'accessibility edits', 'revision/hash guards',
        'layers, evidence readings or activity-to-outcome mappings', 'recommend_recipes, preview_recipe and apply_recipe',
        'returned base/candidate hashes on empty slides', 'recipes choose their own layout and do not verify facts',
        'Existing slides and approved ledgers keep their scope.']) assert.ok(instructions.includes(text), text);
      const prompt = await prompts.get('author_presentation').callback();
      const resource = await resources.get('aislide://authoring/workflow').callback();
      assert.equal(prompt.messages[0].content.text, resource.contents[0].text);
      assert.ok(prompt.messages[0].content.text.includes('Apply visual preferences only within the authorized scope and approved ledger.'));
      assert.ok(!prompt.messages[0].content.text.includes('Existing slides and approved ledgers keep their scope.'),
        'The short initialization safeguard must not duplicate the detailed workflow scope policy');
    } finally { await client.close(); }
  });
});

test('retest registered rasters expose validated dimensions and preserve image fit inputs', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-raster-info-'));
  const bytes = Buffer.from('Synthetic inspector input');
  try {
    await writeFile(join(directory, 'image.png'), bytes);
    await writeFile(join(directory, 'invalid.png'), Buffer.from('Invalid image'));
    await feedbackMcpFixture(async ({ call, calls, fixture, registrations }) => {
      const created = await call('create_presentation', { title: 'Synthetic image fitting' });
      fixture.onRequest = async request => {
        assert.equal(request.op, 'inspect_raster');
        assert.equal(request.mime_type, 'image/png');
        const input = Buffer.from(request.base64, 'base64');
        if (!input.equals(bytes)) throw new Error('Invalid raster image');
        return { width: 200, height: 100, mime_type: 'image/png', byte_length: input.length, sha256: createHash('sha256').update(input).digest('hex') };
      };
      const asset = await register(call, { path: 'image.png' });
      assert.equal(asset.width, 200);
      assert.equal(asset.height, 100);
      assert.equal(asset.base64, undefined);
      const before = calls.length;
      assert.equal((await register(call, { path: 'image.png' })).asset_id, asset.asset_id);
      assert.equal(calls.length, before, 'Immutable raster metadata must be reused');
      const tool = registrations.get('register_assets');
      const invalid = await tool.callback(tool.config.inputSchema.parse({ assets: [{ path: 'invalid.png' }] }), { signal: new AbortController().signal });
      assert.equal(invalid.isError, true);
      assert.equal((await call('get_deck_summary')).assets.length, 1);
      fixture.onRequest = undefined;
      for (const fit of ['contain', 'cover', 'stretch']) {
        const input = { deck_id: created.deck_id, expected_revision: calls.filter(call => call.request.op === 'apply_operations').length, slide_id: 'slide-1', id: fit, asset_id: asset.asset_id, alt: 'Synthetic', frame: { x: 100, y: 100, width: 300, height: 200 }, fit };
        await edit(call, 'add_picture', input);
        assert.equal(calls.at(-1).request.operations[0].fit, fit);
        assert.equal(calls.at(-1).request.operations[0].base64, bytes.toString('base64'));
        assert.equal(editSchema(registrations, 'add_picture').safeParse({ ...input, fit: 'fill' }).success, false);
      }
    }, ['--asset-dir', directory]);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('retest raster registration rejects invalid dimensions and late cancellation atomically', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-raster-atomic-'));
  const bytes = Buffer.from('Synthetic inspection fixture');
  try {
    await writeFile(join(directory, 'image.png'), bytes);
    const assets = await McpAssets.create([directory]);
    const info = { width: 200, height: 100, mime_type: 'image/png', byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') };
    for (const change of [{ width: undefined, height: undefined }, { width: 0 }, { height: NaN }, { width: 4097 }, { height: 0.5 }, { sha256: '0'.repeat(64) }, { mime_type: 'image/jpeg' }, { byte_length: 0 }]) {
      await assert.rejects(() => assets.register([{ path: 'image.png' }], new AbortController().signal, async () => ({ ...info, ...change })), /inspection|dimensions/i);
      assert.deepEqual(assets.list().assets, []);
    }
    const controller = new AbortController();
    await assert.rejects(() => assets.register([{ path: 'image.png' }], controller.signal, async () => { controller.abort(); return info; }), /abort/i);
    assert.deepEqual(assets.list().assets, []);
    const { assets: [result] } = await assets.register([{ path: 'image.png' }], new AbortController().signal, async () => info);
    assert.equal(result.width, 200);
    assert.equal(result.height, 100);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('retest default batch schema defers advanced shapes while full runtime validation remains strict', async context => {
  await feedbackMcpFixture(async ({ fixture, calls }) => {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
    const client = new Client({ name: 'progressive-batch-schema', version: '1.0.0' });
    const call = async (name, arguments_ = {}) => client.callTool({ name, arguments: arguments_ });
    const variants = schema => {
      const items = resolveSchemaRef(schema, resolveSchemaRef(schema, schema.properties.operations).items);
      return (items.oneOf ?? items.anyOf).map(variant => resolveSchemaRef(schema, variant));
    };
    try {
      await McpServer.prototype.connect.call(fixture.instance, serverTransport);
      await client.connect(clientTransport);
      const listed = await client.listTools();
      const basic = listed.tools.find(tool => tool.name === 'apply_operations').inputSchema;
      assert.ok(Buffer.byteLength(JSON.stringify(listed)) < 40 * 1024);
      assert.equal(variants(basic).some(variant => resolveSchemaRef(basic, variant.properties.op).const === 'add_graph'), false);
      const expanded = JSON.parse((await call('get_tool_schema', { name: 'apply_operations', complete: true })).content[0].text);
      assert.ok(variants(expanded.inputSchema).some(variant => resolveSchemaRef(expanded.inputSchema, variant.properties.op).const === 'add_graph'));
      const detailed = (await client.listTools()).tools.find(tool => tool.name === 'apply_operations').inputSchema;
      assert.deepEqual(detailed, expanded.inputSchema);
      const created = JSON.parse((await call('create_presentation', { title: 'Synthetic advanced schema' })).content[0].text);
      const operation = { op: 'add_elements', slide_id: 'slide-1', elements: [{ type: 'table', id: 'table', x: 0, y: 0, width: 200, height: 100, rows: [['Synthetic', 'Header']], font_size: 20 }] };
      const accepted = await call('apply_operations', { deck_id: created.deck_id, expected_revision: 0, expected_hash: created.hash, operations: [operation] });
      assert.equal(accepted.isError, undefined);
      const before = calls.length;
      operation.elements[0].rows = [['x'.repeat(201)]];
      const invalid = await call('apply_operations', { deck_id: created.deck_id, expected_revision: 1, expected_hash: 'b'.repeat(64), operations: [operation] });
      assert.equal(invalid.isError, true);
      assert.equal(calls.length, before);
      for (const name of ['get_document', 'undo', 'redo', 'close_deck']) await call('get_tool_schema', { name });
      const restored = (await client.listTools()).tools.find(tool => tool.name === 'apply_operations').inputSchema;
      assert.deepEqual(restored, basic);
      context.diagnostic(JSON.stringify({ default_tool_list_bytes: Buffer.byteLength(JSON.stringify(listed)), basic_batch_bytes: Buffer.byteLength(JSON.stringify(basic)), full_batch_bytes: Buffer.byteLength(JSON.stringify(detailed)) }));
    } finally { await client.close(); }
  }, []);
});

test('lightweight MCP publishes deduplicated local schema references without weakening validation', async context => {
  await feedbackMcpFixture(async ({ fixture, registrations, calls }) => {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
    const client = new Client({ name: 'schema-size-regression', version: '1.0.0' });
    try {
      await McpServer.prototype.connect.call(fixture.instance, serverTransport);
      await client.connect(clientTransport);
      const listed = await client.listTools();
      const schema = listed.tools.find(tool => tool.name === 'apply_operations').inputSchema;
      const original = z.toJSONSchema(registrations.get('apply_operations').config.inputSchema, { target: 'draft-7', io: 'input' });
      const originalBytes = Buffer.byteLength(JSON.stringify(original));
      const publishedBytes = Buffer.byteLength(JSON.stringify(schema));
      const expandedList = { tools: [...registrations].filter(([, { config }]) => config.inputSchema).map(([name, { config }]) => ({ name, description: config.description, inputSchema: z.toJSONSchema(config.inputSchema, { target: 'draft-7', io: 'input' }), annotations: config.annotations })) };
      context.diagnostic(JSON.stringify({ tool: 'apply_operations', expanded_bytes: originalBytes, compact_bytes: publishedBytes, expanded_full_list_bytes: Buffer.byteLength(JSON.stringify(expandedList)), full_list_bytes: Buffer.byteLength(JSON.stringify(listed)), tool_count: listed.tools.length }));
      assert.ok(publishedBytes < originalBytes * 0.6, `Published schema ${publishedBytes} bytes versus expanded ${originalBytes}`);
      const refs = [];
      const visit = value => {
        if (!value || typeof value !== 'object') return;
        if (typeof value.$ref === 'string') refs.push(value.$ref);
        for (const item of Object.values(value)) visit(item);
      };
      visit(schema);
      assert.ok(refs.length > 0);
      for (const ref of refs) {
        assert.ok(ref.startsWith('#/'), ref);
        let value = schema;
        for (const segment of ref.slice(2).split('/')) value = value?.[segment.replaceAll('~1', '/').replaceAll('~0', '~')];
        assert.ok(value, `Unresolved local schema reference: ${ref}`);
      }
      const before = calls.length;
      const invalid = await client.callTool({ name: 'apply_operations', arguments: batch('add_elements', { deck_id: randomUUID(), expected_revision: 0, slide_id: 'slide-1', elements: [{ type: 'text', id: 'invalid', x: 0, y: 0, width: 20, height: 20, text: 'Synthetic', font_size: 20, color: 'not-a-color', bold: false }] }) });
      assert.equal(invalid.isError, true);
      assert.match(invalid.content[0].text, /color/);
      assert.equal(calls.length, before);
    } finally { await client.close(); }
  });
});

test('lightweight MCP defaults to a bounded tool surface with on-demand schemas', async context => {
  await feedbackMcpFixture(async ({ fixture, calls }) => {
    const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
    const client = new Client({ name: 'compact-tools-regression', version: '1.0.0' });
    try {
      await McpServer.prototype.connect.call(fixture.instance, serverTransport);
      await client.connect(clientTransport);
      const initial = await client.listTools();
      assert.ok(initial.tools.length <= 10, `Unexpected initial tool count: ${initial.tools.length}`);
      assert.ok(Buffer.byteLength(JSON.stringify(initial)) < 65536);
      for (const name of ['discover_tools', 'get_tool_schema', 'compile_report', 'create_presentation', 'edit_slides', 'apply_operations', 'preview_presentation', 'finalize_presentation']) assert.ok(initial.tools.some(tool => tool.name === name), name);
      assert.equal(initial.tools.some(tool => tool.name === 'get_document'), false);
      const search = await client.callTool({ name: 'discover_tools', arguments: { query: 'graph', limit: 4 } });
      const catalog = JSON.parse(search.content[0].text);
      assert.equal(search.isError, undefined);
      assert.equal(catalog.tools.length, 4);
      assert.ok(catalog.total > 4);
      assert.equal(catalog.tools.some(tool => Object.hasOwn(tool, 'inputSchema')), false);
      assert.match(catalog.next_action, /get_tool_schema.*4 most recent/);
      assert.match(catalog.hint, /loaded:false.*get_tool_schema/);
      assert.ok(catalog.tools.filter(tool => tool.loaded === false).every(tool => tool.expose_with?.tool === 'get_tool_schema' && tool.expose_with?.arguments?.name === tool.name));
      assert.ok(Buffer.byteLength(JSON.stringify(search)) < 4096);
      const detail = await client.callTool({ name: 'get_tool_schema', arguments: { name: 'apply_graph' } });
      const definition = JSON.parse(detail.content[0].text);
      assert.equal(definition.name, 'apply_graph');
      assert.equal(definition.inputSchema.type, 'object');
      assert.ok((await client.listTools()).tools.some(tool => tool.name === 'apply_graph'));
      for (const name of ['get_document', 'undo', 'redo', 'close_deck', 'apply_theme']) {
        const result = await client.callTool({ name: 'get_tool_schema', arguments: { name } });
        assert.equal(result.isError, undefined);
      }
      assert.ok((await client.listTools()).tools.length <= initial.tools.length + 4);
      const invalid = await client.callTool({ name: 'get_tool_schema', arguments: { name: 'does_not_exist' } });
      assert.equal(invalid.isError, true);
      assert.equal(calls.length, 0);
      context.diagnostic(JSON.stringify({ default_tool_count: initial.tools.length, default_list_bytes: Buffer.byteLength(JSON.stringify(initial)) }));
    } finally { await client.close(); }
  }, []);
});

test('lightweight MCP recovers current handles and operation state without document or preview reads', async () => {
  await feedbackMcpFixture(async ({ fixture, registrations, call, calls }) => {
    assert.deepEqual((await call('get_deck_summary')).decks, []);
    const create = registrations.get('create_presentation');
    const response = await create.callback(create.config.inputSchema.parse({ title: 'Synthetic resumable deck' }), { signal: new AbortController().signal });
    const created = JSON.parse(response.content[0].text);
    assert.equal(response.structuredContent, undefined);
    assert.equal(created.hash, 'a'.repeat(64));
    assert.equal(created.can_undo, false);
    const { deck_id } = created;
    const before = calls.length;
    const inventory = await call('get_deck_summary');
    assert.equal(inventory.decks[0].deck_id, deck_id);
    assert.equal(inventory.decks[0].last_operation.name, 'create_presentation');
    assert.equal(inventory.persisted, false);
    const summary = await call('get_deck_summary', { deck_id });
    assert.equal(summary.slides[0].id, 'slide-1');
    assert.equal(summary.hash, created.hash);
    assert.equal(calls.length, before);
    const changed = await call('apply_operations', { deck_id, expected_revision: 0, expected_hash: created.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
    assert.equal(changed.revision, 1);
    const resumed = await call('get_deck_summary');
    assert.equal(resumed.decks[0].revision, changed.revision);
    assert.equal(resumed.decks[0].hash, changed.hash);
    assert.equal(resumed.decks[0].last_operation.name, 'apply_operations');
    assert.equal(resumed.decks[0].can_undo, true);
    const mutate = registrations.get('apply_operations');
    const stale = await mutate.callback(mutate.config.inputSchema.parse({ deck_id, expected_revision: 0, expected_hash: created.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: '000000' }] }), { signal: new AbortController().signal });
    assert.equal(stale.isError, true);
    assert.equal(calls.length, before + 1);
    assert.deepEqual((await call('get_deck_summary')).decks[0], resumed.decks[0]);
    await call('close_deck', { deck_id });
    assert.deepEqual((await call('get_deck_summary')).decks, []);
    assert.ok(Buffer.byteLength(JSON.stringify(resumed)) < 2048);
    assert.equal(fixture.instance.isConnected(), false);
  }, []);
});

test('lightweight MCP reuses bounded approved local assets without round-tripping base64', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-assets-'));
  const outside = await mkdtemp(join(tmpdir(), 'aislide-assets-outside-'));
  const image = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAACklEQVR4nGMAAQAABQABDQottAAAAABJRU5ErkJggg==', 'base64');
  try {
    await writeFile(join(directory, 'image.png'), image);
    await writeFile(join(outside, 'outside.png'), image);
    await symlink(outside, join(directory, 'outside-link'), process.platform === 'win32' ? 'junction' : 'dir');
    await writeFile(join(directory, 'large.png'), '');
    await truncate(join(directory, 'large.png'), 1048577);
    await feedbackMcpFixture(async ({ call, calls, registrations }) => {
      const asset = await register(call, { path: 'image.png' });
      assert.equal(asset.byte_length, image.length);
      assert.equal(asset.mime_type, 'image/png');
      assert.equal(asset.base64, undefined);
      assert.equal(asset.width, 1);
      assert.equal(asset.height, 1);
      assert.equal(calls.length, 1);
      assert.equal((await register(call, { path: 'image.png' })).asset_id, asset.asset_id);
      assert.equal((await call('get_deck_summary')).assets.length, 1);
      const created = await call('create_presentation', { title: 'Synthetic asset reuse' });
      await writeFile(join(directory, 'image.png'), Buffer.from('changed after registration'));
      const added = await call('apply_operations', { deck_id: created.deck_id, expected_revision: 0, expected_hash: created.hash, operations: [{ op: 'add_picture', slide_id: 'slide-1', id: 'picture', asset_id: asset.asset_id, alt: 'Synthetic image' }] });
      assert.equal(calls.length, 3);
      assert.equal(calls.at(-1).request.operations[0].base64, image.toString('base64'));
      assert.equal(calls.at(-1).request.operations[0].mime_type, 'image/png');
      assert.equal(calls.at(-1).request.operations[0].asset_id, undefined);
      const spec = { version: 1, title: '', nodes: [{ id: 'node', label: 'Synthetic', x: 0, y: 88, icon: { asset_id: asset.asset_id } }] };
      await call('create_graph', { id: 'graph', spec });
      assert.deepEqual(calls.at(-1).request.spec.nodes[0].icon, { base64: image.toString('base64'), mime_type: 'image/png' });
      const assetTool = registrations.get('register_assets');
      for (const input of [{ path: '../outside.png' }, { path: '..\\outside.png' }, { path: join(outside, 'outside.png') }, { path: 'https://example.com/image.png' }, { path: 'image.png:alternate' }, { path: 'outside-link/outside.png' }, { path: 'large.png' }, { path: 'image.png', root: 1 }]) {
        const result = await assetTool.callback(assetTool.config.inputSchema.parse({ assets: [input] }), { signal: new AbortController().signal });
        assert.equal(result.isError, true, JSON.stringify(input));
      }
      const invalidBoth = editSchema(registrations, 'add_picture').safeParse({ deck_id: created.deck_id, expected_revision: added.revision, slide_id: 'slide-1', id: 'invalid', alt: '', base64: image.toString('base64'), mime_type: 'image/png', asset_id: asset.asset_id });
      assert.equal(invalidBoth.success, false);
      await call('close_asset', { asset_id: asset.asset_id });
      const before = calls.length;
      await assert.rejects(() => edit(call, 'add_picture', { deck_id: created.deck_id, expected_revision: added.revision, slide_id: 'slide-1', id: 'missing', alt: '', asset_id: asset.asset_id }), /asset/i);
      assert.equal(calls.length, before);
      assert.deepEqual((await call('get_deck_summary')).assets, []);
      await call('close_deck', { deck_id: created.deck_id });
    }, ['--asset-dir', directory]);
    await feedbackMcpFixture(async ({ call, calls, registrations }) => {
      const tool = registrations.get('register_assets');
      const result = await tool.callback(tool.config.inputSchema.parse({ assets: [{ path: 'image.png' }] }), { signal: new AbortController().signal });
      assert.equal(result.isError, true);
      assert.match(result.content[0].text, /asset-dir.*base64/);
      // A client without a folder sends the bytes; what is no base64 or no such picture leaves nothing.
      const bytes = image.toString('base64');
      for (const [assets, message] of [[[{ base64: bytes, mime_type: 'image/png' }, { base64: `${bytes}!`, mime_type: 'image/png' }], /^assets\[1\]: base64 is not valid$/], [[{ base64: Buffer.alloc(1048577).toString('base64'), mime_type: 'image/png', name: 'large.png' }], /^assets\[0\] \(large\.png\): .*size limit/]]) {
        const { isError, content: [{ text }] } = await tool.callback(tool.config.inputSchema.parse({ assets }), { signal: new AbortController().signal });
        assert.deepEqual([isError, message.test(text), (await call('get_deck_summary')).assets], [true, true, []], text);
      }
      const sent = await register(call, { base64: bytes, kind: 'png', name: 'sent.png' });
      assert.deepEqual([sent.name, sent.width, sent.base64], ['sent.png', 1, undefined]);
      const { deck_id, revision } = await call('create_presentation', { title: 'Without a folder' });
      await edit(call, 'add_picture', { deck_id, expected_revision: revision, slide_id: 'slide-1', id: 'sent', alt: '', asset_id: sent.asset_id });
      assert.equal(calls.at(-1).request.operations[0].base64, bytes);
    }, []);
  } finally {
    await rm(directory, { recursive: true, force: true });
    await rm(outside, { recursive: true, force: true });
  }
});

test('scoped asset preparation is atomic cancellable and reports per-image cost without raw bytes', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const assets = await McpAssets.create([]);
  const source = assets.retainMany([{ bytes: Buffer.from('Synthetic source'), format: 'png', name: 'source.png', width: 200, height: 100 }])[0];
  const input = { asset_id: source.asset_id, params: { resize_longest_side: 100 } };
  const prepared = { base64: Buffer.from('Synthetic prepared').toString('base64'), mime_type: 'image/png', width: 100, height: 50 };
  const before = assets.list();
  let count = 0;
  await assert.rejects(() => assets.prepareRasters([input, input], undefined, async () => { if (++count === 2) throw new Error('Preparation failure'); return prepared; }), /^Error: assets\[1\] \(source\.png\): Preparation failure$/);
  assert.deepEqual(assets.list(), before);
  const controller = new AbortController();
  await assert.rejects(() => assets.prepareRasters([input], controller.signal, async () => { controller.abort(); return prepared; }), /abort/i);
  assert.deepEqual(assets.list(), before);
  const result = await assets.prepareRasters([input, input], undefined, async request => { assert.deepEqual(request.params, input.params); return prepared; });
  assert.equal(result.assets[0].asset_id, result.assets[1].asset_id);
  assert.equal(result.assets[0].source_asset_id, source.asset_id);
  assert.equal(result.usage.asset_count, 2);
  assert.equal(result.assets[0].raster_cost.rgba_byte_length, 20000);
  assert.equal(result.assets[0].raster_cost.encoded_byte_length, prepared.base64.length);
  assert.equal(result.assets[0].raster_cost.document_total_included, false);
  assert.equal(assets.get(source.asset_id).width, 200);
  assert.doesNotMatch(JSON.stringify(result), /base64|Synthetic prepared/);
  for (const invalid of [[], Array(33).fill(input), [{ ...input, path: 'unapproved.png' }], [{ asset_id: 'unknown', params: {} }]]) await assert.rejects(() => assets.prepareRasters(invalid, undefined, async () => prepared));
  const filled = await McpAssets.create([]);
  const originals = filled.retainMany(Array.from({ length: 32 }, (_, index) => ({ bytes: Buffer.from(`Synthetic ${index}`), format: 'png', name: `${index}.png` })));
  const full = filled.list();
  await assert.rejects(() => filled.prepareRasters([{ asset_id: originals[0].asset_id, params: {} }], undefined, async () => prepared), /limit reached/);
  assert.deepEqual(filled.list(), full);
});

test('scoped asset preparation MCP forwards explicit core edits and returns only handles', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-prepare-assets-'));
  try {
    await writeFile(join(directory, 'source.png'), 'Synthetic source');
    await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
      const source = await register(call, { path: 'source.png' });
      fixture.onRequest = async request => { assert.equal(request.op, 'edit_image'); assert.deepEqual(request.params, { resize_longest_side: 100 }); return { base64: Buffer.from('Prepared fixture').toString('base64'), mime_type: 'image/png', width: 100, height: 50 }; };
      const result = await call('prepare_assets', { assets: [{ asset_id: source.asset_id, params: { resize_longest_side: 100 } }] });
      assert.equal(result.assets[0].width, 100);
      assert.equal(result.assets[0].source_asset_id, source.asset_id);
      assert.doesNotMatch(JSON.stringify(result), /base64/);
      assert.equal(registrations.get('prepare_assets').config.inputSchema.safeParse({ assets: [{ asset_id: source.asset_id, params: { resize_longest_side: 5000 } }] }).success, false);
    }, ['--tool-profile', 'full', '--asset-dir', directory]);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch rolls back failed reads and reports deduplicated registry usage', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-asset-batch-'));
  try {
    await writeFile(join(directory, 'first.txt'), 'First');
    await writeFile(join(directory, 'second.txt'), 'Second');
    const assets = await McpAssets.create([directory]);
    const before = assets.list();
    await assert.rejects(() => assets.register([{ path: 'first.txt' }, { path: 'missing.txt' }]), /^Error: assets\[1\] \(missing\.txt\): ENOENT/);
    assert.deepEqual(assets.list(), before);
    const result = await assets.register([{ path: 'first.txt' }, { path: 'second.txt' }, { path: 'first.txt' }]);
    assert.equal(result.assets.length, 3);
    assert.equal(result.assets[0].asset_id, result.assets[2].asset_id);
    assert.deepEqual(result.assets.map(asset => asset.name), ['first.txt', 'second.txt', 'first.txt']);
    assert.deepEqual(result.usage, {
      scope: 'process_asset_registry', asset_count: 2, asset_limit: 32, remaining_assets: 30,
      raw_byte_length: 11, raw_byte_limit: 67108864, remaining_raw_bytes: 67108853, document_budgets_included: false,
    });
    assert.deepEqual(assets.list().usage, result.usage);
    assert.doesNotMatch(JSON.stringify(result), /base64|First|Second/);
    const again = await assets.register([{ bytes: Buffer.from('First'), mime_type: 'text/plain', name: 'other.txt' }]);
    assert.equal(again.assets[0].asset_id, result.assets[0].asset_id, 'the same bytes are one asset, from a file or not');
    assert.deepEqual(again.usage, result.usage);
    const closed = assets.close(again.assets[0].asset_id);
    assert.equal(closed.closed, again.assets[0].asset_id);
    assert.equal(closed.usage.asset_count, 1);
    assert.equal(closed.usage.raw_byte_length, 6);
    assert.equal(closed.usage.remaining_assets, 31);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch MCP is in the first list with strict shape and ordered cross-root raster metadata', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-mcp-'));
  const other = await mkdtemp(join(tmpdir(), 'aislide-batch-root-'));
  try {
    await writeFile(join(directory, 'first.txt'), 'First');
    await writeFile(join(other, 'image.png'), 'Synthetic raster');
    await writeFile(join(other, 'image.jpg'), 'Synthetic JPEG');
    await feedbackMcpFixture(async ({ fixture, registrations, calls }) => {
      const [clientTransport, serverTransport] = InMemoryTransport.createLinkedPair();
      const client = new Client({ name: 'scoped-asset-batch', version: '1.0.0' });
      const call = async (name, arguments_ = {}) => {
        const result = await client.callTool({ name, arguments: arguments_ });
        assert.equal(result.isError, undefined, JSON.stringify(result.content));
        return JSON.parse(result.content[0].text);
      };
      try {
        await McpServer.prototype.connect.call(fixture.instance, serverTransport);
        await client.connect(clientTransport);
        const initial = await client.listTools();
        assert.equal(initial.tools.length, 10);
        const { inputSchema: listed } = initial.tools.find(tool => tool.name === 'register_assets');
        assert.match(JSON.stringify(listed), /only:\[\\"base64\\"\]/);
        const definition = await call('get_tool_schema', { name: 'register_assets', only: ['base64'] });
        assert.equal(definition.inputSchema.additionalProperties, false);
        const array = resolveSchemaRef(definition.inputSchema, definition.inputSchema.properties.assets);
        assert.equal(array.minItems, 1);
        assert.equal(array.maxItems, 32);
        const [item, bytes, ...others] = array.items.anyOf.map(form => resolveSchemaRef(definition.inputSchema, form));
        assert.deepEqual([others, bytes.required, bytes.additionalProperties], [[], ['base64', 'mime_type'], false], 'the images of a review are taken in review mode only');
        assert.ok(['image/png', 'image/emf', 'font/ttf'].every(type => bytes.properties.mime_type.enum.includes(type)));
        assert.equal(item.additionalProperties, false);
        assert.deepEqual(item.required, ['path']);
        assert.equal(item.properties.path.maxLength, 512);
        assert.equal(item.properties.root.maximum, 7);
        const schema = registrations.get('register_assets').config.inputSchema;
        for (const invalid of [
          {}, { assets: [] }, { assets: null }, { assets: Array(33).fill({ path: 'first.txt' }) },
          { assets: [{ path: '' }] }, { assets: [{ path: 'x'.repeat(513) }] }, { assets: [{ path: 'first.txt', root: -1 }] },
          { assets: [{ path: 'first.txt', root: 8 }] }, { assets: [{ path: 'first.txt', root: 0.5 }] },
          { assets: [{ path: 'first.txt', root: null }] }, { assets: [{ path: 'first.txt', directory }] },
          { assets: [{ path: 'first.txt' }], root: directory }, { assets: [{ base64: 'QQ==' }] }, { assets: [{ base64: 'QQ==', mime_type: 'image/gif' }] },
          { assets: [{ deck_id: randomUUID(), review_attachment: 'a0123456789abcdef' }] },
        ]) assert.equal(schema.safeParse(invalid).success, false, JSON.stringify(invalid));
        const invalid = await client.callTool({ name: 'register_assets', arguments: { assets: [{ path: 'first.txt', base64: 'ignored' }] } });
        assert.equal(invalid.isError, true);
        assert.equal(calls.length, 0);
        const result = await call('register_assets', { assets: [{ path: 'first.txt' }, { path: 'image.png', root: 1 }, { path: 'image.jpg', root: 1 }, { path: 'image.png', root: 1 }] });
        assert.deepEqual(Object.keys(result).sort(), ['assets', 'usage']);
        assert.equal(result.assets.length, 4);
        assert.equal(result.assets[1].asset_id, result.assets[3].asset_id);
        assert.equal(result.usage.asset_count, 3);
        assert.equal(result.usage.raw_byte_length, 35);
        assert.equal(result.usage.document_budgets_included, false);
        assert.deepEqual(result.assets.map(asset => asset.format), ['text', 'png', 'jpeg', 'png']);
        assert.equal(result.assets[1].width, 1);
        assert.equal(result.assets[2].height, 1);
        assert.deepEqual(calls.map(call => call.request.op), ['inspect_raster', 'inspect_raster']);
        assert.equal(result.assets.some(asset => 'base64' in asset || 'path' in asset || 'root' in asset || 'usage' in asset), false);
        assert.equal((await call('get_deck_summary')).root_count, 2);
        assert.deepEqual((await call('get_deck_summary')).usage, result.usage);
        assert.deepEqual((await call('register_assets', { assets: [{ path: 'first.txt' }] })).usage, result.usage);
        for (const name of ['register_assets', 'close_asset']) assert.match(registrations.get(name).config.description, /document.*encoded\/raster/i);
        assert.equal((await call('close_asset', { asset_id: result.assets[0].asset_id })).usage.raw_byte_length, 30);
      } finally { await client.close(); }
    }, ['--asset-dir', directory, '--asset-dir', other]);
  } finally { await rm(directory, { recursive: true, force: true }); await rm(other, { recursive: true, force: true }); }
});

test('scoped asset batch MCP cancellation leaves no partial usage and releases the mutation guard', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-cancel-'));
  const bytes = Buffer.from('Synthetic raster');
  try {
    await writeFile(join(directory, 'first.txt'), 'First');
    await writeFile(join(directory, 'image.png'), bytes);
    await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
      const before = await call('get_deck_summary');
      const controller = new AbortController();
      const started = Promise.withResolvers();
      const pending = Promise.withResolvers();
      fixture.onRequest = async (request, options) => {
        assert.equal(request.op, 'inspect_raster');
        assert.equal(options.signal, controller.signal);
        started.resolve();
        return pending.promise;
      };
      const tool = registrations.get('register_assets');
      const input = { assets: [{ path: 'first.txt' }, { path: 'image.png' }] };
      const operation = tool.callback(tool.config.inputSchema.parse(input), { signal: controller.signal });
      try {
        await started.promise;
        assert.deepEqual(await call('get_deck_summary'), { ...before, mutation_in_progress: true });
        const blocked = await tool.callback(tool.config.inputSchema.parse({ assets: [{ path: 'first.txt' }] }), { signal: new AbortController().signal });
        assert.equal(blocked.isError, true);
        const payload = JSON.parse(blocked.content[0].text);
        assert.equal(payload.code, 'busy');
        assert.equal(payload.active_tool, 'register_assets');
      } finally {
        controller.abort();
        pending.resolve({ width: 1, height: 1, mime_type: 'image/png', byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') });
        await operation;
      }
      const cancelled = await operation;
      assert.equal(cancelled.isError, true);
      assert.match(cancelled.content[0].text, /abort|cancel/i);
      assert.deepEqual(await call('get_deck_summary'), before);
      fixture.onRequest = undefined;
      const accepted = await call('register_assets', input);
      assert.equal(accepted.usage.asset_count, 2);
      assert.equal(accepted.usage.raw_byte_length, 21);
    }, ['--asset-dir', directory, '--busy-timeout-ms', '0']);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch rejects unauthorized paths and invalid files without retaining earlier items', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-paths-'));
  const outside = await mkdtemp(join(tmpdir(), 'aislide-batch-outside-'));
  try {
    await writeFile(join(directory, 'valid.txt'), 'Valid');
    await writeFile(join(directory, 'empty.txt'), '');
    await writeFile(join(directory, 'unsupported.bin'), 'Unsupported');
    await writeFile(join(directory, 'large.png'), '');
    await truncate(join(directory, 'large.png'), 1048577);
    await mkdir(join(directory, 'folder.txt'));
    await writeFile(join(outside, 'outside.txt'), 'Outside');
    await symlink(outside, join(directory, 'linked'), process.platform === 'win32' ? 'junction' : 'dir');
    const assets = await McpAssets.create([directory]);
    assets.retainMany([{ bytes: Buffer.from('Existing'), format: 'text', name: 'existing.txt' }]);
    const before = assets.list();
    for (const input of [
      { path: '../outside.txt' }, { path: '..\\outside.txt' }, { path: join(outside, 'outside.txt') },
      { path: 'https://example.com/file.txt' }, { path: 'valid.txt:stream' }, { path: 'C:valid.txt' },
      { path: '\\\\?\\C:\\valid.txt' }, { path: 'CON.txt' }, { path: 'nul.txt' }, { path: 'COM1.txt' }, { path: 'lpt9.txt' },
      { path: 'valid.txt.' }, { path: 'valid.txt ' }, { path: 'folder/../valid.txt' }, { path: './valid.txt' },
      { path: 'folder//valid.txt' }, { path: 'bad\u0000.txt' }, { path: 'linked/outside.txt' }, { path: 'folder.txt' },
      { path: 'empty.txt' }, { path: 'unsupported.bin' }, { path: 'large.png' }, { path: 'valid.txt', root: 1 },
    ]) {
      await assert.rejects(() => assets.register([{ path: 'valid.txt' }, input]));
      assert.deepEqual(assets.list(), before, JSON.stringify(input));
    }
    for (const input of [[], Array(33).fill({ path: 'valid.txt' }), null, [{ path: 'valid.txt', root: 0.1 }], [{ path: 'valid.txt', extra: true }]]) {
      await assert.rejects(() => assets.register(input), /1-32|Invalid asset registration/);
      assert.deepEqual(assets.list(), before);
    }
    const unscoped = await McpAssets.create([]);
    await assert.rejects(() => unscoped.register([{ path: 'valid.txt' }]), /asset-dir/);
    assert.equal(unscoped.list().usage.asset_count, 0);
  } finally { await rm(directory, { recursive: true, force: true }); await rm(outside, { recursive: true, force: true }); }
});

test('scoped asset batch rolls back inspection errors cancellation and staged metadata upgrades', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-inspect-'));
  const bytes = Buffer.from('Synthetic raster');
  const info = { width: 200, height: 100, mime_type: 'image/png', byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') };
  try {
    await writeFile(join(directory, 'first.png'), bytes);
    await writeFile(join(directory, 'second.png'), 'Second raster');
    const assets = await McpAssets.create([directory]);
    const [cached] = assets.retainMany([{ bytes, format: 'png', name: 'cached.png' }]);
    const before = assets.list();
    for (const failure of ['throw', 'invalid', 'cancel']) {
      const controller = new AbortController();
      let inspections = 0;
      await assert.rejects(() => assets.register([{ path: 'first.png' }, { path: 'second.png' }], controller.signal, async () => {
        inspections += 1;
        assert.deepEqual(assets.list(), before, 'No intermediate handles or dimension upgrades');
        if (inspections === 1) return info;
        if (failure === 'throw') throw new Error('Synthetic decoder failure');
        if (failure === 'cancel') controller.abort();
        return { ...info, width: 0 };
      }), /decoder failure|inspection|abort/i);
      assert.equal(inspections, 2);
      assert.deepEqual(assets.list(), before);
      assert.equal(assets.get(cached.asset_id).width, undefined);
    }
    const cancelled = new AbortController();
    cancelled.abort();
    await assert.rejects(() => assets.register([{ path: 'first.png' }], cancelled.signal, async () => assert.fail('No inspection after cancellation')), /abort/i);
    await assert.rejects(() => assets.register([{ path: 'first.png' }]), /inspection is required/);
    assert.deepEqual(assets.list(), before);
    const accepted = await assets.register([{ path: 'first.png' }], undefined, async () => info);
    assert.equal(accepted.assets[0].asset_id, cached.asset_id);
    assert.equal(accepted.assets[0].width, 200);
    assert.deepEqual(accepted.usage, before.usage);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch detects file root and intermediate-link changes before commit', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-races-'));
  const bytes = Buffer.from('Synthetic raster');
  const info = { width: 1, height: 1, mime_type: 'image/png', byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') };
  try {
    for (const mutation of ['first-file', 'raster-file', 'root', 'link']) {
      const root = join(directory, mutation);
      const rasterRoot = join(directory, `${mutation}-raster`);
      await mkdir(join(root, 'sub'), { recursive: true });
      await mkdir(rasterRoot);
      await writeFile(join(root, 'sub', 'first.txt'), 'First');
      await writeFile(join(rasterRoot, 'image.png'), bytes);
      const assets = await McpAssets.create([root, rasterRoot]);
      const before = assets.list();
      await assert.rejects(() => assets.register([{ path: 'sub/first.txt' }, { path: 'image.png', root: 1 }], undefined, async () => {
        if (mutation === 'first-file') await writeFile(join(root, 'sub', 'first.txt'), 'Changed');
        if (mutation === 'raster-file') await writeFile(join(rasterRoot, 'image.png'), 'Changed');
        if (mutation === 'root') {
          await rename(root, `${root}-moved`);
          await mkdir(root);
        }
        if (mutation === 'link') {
          await rename(join(root, 'sub'), join(root, 'moved'));
          await symlink(join(root, 'moved'), join(root, 'sub'), process.platform === 'win32' ? 'junction' : 'dir');
        }
        return info;
      }), /changed|links/i);
      assert.deepEqual(assets.list(), before, mutation);
    }
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch verifies unchanged bytes after a metadata-only ctime update', async () => {
  const { chmod, stat } = await import('node:fs/promises');
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-ctime-snapshot-'));
  const path = join(directory, 'first.txt');
  // Changes only the file's metadata and returns its stat once the change time has moved. The change time comes from the system clock,
  // which on Windows can stay on one tick for about 16 ms, so a single mode change right after the write can leave it as it was
  // (issue 135). The mode goes back and forth, a few milliseconds apart, until the change time moves.
  async function changeMetadataOnly() {
    const start = await stat(path, { bigint: true });
    const deadline = Date.now() + 2000;
    for (let attempt = 0; Date.now() < deadline; attempt += 1) {
      await chmod(path, attempt % 2 === 0 ? 0o444 : 0o644);
      const current = await stat(path, { bigint: true });
      if (current.ctimeNs !== start.ctimeNs) return current;
      await new Promise((resolve) => setTimeout(resolve, 5));
    }
    assert.fail('The change time did not move after metadata-only updates');
  }
  try {
    const content = Buffer.from('Unchanged content');
    const raster = Buffer.from('Synthetic raster fixture');
    await writeFile(path, content); await writeFile(join(directory, 'second.png'), raster);
    const assets = await McpAssets.create([directory]);
    const before = await stat(path, { bigint: true });
    const result = await assets.register([{ path: 'first.txt' }, { path: 'second.png' }], undefined, async () => {
      const current = await changeMetadataOnly();
      assert.equal(current.mtimeNs, before.mtimeNs); assert.equal(current.ino, before.ino);
      assert.notEqual(current.ctimeNs, before.ctimeNs);
      return { width: 1, height: 1, mime_type: 'image/png', sha256: createHash('sha256').update(raster).digest('hex'), byte_length: raster.length };
    });
    assert.equal(result.assets[0].sha256, createHash('sha256').update(content).digest('hex'));
    assert.equal(result.usage.asset_count, 2);
    assert.deepEqual(await readFile(path), content);
  } finally { await chmod(path, 0o600); await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch preserves handle and raw byte budgets at atomic boundaries', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-budget-'));
  try {
    await writeFile(join(directory, 'one.txt'), '1');
    await writeFile(join(directory, 'two.txt'), '22');
    const handles = await McpAssets.create([directory]);
    handles.retainMany(Array.from({ length: 31 }, (_, index) => ({ bytes: Buffer.from(`Existing ${index}`), format: 'text', name: `existing-${index}.txt` })));
    const beforeHandles = handles.list();
    await assert.rejects(() => handles.register([{ path: 'one.txt' }, { path: 'two.txt' }]), /limit/);
    assert.deepEqual(handles.list(), beforeHandles);
    const full = await handles.register([{ path: 'one.txt' }]);
    assert.equal(full.usage.remaining_assets, 0);
    const duplicates = await handles.register(Array(32).fill({ path: 'one.txt' }));
    assert.equal(duplicates.assets.length, 32);
    assert.ok(duplicates.assets.every(asset => asset.asset_id === full.assets[0].asset_id));
    assert.deepEqual(duplicates.usage, full.usage);
    const bytes = await McpAssets.create([directory]);
    for (let index = 0; index < 4; index += 1) bytes.retainMany([{ bytes: Buffer.alloc(16 * 1048576 - (index === 3 ? 2 : 0), index), format: 'pptx', name: `synthetic-${index}.pptx` }]);
    const beforeBytes = bytes.list();
    assert.equal(beforeBytes.usage.remaining_raw_bytes, 2);
    await assert.rejects(() => bytes.register([{ path: 'one.txt' }, { path: 'two.txt' }]), /limit/);
    assert.deepEqual(bytes.list(), beforeBytes);
    const filled = await bytes.register([{ path: 'two.txt' }]);
    assert.equal(filled.usage.raw_byte_length, 67108864);
    assert.equal(filled.usage.remaining_raw_bytes, 0);
    assert.equal(filled.usage.remaining_assets, 27);
    assert.deepEqual((await bytes.register([{ path: 'two.txt' }])).usage, filled.usage);
    assert.equal(bytes.close(filled.assets[0].asset_id).usage.remaining_raw_bytes, 2);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('scoped asset batch rejects concurrent registry changes without losing independent retained assets', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const directory = await mkdtemp(join(tmpdir(), 'aislide-batch-concurrent-'));
  const bytes = Buffer.from('Synthetic raster');
  try {
    await writeFile(join(directory, 'first.txt'), 'First');
    await writeFile(join(directory, 'image.png'), bytes);
    const assets = await McpAssets.create([directory]);
    let concurrent;
    await assert.rejects(() => assets.register([{ path: 'first.txt' }, { path: 'image.png' }], undefined, async () => {
      assert.equal(assets.list().usage.asset_count, 0);
      assets.retainMany([{ bytes: Buffer.from('Independent'), format: 'text', name: 'independent.txt' }]);
      concurrent = assets.list();
      return { width: 1, height: 1, mime_type: 'image/png', byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') };
    }), /registry changed/);
    assert.deepEqual(assets.list(), concurrent);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('lightweight asset cache retains batches atomically at its capacity boundary', async () => {
  const { McpAssets } = await import('./mcp-assets.mjs');
  const assets = await McpAssets.create([]);
  const inputs = Array.from({ length: 31 }, (_, index) => ({ bytes: Buffer.from(`Synthetic asset ${index}`), format: 'png', name: `asset-${index}` }));
  const saved = assets.retainMany(inputs);
  const before = assets.list();
  assert.throws(() => assets.retainMany([{ bytes: Buffer.from('New one'), format: 'png', name: 'new-one' }, { bytes: Buffer.from('New two'), format: 'png', name: 'new-two' }]), /limit/);
  assert.deepEqual(assets.list(), before);
  const reused = assets.retainMany([inputs[0], { bytes: Buffer.from('New one'), format: 'png', name: 'new-one' }]);
  assert.equal(reused[0].asset_id, saved[0].asset_id);
  assert.equal(assets.list().assets.length, 32);
  assets.close(saved[0].asset_id);
  assert.equal(assets.list().assets.length, 31);
  assert.throws(() => assets.retainMany([{ bytes: Buffer.alloc(1048577), format: 'png', name: 'oversize' }]), /oversized/);
  assert.equal(assets.list().assets.length, 31);
});

test('lightweight MCP bounds default previews and catalogs while allowing explicit full detail', async () => {
  await feedbackMcpFixture(async ({ call, calls, fixture, registrations }) => {
    const image = { base64: 'aW1hZ2U=', mime_type: 'image/png', width: 10, height: 10, alt: 'Synthetic' };
    const presets = Array.from({ length: 30 }, (_, index) => ({ id: `list/${index}`, category: 'list', name: `Synthetic ${index}`, example: { version: 1, preset: `list/${index}`, data: { kind: 'items' } }, recommended: index === 0, use_when: 'Equal-status topics' }));
    fixture.onRequest = async request => {
      if (request.op === 'create_presentation') return { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: request.title, width: 1280, height: 720, slides: Array.from({ length: 14 }, (_, index) => ({ id: `slide-${index + 1}`, title: `Synthetic ${index}`, background: 'FFFFFF', elements: [], notes: '' })) } };
      if (request.op === 'preview_presentation') return { revision: 0, hash: request.document.hash, pages: (request.options.page_indices ?? [0]).map(page_index => ({ page_index, slide_id: `slide-${page_index + 1}`, image_index: 0 })), images: [{ ...image, mime_type: `image/${request.options.format ?? 'png'}` }], warnings: [], office_visual_parity: false };
      if (request.op === 'part_catalog') return { version: 1, presets, schema: { marker: 'FULL_SCHEMA' }, style: 'Synthetic', default_bounds: {} };
      if (request.op === 'architecture_icons') return { version: 1, release: 'synthetic', configured: false, message: 'Not installed', providers: [], icons: Array.from({ length: 100 }, (_, index) => ({ id: `vendor/${index}`, name: `Synthetic ${index}`, provider: 'aws', categories: ['compute'], aliases: [] })) };
      throw new Error(`Unexpected request: ${request.op}`);
    };
    const { deck_id } = await call('create_presentation', { title: 'Synthetic compact preview' });
    const tool = registrations.get('preview_presentation');
    const response = await tool.callback(tool.config.inputSchema.parse({ deck_id }), { signal: new AbortController().signal });
    assert.equal(response.isError, undefined);
    assert.equal(response.structuredContent, undefined);
    assert.equal(response.content[1].mimeType, 'image/jpeg');
    assert.deepEqual(calls.at(-1).request.options, { max_dimension: 640, layout: 'contact_sheet', format: 'jpeg', max_output_bytes: 393216, preflight: true, page_indices: [0, 1, 2, 3, 4, 5, 6, 7] });
    const preview = JSON.parse(response.content[0].text);
    assert.deepEqual(preview.page_scope, { total: 14, selected: 8, unselected: 6 });
    assert.ok(Buffer.byteLength(response.content[0].text) < 4096);
    await call('preview_presentation', { deck_id, detail: 'full', options: { page_indices: [0], max_dimension: 1600 } });
    assert.deepEqual(calls.at(-1).request.options, { page_indices: [0], max_dimension: 1600 });
    const catalog = await call('part_catalog');
    assert.equal(catalog.presets.length, 12);
    assert.equal(catalog.total, 30);
    assert.equal(catalog.next_offset, 12);
    assert.equal(catalog.schema, undefined);
    assert.equal(catalog.presets[0].example, undefined);
    assert.equal(catalog.presets[0].recommended, true);
    const selected = await call('part_catalog', { preset_id: 'list/0' });
    assert.deepEqual(selected.presets[0].example, presets[0].example);
    assert.equal(selected.presets[0].data_schema.properties.kind.const, 'items');
    assert.equal((await call('part_catalog', { detail: 'full' })).presets.length, 30);
    const icons = await call('find_icons', { library: 'aws', limit: 5, offset: 95 });
    assert.equal(icons.icons.length, 5);
    assert.equal(icons.next_offset, null);
    await call('close_deck', { deck_id });
  }, []);
});

test('a preview and a delivery say in short what the preflight of their pages found', async () => {
  const finding = (code, severity, page_index, element_ids, extra = {}) => ({ code, severity, evidence: 'geometry', page_index, slide_id: `slide-${page_index + 1}`, affected_page_indices: [page_index], affected_slide_ids: [`slide-${page_index + 1}`], element_ids, scopes: ['slide'], bounds: { x: 0, y: 0, width: 1, height: 1 }, message: `${code} of ${element_ids[0]}`, suggestions: ['First', 'Second'], ...extra });
  const advice = index => ({ code: `ADVICE_${index}`, page_indices: [index], slide_ids: [`slide-${index + 1}`], element_ids: [], message: `Advice ${index}`, suggestions: ['First', 'Second'] });
  const report = (findings, design_advice = []) => ({ revision: 0, hash: 'a'.repeat(64), page_indices: [0], findings, checks: [], limitations: [], design_advice, office_visual_parity: false, semantic_truth_verified: false });
  let preflight;
  const directory = await mkdtemp(join(tmpdir(), 'aislide-short-report-'));
  try {
    await feedbackMcpFixture(async ({ call, fixture }) => {
      fixture.onRequest = async request => {
        if (request.op === 'create_presentation') return { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: request.title, width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Synthetic', background: 'FFFFFF', elements: [], notes: '' }] } };
        if (request.op === 'preview_presentation') return { revision: 0, hash: request.document.hash, pages: [{ page_index: 0, slide_id: 'slide-1', image_index: 0 }], images: [{ base64: 'aW1hZ2U=', mime_type: 'image/jpeg', width: 10, height: 10 }], warnings: [], office_visual_parity: false, ...(request.options.preflight ? { preflight } : {}) };
        if (request.op === 'prepare_delivery') {
          const bytes = Buffer.from('synthetic');
          return { revision: 0, hash: request.document.hash, files: [{ kind: 'pptx', suffix: '.pptx', mime_type: 'application/octet-stream', page_indices: [0], byte_length: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'), base64: bytes.toString('base64') }],
            manifest: { format: 'aislide.delivery', version: 1, producer: { name: 'aislide', version: '0.1.0' }, checks: { preflight_page_indices: [0] }, preflight, render_warnings: [], limitations: [] } };
        }
        throw new Error(`Unexpected request: ${request.op}`);
      };
      const { deck_id } = await call('create_presentation', { title: 'Synthetic' });
      const preview = (args = {}) => call('preview_presentation', { deck_id, include_images: false, ...args });

      preflight = report([finding('NOTE', 'info', 0, ['a'])]);
      assert.deepEqual((await preview()).preflight, { errors: 0, warnings: 0, findings: [], design_advice: [] }, 'information is counted nowhere and asks for nothing');

      // The same rule on one page is one entry, errors come first, and each entry keeps what helps.
      preflight = report([...['a', 'b', 'c'].map(id => finding('CONTAINER_PADDING', 'warning', 0, [id, 'frame'], { part_ids: ['part'] })), finding('CONTAINER_PADDING', 'warning', 1, ['d']), finding('TEXT_OVERFLOW', 'error', 1, ['e'])], [advice(3)]);
      const short = (await preview()).preflight;
      assert.deepEqual([short.errors, short.warnings, short.more], [1, 4, undefined]);
      assert.deepEqual(short.findings, [
        { code: 'TEXT_OVERFLOW', severity: 'error', page_index: 1, count: 1, message: 'TEXT_OVERFLOW of e', suggestion: 'First', element_ids: ['e'] },
        { code: 'CONTAINER_PADDING', severity: 'warning', page_index: 0, count: 3, message: 'CONTAINER_PADDING of a', suggestion: 'First', element_ids: ['a', 'frame', 'b', 'c'], part_ids: ['part'] },
        { code: 'CONTAINER_PADDING', severity: 'warning', page_index: 1, count: 1, message: 'CONTAINER_PADDING of d', suggestion: 'First', element_ids: ['d'] },
      ]);
      assert.deepEqual(short.design_advice, [{ code: 'ADVICE_3', page_indices: [3], element_ids: [], message: 'Advice 3', suggestion: 'First' }]);
      assert.match(short.next_action, /^Correct the errors and warnings/);
      const delivered = await call('finalize_presentation', { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), name: 'short-report', include_images: false });
      assert.deepEqual(delivered.preflight, short, 'the delivery says the same');
      assert.deepEqual([delivered.checks.preflight_errors, delivered.checks.preflight_warnings, delivered.checks.design_advice], [1, 4, 1]);

      // The answer stays short, and says how much more there is.
      preflight = { ...report(Array.from({ length: 20 }, (_, index) => finding(`CODE_${index}`, index === 19 ? 'error' : 'warning', 0, Array.from({ length: 9 }, (_, id) => `id-${id}`))), Array.from({ length: 14 }, (_, index) => advice(index))), findings_left_out: 5 };
      const long = (await preview()).preflight;
      assert.deepEqual([long.errors, long.warnings, long.findings.length, long.findings[0].code, long.findings[0].element_ids.length, long.design_advice.length, long.more], [1, 19, 12, 'CODE_19', 6, 12, '15 more in preflight_presentation']);

      preflight = { unavailable: 'Resource limit exceeded: synthetic' };
      assert.deepEqual((await preview()).preflight, preflight, 'a page that the preflight refuses is shown all the same');
      assert.equal((await preview({ options: { preflight: false } })).preflight, undefined);
      assert.equal((await preview({ detail: 'full' })).preflight, undefined);
      preflight = report([finding('NOTE', 'info', 0, ['a'])]);
      assert.deepEqual((await preview({ detail: 'full', options: { preflight: true } })).preflight, preflight, 'full detail gives the report as it is');
    }, ['--output-dir', directory]);
  } finally { await rm(directory, { recursive: true, force: true }); }
});

test('lightweight MCP live 14-slide authoring resumes and exports a complete native presentation', { timeout: 180000 }, async context => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-compact-live-'));
  const sharp = (await import('sharp')).default;
  const image = await sharp({ create: { width: 32, height: 32, channels: 4, background: { r: 25, g: 190, b: 115, alpha: 1 } } }).png().toBuffer();
  await writeFile(join(directory, 'synthetic.png'), image);
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--output-dir', directory, '--asset-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'compact-authoring-proof', version: '1.0.0' });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args }, undefined, { timeout: 120000 });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    assert.equal(result.structuredContent, undefined);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const listed = await client.listTools();
    assert.equal(listed.tools.length, 10);
    assert.ok(Buffer.byteLength(JSON.stringify(listed)) < 65536);
    const created = await call('create_presentation', { title: 'Synthetic compact fourteen-slide proof' });
    const blank = await call('edit_slides', { deck_id: created.deck_id, expected_revision: created.revision, operations: Array.from({ length: 13 }, (_, index) => ({ op: 'insert', id: `slide-${index + 2}`, after: `slide-${index + 1}`, title: `Synthetic ${index + 2}` })) });
    const asset = await register(call, { path: 'synthetic.png' });
    const operations = Array.from({ length: 14 }, (_, index) => ({ op: 'add_elements', slide_id: `slide-${index + 1}`, elements: [{ type: 'text', id: `heading-${index + 1}`, x: 80, y: 100, width: 1050, height: 90, text: `Synthetic slide ${index + 1}`, font_size: 32, color: '@dk1', bold: true }] }));
    operations.push({ op: 'add_picture', slide_id: 'slide-1', id: 'synthetic-picture', asset_id: asset.asset_id, alt: 'Synthetic square', frame: { x: 900, y: 400, width: 64, height: 64 } });
    const authored = await call('apply_operations', { deck_id: blank.deck_id, expected_revision: blank.revision, expected_hash: blank.hash, operations });
    const inventory = await call('get_deck_summary');
    const resumed = inventory.decks.find(deck => deck.title === 'Synthetic compact fourteen-slide proof');
    assert.equal(resumed.deck_id, authored.deck_id);
    assert.equal(resumed.hash, authored.hash);
    assert.equal(resumed.last_operation.name, 'apply_operations');
    const summary = await call('get_deck_summary', { deck_id: resumed.deck_id });
    assert.equal(summary.slides.length, 14);
    assert.ok(summary.slides.every(slide => slide.element_count >= 1));
    assert.ok(Buffer.byteLength(JSON.stringify(summary)) < 8192);
    const preview = await client.callTool({ name: 'preview_presentation', arguments: { deck_id: resumed.deck_id } }, undefined, { timeout: 120000 });
    assert.ok(!preview.isError, JSON.stringify(preview.content));
    const previewMetadata = JSON.parse(preview.content[0].text);
    assert.deepEqual(previewMetadata.page_scope, { total: 14, selected: 8, unselected: 6 });
    const previewImage = preview.content.find(item => item.type === 'image');
    assert.equal(previewImage.mimeType, 'image/jpeg');
    const previewBytes = Buffer.from(previewImage.data, 'base64');
    assert.equal((await sharp(previewBytes).metadata()).format, 'jpeg');
    assert.ok(previewBytes.length <= 393216);
    const delivery = await call('finalize_presentation', { deck_id: resumed.deck_id, expected_revision: resumed.revision, expected_hash: resumed.hash, name: 'synthetic-compact', include_images: false });
    const presentation = delivery.files.find(file => file.filename.endsWith('.pptx'));
    assert.ok(presentation);
    const bytes = await readFile(presentation.path);
    assert.equal(bytes.subarray(0, 2).toString(), 'PK');
    assert.equal((await call('get_deck_summary')).decks[0].last_export.path, presentation.path);
    const registered = await register(call, { path: presentation.filename });
    const reopened = await call('open_presentation', { asset_id: registered.asset_id });
    assert.equal(reopened.slides, 14);
    const reopenedSummary = await call('get_deck_summary', { deck_id: reopened.deck_id });
    assert.ok(reopenedSummary.slides.every(slide => slide.element_count >= 1));
    assert.deepEqual(await readFile(presentation.path), bytes);
    context.diagnostic(JSON.stringify({ slides: 14, default_list_bytes: Buffer.byteLength(JSON.stringify(listed)), summary_bytes: Buffer.byteLength(JSON.stringify(summary)), preview_image_bytes: previewBytes.length, delivery_response_bytes: Buffer.byteLength(JSON.stringify(delivery)), pptx_bytes: bytes.length, original_unchanged: true }));
    await call('close_deck', { deck_id: reopened.deck_id });
    await call('close_deck', { deck_id: resumed.deck_id });
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('roundtrip feedback live metadata batch configures twenty-five slides with one core call', { timeout: 180000 }, async context => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-metadata-batch-'));
  const sharp = (await import('sharp')).default;
  const image = await sharp({ create: { width: 200, height: 100, channels: 4, background: { r: 30, g: 150, b: 110, alpha: 1 } } }).png().toBuffer();
  await writeFile(join(directory, 'synthetic.png'), image);
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--output-dir', directory, '--asset-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'roundtrip-metadata-proof', version: '1.0.0' });
  const invoke = async (name, arguments_ = {}) => {
    const response = await client.callTool({ name, arguments: arguments_ }, undefined, { timeout: 120000 });
    assert.ok(!response.isError, `${name}: ${JSON.stringify(response.content)}`);
    return { response, result: JSON.parse(response.content[0].text) };
  };
  const call = async (name, arguments_) => (await invoke(name, arguments_)).result;
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic twenty-five-slide metadata' });
    const before = await call('edit_slides', { deck_id, expected_revision: 0, operations: Array.from({ length: 24 }, (_, index) => ({ op: 'insert', id: `slide-${index + 2}`, after: `slide-${index + 1}`, title: `Synthetic ${index + 2}` })) });
    const asset = await register(call, { path: 'synthetic.png' });
    assert.equal(asset.width, 200);
    assert.equal(asset.height, 100);
    const operations = [];
    for (let index = 0; index < 25; index += 1) {
      const slide_id = `slide-${index + 1}`;
      if (index < 7) operations.push({ op: 'add_elements', slide_id, elements: [{ type: 'table', id: 'table', x: 80, y: 200, width: 400, height: 120, font_size: 20, rows: [['Synthetic', 'Value'], ['Row', String(index + 1)]] }] });
      if (index < 5) operations.push({ op: 'add_picture', slide_id, id: 'picture', asset_id: asset.asset_id, alt: 'Before description', frame: { x: 600, y: 200, width: 64, height: 64 }, fit: 'contain' });
      operations.push({ op: 'update_notes', slide_id, notes: `Synthetic speaker notes ${index + 1}` });
      if (index < 7) operations.push({ op: 'set_table_headers', slide_id, element_id: 'table', policy: 'first_row' });
      if (index < 5) operations.push({ op: 'set_accessibility', slide_id, element_id: 'picture', metadata: { title: 'Synthetic picture', description: `Synthetic alternative ${index + 1}` } });
    }
    const { response, result } = await invoke('apply_operations', { deck_id, expected_revision: before.revision, expected_hash: before.hash, operations });
    assert.equal(response._meta.aislide_timing.core_calls, 1);
    assert.equal(result.revision, before.revision + 1);
    const check = document => {
      assert.equal(document.deck.slides.length, 25);
      for (const [index, slide] of document.deck.slides.entries()) {
        assert.equal(slide.notes, `Synthetic speaker notes ${index + 1}`);
        if (index < 7) assert.equal(slide.review.table_headers.table, 'first_row');
        if (index < 5) {
          const picture = slide.elements.find(element => element.id === 'picture');
          assert.equal(picture.type, 'picture');
          assert.equal(picture.alt, `Synthetic alternative ${index + 1}`);
          assert.equal(picture.width, 64);
          assert.equal(picture.height, 32);
          assert.deepEqual(Buffer.from(picture.base64, 'base64'), image);
        }
      }
    };
    check(await call('get_document', { deck_id }));
    assert.equal((await call('undo', { deck_id })).hash, before.hash);
    assert.equal((await call('redo', { deck_id })).hash, result.hash);
    const saved = await call('export_file', { deck_id, filename: 'synthetic-metadata.pptx' });
    const bytes = await readFile(saved.path);
    const presentationAsset = await register(call, { path: 'synthetic-metadata.pptx' });
    const reopened = await call('open_presentation', { asset_id: presentationAsset.asset_id });
    check(await call('get_document', { deck_id: reopened.deck_id }));
    assert.deepEqual(await readFile(saved.path), bytes);
    context.diagnostic(JSON.stringify({ slides: 25, notes: 25, table_headers: 7, images_with_alt: 5, operations: operations.length, core_calls: response._meta.aislide_timing.core_calls, timing: response._meta.aislide_timing, source_unchanged: true }));
    await call('close_deck', { deck_id: reopened.deck_id });
    await call('close_deck', { deck_id });
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('graph feedback MCP schemas and committed diagnostics stay bounded and single-request', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations, fixture }) => {
    const { deck_id } = await call('create_presentation', { title: 'Graph feedback' });
    const node = { id: 'node', label: 'Synthetic label', x: 0, y: 88, label_fit: 'shrink' };
    const group = { id: 'group', label: 'Boundary', x: 0, y: 88, width: 500, height: 300, header_color: '@accent2' };
    const spec = { version: 1, title: '', nodes: [node], groups: [group] };
    const part = { version: 1, preset: 'diagram/custom', title: '', data: { kind: 'diagram', graph: spec } };
    const element = { type: 'group', id: 'graph', children: [] };
    const diagnostics = { status: 'complete', findings: [{ code: 'GRAPH_LABEL_BORDER_OVERLAP', severity: 'warning', graph_id: 'graph', entity_id: 'edge', element_ids: ['label'], bounds: [10, 20, 80, 28], message: 'Border overlap.', slide_id: 'slide-1' }] };
    let supplied = diagnostics;
    let noOp = false;
    fixture.onRequest = async request => {
      if (request.op === 'create_graph') return request.include_diagnostics ? { element, diagnostics } : element;
      assert.ok(['apply_graph', 'apply_operations'].includes(request.op), `Unexpected post-commit request: ${request.op}`);
      return { document: noOp ? request.document : { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: noOp ? null : { inverse: [] }, ...(supplied === undefined ? {} : { diagnostics: supplied }) };
    };
    assert.deepEqual(await call('create_graph', { id: 'graph', spec }), element);
    assert.equal(Object.hasOwn(calls.at(-1).request, 'include_diagnostics'), false);
    assert.deepEqual(await call('create_graph', { id: 'graph', spec, include_diagnostics: false }), element);
    assert.deepEqual(await call('create_graph', { id: 'graph', spec, include_diagnostics: true }), { element, diagnostics });
    const schema = registrations.get('create_graph').config.inputSchema;
    for (const value of [null, 'true', 1]) assert.equal(schema.safeParse({ id: 'graph', spec, include_diagnostics: value }).success, false);
    for (const label_fit of ['wrap', 'shrink']) assert.ok(schema.safeParse({ id: 'graph', spec: { ...spec, nodes: [{ ...node, label_fit }] } }).success);
    for (const label_fit of [null, 'truncate', true]) assert.equal(schema.safeParse({ id: 'graph', spec: { ...spec, nodes: [{ ...node, label_fit }] } }).success, false);
    for (const detail_fit of ['wrap', 'shrink']) assert.ok(schema.safeParse({ id: 'graph', spec: { ...spec, nodes: [{ ...node, detail: 'Detail', detail_fit }] } }).success);
    for (const detail_fit of [null, 'truncate', true]) assert.equal(schema.safeParse({ id: 'graph', spec: { ...spec, nodes: [{ ...node, detail: 'Detail', detail_fit }] } }).success, false);
    for (const header_color of ['123ABC', '@dk1', null]) assert.ok(schema.safeParse({ id: 'graph', spec: { ...spec, groups: [{ ...group, header_color }] } }).success);
    for (const header_color of ['red', '@bad', 123]) assert.equal(schema.safeParse({ id: 'graph', spec: { ...spec, groups: [{ ...group, header_color }] } }).success, false);
    assert.ok(registrations.get('create_part').config.inputSchema.safeParse({ id: 'part', spec: part }).success);
    assert.ok(registrations.get('preview_slide_revision').config.inputSchema.safeParse({ deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), slide_id: 'slide-1', edits: [{ op: 'update_graph', id: 'graph', spec }, { op: 'update_part', id: 'part', spec: part }] }).success);
    let revision = 0;
    for (const name of ['apply_graph', 'apply_operations']) {
      const input = name === 'apply_operations' ? { expected_hash: 'b'.repeat(64), operations: [
        { op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec }, { op: 'update_graph', slide_id: 'slide-1', id: 'graph', spec },
        { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: part }, { op: 'update_part', slide_id: 'slide-1', id: 'part', spec: part },
      ] } : { slide_id: 'slide-1', id: 'graph', operations: [{ op: 'put_node', node }, { op: 'put_group', group }] };
      const count = calls.length;
      const result = await call(name, { deck_id, expected_revision: revision, ...input });
      revision += 1;
      assert.equal(calls.length, count + 1, name);
      assert.deepEqual(result.graphDiagnostics, { revision, hash: 'b'.repeat(64), ...diagnostics }, name);
      assert.equal(result.revision, revision);
      assert.ok(Buffer.byteLength(JSON.stringify(result)) < 40000);
    }
    noOp = true;
    supplied = { status: 'partial', findings: [] };
    const count = calls.length;
    const unchanged = await call('apply_graph', { deck_id, expected_revision: revision, slide_id: 'slide-1', id: 'graph', operations: [{ op: 'move', ids: ['node'], dx: 0, dy: 0 }] });
    assert.equal(calls.length, count + 1);
    assert.equal(unchanged.revision, revision);
    assert.deepEqual(unchanged.graphDiagnostics, { revision, hash: 'b'.repeat(64), ...supplied });
    noOp = false;
    supplied = { status: 'complete', findings: Array(65).fill(diagnostics.findings[0]) };
    const malformed = await edit(call, 'update_graph', { deck_id, expected_revision: revision++, slide_id: 'slide-1', id: 'graph', spec });
    assert.deepEqual(malformed.graphDiagnostics, { revision, hash: 'b'.repeat(64), status: 'unavailable', findings: [] });
    supplied = undefined;
    const legacy = await edit(call, 'update_part', { deck_id, expected_revision: revision++, slide_id: 'slide-1', id: 'part', spec: part });
    assert.equal(Object.hasOwn(legacy, 'graphDiagnostics'), false);
    const recovery = await call('get_document', { deck_id, history: true });
    assert.equal(JSON.stringify(recovery).includes('diagnostics'), false);
    assert.equal(recovery.document.revision, revision);
    assert.match(registrations.get('create_graph').config.description, /include_diagnostics.*64.*32 KiB/);
    assert.match(registrations.get('apply_operations').config.description, /graphDiagnostics/);
  });
});

test('graph authoring MCP preserves manual routes and waypoints', async () => {
  await feedbackMcpFixture(async ({ call, calls, registrations }) => {
    const spec = { version: 1, title: 'Synthetic route', show_title: false, nodes: [
      { id: 'source', label: 'Source', x: 40, y: 120 },
      { id: 'target', label: 'Target', x: 700, y: 120 },
    ], edges: [{ id: 'edge', source: 'source', target: 'target', route: 'manual', waypoints: [[400, 300]], stroke_width: 4, label: 'Request', label_color: '@accent2', label_font_size: 20, source_offset: -0.25, target_offset: 0.25, label_placement: { position: 0.3, side: 'below', offset: 12 }, badge: { number: 7, position: 0.7, size: 28, font_size: 14, fill: '@lt1', color: '@dk1' } }], groups: [{ id: 'group', label: 'Group', x: 0, y: 0, width: 1152, height: 512, padding: 16, header_height: 64, header_font_size: 24 }] };
    await call('create_graph', { id: 'graph', spec });
    assert.deepEqual(calls.at(-1).request.spec, spec);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic route' });
    const edge = spec.edges[0], group = spec.groups[0];
    const operations = [{ op: 'put_edge', edge }, { op: 'put_group', group }];
    assert.deepEqual(registrations.get('apply_graph').config.inputSchema.parse({ deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'graph', operations }).operations, operations);
    const schema = registrations.get('create_graph').config.inputSchema;
    const json = z.toJSONSchema(schema);
    assert.deepEqual(json.properties.spec.properties.edges.items.properties.route.enum, ['straight', 'elbow', 'manual']);
    assert.equal(json.properties.spec.properties.edges.items.properties.waypoints.maxItems, 16);
    for (const on_overlap of ['warn', 'error']) {
      const strict = structuredClone(spec); strict.edges[0].label_placement.on_overlap = on_overlap;
      await call('create_graph', { id: 'collision-policy', spec: strict });
      assert.equal(calls.at(-1).request.spec.edges[0].label_placement.on_overlap, on_overlap);
    }
    assert.equal(schema.safeParse({ id: 'graph', spec: { ...spec, edges: [{ ...edge, label_placement: { position: 0.5, on_overlap: 'ignore' } }] } }).success, false);
    for (const patch of [{ stroke_width: 0.49 }, { stroke_width: 12.1 }, { label_font_size: 41 }, { label_color: 'red' }, { source_offset: -0.51 }, { target_offset: 0.51 }, { waypoints: null }, { waypoints: Array(17).fill([1, 100]) }, { waypoints: [[1153, 100]] }, { waypoints: [[100, -1]] }, { label_placement: { position: 1.1 } }, { label_placement: { position: 0.5, offset: 129 } }, { label_placement: { position: 0.5, side: 'left' } }, { badge: { number: 0 } }, { badge: { number: 100 } }, { badge: { number: 1.5 } }, { badge: { number: 1, size: 65 } }, { badge: { number: 1, font_size: 33 } }, { badge: { number: 1, unknown: true } }]) {
      assert.equal(schema.safeParse({ id: 'graph', spec: { ...spec, edges: [{ ...edge, ...patch }] } }).success, false, JSON.stringify(patch));
    }
    for (const patch of [{ padding: 65 }, { header_height: 19 }, { header_font_size: 33 }, { unknown: true }]) {
      assert.equal(schema.safeParse({ id: 'graph', spec: { ...spec, groups: [{ ...group, ...patch }] } }).success, false, JSON.stringify(patch));
    }
    assert.ok(schema.safeParse({ id: 'graph', spec: { ...spec, edges: [{ ...edge, stroke_width: null, label_color: null, label_font_size: null, source_offset: null, target_offset: null, label_placement: null, badge: null }], groups: [{ ...group, padding: null, header_height: null, header_font_size: null }] } }).success);
    const nativeSchema = editSchema(registrations, 'add_elements');
    const input = { deck_id: randomUUID(), expected_revision: 0, slide_id: 'slide-1', elements: [{ type: 'connector', id: 'edge', x: 0, y: 0, width: 100, height: 100, color: '@dk1', stroke_width: 4, arrow: true, routing: { custom: true, points: Array.from({ length: 18 }, (_, index) => [index / 17, index % 2]) }, visual: { connection_sites: [{ x: 0.25, y: 1, angle: 90 }] } }] };
    assert.deepEqual(nativeSchema.safeParse(input).data, batch('add_elements', input));
    for (const patch of [{ custom: false }, { custom: undefined }, { custom: null }, { points: Array(19).fill([0, 0]) }]) {
      const invalid = structuredClone(input);
      Object.assign(invalid.elements[0].routing, patch);
      assert.equal(nativeSchema.safeParse(invalid).success, false);
    }
    for (const sites of [null, Array(129).fill({ x: 0, y: 0, angle: 0 }), [{ x: -0.1, y: 0, angle: 0 }], [{ x: 0, y: 0, angle: 361 }], [{ x: 0, y: 0, angle: 0, unknown: true }]]) {
      const invalid = structuredClone(input);
      invalid.elements[0].visual.connection_sites = sites;
      assert.equal(nativeSchema.safeParse(invalid).success, false);
    }
  });
});

test('MCP preview accepts bounded JPEG and overflow policy without losing metadata', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic preview policy' });
    const tool = registrations.get('preview_presentation');
    for (const format of ['png', 'jpeg']) {
      fixture.onRequest = async request => ({ revision: 0, hash: request.document.hash, requested_max_dimension: 1280, actual_max_dimension: 960, quality_reduced: true, pages: [], warnings: [{ code: 'PREVIEW_DOWNSCALED', page_index: 0, element_id: '', message: 'Synthetic reduced preview' }], images: [{ base64: 'aW1hZ2U=', mime_type: `image/${format}`, width: 960, height: 540, byte_length: 5, sha256: 'a'.repeat(64) }], office_visual_parity: false });
      const input = { deck_id, detail: 'full', options: { format, overflow: 'shrink', page_indices: [0] } };
      const result = await tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
      assert.ok(!result.isError, JSON.stringify(result));
      assert.deepEqual(calls.at(-1).request.options, input.options);
      const metadata = JSON.parse(result.content[0].text);
      assert.equal(metadata.quality_reduced, true); assert.equal(metadata.actual_max_dimension, 960);
      assert.equal(result.content[1].mimeType, `image/${format}`);
      assert.ok(tool.config.inputSchema.safeParse({ ...input, options: { ...input.options, overflow: 'error' } }).success);
    }
    for (const options of [{ format: 'pdf' }, { overflow: 'unlimited' }, { format: null }, { overflow: null }, { max_output_bytes: 2097153 }]) assert.equal(tool.config.inputSchema.safeParse({ deck_id, options }).success, false);
  });
});

function assertFeedbackWorkflow(prompt, resource) {
  const text = prompt.messages[0].content.text;
  assert.equal(resource.contents[0].text, text);
  for (const pattern of [
    /Default compact mode exposes ten common tools/, /discover_tools.*get_tool_schema/, /resume with get_deck_summary/,
    /No manual progress file or full-document read/, /last successful compact mutation response or get_deck_summary/,
    /Pass asset_id instead of base64/, /page_scope reports unselected pages/,
    /authoring_capabilities gives the limits, shapes, fields and models by topic/, /freeform.*high-volume/, /apply_operations.*complete add_elements/,
    /1\.\.128.*one Undo/, /expected_revision and expected_hash/, /set_frame changes geometry only/,
    /set_text_style, set_surface and set_effects are partial updates.*apply_format copies/,
    /kind:"filled".*preserves rich text/, /options\.page_indices.*options:\{page_indices:\[0\]\}/,
    /Do not force a preview_slide_revision candidate for every frame/,
    /Finish with preview_presentation and preflight_presentation/, /sentence headlines and a 32-slide limit/,
    /headline_style="keyword"/, /slide_limit=39.*32\.\.128/, /Evidence support and numeric declarations still apply/,
    /Consulting issues are required only for the consulting-decision profile/, /PartSpec\.layout.*show_title=false.*body box/,
    /GraphSpec\.show_title=false.*node\.detail, text_align and heading_bold/, /12px text floor.*reject/,
    /import_slides.*source_deck_id.*reusing matching masters/, /same canvas/,
    /does not support arbitrary native cross-package/, /compile_report.*fixed structured-layout shortcut.*not the best path for exact recreation/,
    /prefer apply_operations with add_part\/add_graph and explicit layouts/, /create_part\/create_graph plus add_elements ONLY as an explicit unmanaged choice/,
    /never automatically fall back.*timeout/, /128 metadata entries.*capacity limits/, /Reduce chunk size for progress and cancellation/,
    /update_graph has no layout field and preserves the existing PartLayout/, /corner_label.*48 Unicode scalars.*default empty/,
    /Set the theme before you add icons/, /parts and graphs go along with a theme.*stay current/,
    /set_accessibility after its target exists.*same apply_operations batch/, /at least 65 seconds.*large document.*300 seconds.*opt-in MCP progress/,
    /Batch update_notes.*set_table_headers.*set_accessibility across slides in one Undo/, /Serialize core-backed AISlide calls/,
    /compile_report section says what its slide is about.*items.*highlight.*part or graph.*asset_id.*agenda/, /_meta.aislide_timing.*handler_elapsed_ms.*core_calls.*core_roundtrip_ms/,
    /disclose substitutions and unmet requirements/,
    /All three venn variants support PartSpec\.layout\.show_title=false/,
    /Keep card text at least 8 slide pixels/, /CONTAINER_CORNER_OVERFLOW and CONTAINER_PADDING.*require preview review/,
    /CONNECTOR_BADGE_OVERLAP is info.*not a visual approval/, /propose guarded edits and inspect before\/after previews/,
    /Choose the information relationship before the layout/, /list\/rows.*list-horizontal\/columns.*list-enumeration\/grid/,
    /recommended.*use_when.*avoid_when/, /Do not assign a different accent color to every item/,
    /do not randomize layouts/, /Legacy preset IDs keep their existing rendering/,
    /node\.label_fit defaults to wrap/, /Group header_color.*@dk1/, /include_diagnostics=true.*bare native Element/,
    /graphDiagnostics bound to the accepted revision\/hash without another core request/, /64 findings within 32 KiB/,
    /GRAPH_LABEL_BORDER_OVERLAP.*GRAPH_LABEL_OVERLAP.*GRAPH_NODE_LABEL_WRAPPED.*GRAPH_NODE_LABEL_SHRINK_LIMIT/,
    /unavailable does not mean no issues/, /on_overlap=error remains fatal/,
    /Prefer explanatory visuals by default/, /Explicit user exclusions override this default/,
    /architecture.*boundaries.*labeled edges/, /concept.*relations/, /native charts.*verified values/,
    /No icons.*only icons/, /No diagrams excludes diagrams, not an otherwise permitted chart/,
    /text-only or no visuals requests suppress/, /no fixed quota/, /no suitable visual/,
  ]) assert.match(text, pattern);
}

test('managed batch MCP progress is opt-in monotonic and stops on completion or cancellation', async context => {
  context.mock.timers.enable({ apis: ['setInterval'] });
  try {
    await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
      const created = await call('create_presentation', { title: 'Synthetic progress' });
      const before = await call('get_document', { deck_id: created.deck_id, history: true });
      const tool = registrations.get('apply_operations');
      const input = tool.config.inputSchema.parse({ deck_id: created.deck_id, expected_revision: 0, expected_hash: before.document.hash, operations: [
        { op: 'add_part', slide_id: 'slide-1', id: 'steps', spec: { version: 1, preset: 'list-horizontal/balanced', title: 'Synthetic', data: { kind: 'items', items: [{ label: 'First' }, { label: 'Next' }] } } },
      ] });
      for (const mode of ['success', 'cancel', 'failure', 'notification-failure', 'no-token']) {
        const controller = new AbortController();
        const started = Promise.withResolvers();
        const pending = Promise.withResolvers();
        const notifications = [];
        fixture.onRequest = async (request, options) => {
          started.resolve();
          options.signal.addEventListener('abort', () => pending.reject(new Error('Operation cancelled')), { once: true });
          await pending.promise;
          return { document: request.document, receipt: null, changes: [] };
        };
        const result = tool.callback(input, {
          signal: controller.signal,
          ...(mode === 'no-token' ? {} : { _meta: { progressToken: 0 } }),
          sendNotification: async notification => {
            notifications.push(structuredClone(notification));
            if (mode === 'notification-failure') throw new Error('Disconnected progress channel');
          },
        });
        await started.promise;
        await new Promise(resolve => setImmediate(resolve));
        context.mock.timers.tick(5000);
        await new Promise(resolve => setImmediate(resolve));
        if (mode === 'no-token') assert.equal(notifications.length, 0);
        else {
          assert.ok(notifications.length >= 2, mode);
          for (const notification of notifications) {
            assert.equal(notification.method, 'notifications/progress');
            assert.equal(notification.params.progressToken, 0);
            assert.equal(notification.params.total, undefined);
            assert.match(notification.params.message, /elapsed|not a completion percentage/i);
            assert.ok(!notification.params.message.includes('Synthetic'));
          }
          assert.ok(notifications[1].params.progress > notifications[0].params.progress);
        }
        if (mode === 'cancel') controller.abort();
        else if (mode === 'failure') pending.reject(new Error('Core operation timed out'));
        else pending.resolve();
        const response = await result;
        assert.equal(Boolean(response.isError), ['cancel', 'failure'].includes(mode));
        const count = notifications.length;
        context.mock.timers.tick(15000);
        await new Promise(resolve => setImmediate(resolve));
        assert.equal(notifications.length, count, 'notifications stop after the request ends');
        fixture.onRequest = undefined;
        assert.deepEqual(await call('get_document', { deck_id: created.deck_id, history: true }), before);
      }
    });
  } finally { context.mock.timers.reset(); }
});

test('accessibility MCP progress stops on cancellation without changing the document', async context => {
  context.mock.timers.enable({ apis: ['setInterval'] });
  try {
    await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
      const { deck_id } = await call('create_presentation', { title: 'Synthetic accessibility' });
      const before = await call('get_document', { deck_id, history: true });
      const started = Promise.withResolvers();
      const pending = Promise.withResolvers();
      const notifications = [];
      const controller = new AbortController();
      fixture.onRequest = async (_request, { signal }) => {
        signal.addEventListener('abort', () => pending.reject(new Error('Operation cancelled')), { once: true });
        started.resolve();
        return pending.promise;
      };
      const tool = registrations.get('apply_operations');
      const input = tool.config.inputSchema.parse(batch('set_accessibility', { deck_id, expected_revision: 0, expected_hash: before.document.hash, slide_id: 'slide-1', element_id: 'diagram', metadata: { description: 'Synthetic diagram' } }));
      const result = tool.callback(input, { signal: controller.signal, _meta: { progressToken: 0 }, sendNotification: async notification => notifications.push(notification) });
      await started.promise;
      await new Promise(resolve => setImmediate(resolve));
      context.mock.timers.tick(5000);
      await new Promise(resolve => setImmediate(resolve));
      const beforeCancel = notifications.length;
      controller.abort();
      assert.equal((await result).isError, true);
      context.mock.timers.tick(10000);
      await new Promise(resolve => setImmediate(resolve));
      assert.ok(beforeCancel >= 2, 'Accessibility authoring must emit opted-in progress');
      assert.equal(notifications.length, beforeCancel);
      assert.ok(notifications.every(notification => notification.params.progressToken === 0 && notification.params.total === undefined));
      fixture.onRequest = undefined;
      assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    });
  } finally { context.mock.timers.reset(); }
});

test('ordinary writes imports and previews emit requested progress and stop after cancellation', async context => {
  context.mock.timers.enable({ apis: ['setInterval'] });
  try {
    await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
      const { deck_id } = await call('create_presentation', { title: 'Private document title' });
      const before = await call('get_document', { deck_id, history: true });
      const { asset_id } = await register(call, { base64: 'UEsDBA==', kind: 'pptx' });
      const cases = [
        ['apply_operations', { deck_id, expected_revision: 0, expected_hash: before.document.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] }],
        ['apply_transaction', { deck_id, expected_revision: 0, operations: [{ op: 'replace', path: '/deck/title', value: 'Private title' }] }],
        ['apply_operations', batch('update_notes', { deck_id, expected_revision: 0, expected_hash: before.document.hash, slide_id: 'slide-1', notes: 'Private notes' })],
        ['open_presentation', { asset_id }],
        ['inspect_file', { asset_id, include: ['masters'] }],
        ['preview_presentation', { deck_id, options: { page_indices: [0] } }],
      ];
      for (const [name, parameters] of cases) {
        const controller = new AbortController(), started = Promise.withResolvers(), pending = Promise.withResolvers(), notifications = [];
        fixture.onRequest = async (_request, { signal }) => {
          signal.addEventListener('abort', () => pending.reject(new Error('Operation cancelled')), { once: true });
          started.resolve(); return pending.promise;
        };
        const tool = registrations.get(name);
        const response = tool.callback(tool.config.inputSchema.parse(parameters), { signal: controller.signal, _meta: { progressToken: 0 }, sendNotification: async notification => notifications.push(notification) });
        await started.promise;
        await new Promise(resolve => setImmediate(resolve));
        context.mock.timers.tick(5000);
        await new Promise(resolve => setImmediate(resolve));
        const count = notifications.length;
        controller.abort();
        assert.equal((await response).isError, true, name);
        assert.ok(count >= 2, `${name} must report opted-in progress`);
        assert.ok(notifications.every(notification => notification.params.progressToken === 0 && notification.params.total === undefined && !JSON.stringify(notification).includes('Private')));
        context.mock.timers.tick(15000);
        await new Promise(resolve => setImmediate(resolve));
        assert.equal(notifications.length, count, `${name} must stop progress`);
        fixture.onRequest = undefined;
        assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
      }
    });
  } finally { context.mock.timers.reset(); }
});

test('managed batch MCP progress send failures do not discard a changed commit', async () => {
  await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
    for (const synchronous of [false, true]) {
      const { deck_id } = await call('create_presentation', { title: 'Synthetic notification failure' });
      const before = await call('get_document', { deck_id, history: true });
      const notificationAttempt = Promise.withResolvers();
      let sent = 0;
      fixture.onRequest = async request => {
        await notificationAttempt.promise;
        const document = structuredClone(request.document);
        document.revision += 1;
        document.hash = 'b'.repeat(64);
        document.deck.slides[0].notes = 'Synthetic committed change';
        return { document, receipt: { document_id: document.id, after_hash: document.hash, inverse: [] } };
      };
      const tool = registrations.get('apply_operations');
      const input = tool.config.inputSchema.parse({ deck_id, expected_revision: 0, expected_hash: before.document.hash, operations: [
        { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: { version: 1, preset: 'list-horizontal/balanced', title: 'Synthetic', data: { kind: 'items', items: [{ label: 'Check' }, { label: 'Act' }] } } },
      ] });
      const response = await tool.callback(input, { signal: new AbortController().signal, _meta: { progressToken: 'changed' }, sendNotification: () => {
        sent += 1; notificationAttempt.resolve();
        if (synchronous) throw new Error('Synchronous notification failure');
        return Promise.reject(new Error('Rejected notification'));
      } });
      assert.equal(Boolean(response.isError), false);
      assert.equal(sent, 1);
      fixture.onRequest = undefined;
      const after = await call('get_document', { deck_id, history: true });
      assert.equal(after.document.revision, 1);
      assert.equal(after.document.deck.slides[0].notes, 'Synthetic committed change');
      assert.equal(after.past.length, 1);
    }
  });
});

function assertGuidedFeedbackSchema(schema) {
  const input = schema.properties.input;
  const authoring = input.properties.authoring.anyOf.find(branch => branch.type === 'object');
  const limit = authoring.properties.slide_limit.anyOf.find(branch => branch.type === 'integer');
  const headline = authoring.properties.headline_style.anyOf.find(branch => branch.type === 'string');
  const notes = authoring.properties.ledger_notes.anyOf.find(branch => branch.type === 'string');
  assert.equal(input.properties.slides.maxItems, 128);
  assert.equal(limit.minimum, 32);
  assert.equal(limit.maximum, 128);
  assert.deepEqual(headline.enum, ['sentence', 'keyword']);
  assert.deepEqual(notes.enum, ['full', 'summary', 'none']);
}

test('feedback MCP stub discovery shares reasoned authoring choices without core calls', async () => {
  await feedbackMcpFixture(async ({ registrations, resources, prompts, calls }) => {
    assertFeedbackWorkflow(await prompts.get('author_presentation').callback(), await resources.get('aislide://authoring/workflow').callback());
    assert.match(registrations.get('create_guided_presentation').config.description, /32 slides.*headline_style="keyword".*32\.\.128.*Evidence and numeric checks/);
    assert.match(registrations.get('create_guided_presentation').config.description, /ledger_notes.*full.*summary.*none.*Custom XML/);
    assert.match(registrations.get('compile_report').config.description, /fixed structured layouts.*exact recreation/);
    assert.equal(calls.length, 0);
  });
});

test('feedback MCP stub schemas expose bounded typed authoring and source handles', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call }) => {
    for (const name of ['apply_operations', 'import_slides']) {
      const tool = registrations.get(name);
      assert.ok(tool, name);
      assert.equal(tool.config.annotations.openWorldHint, false);
      assert.equal(tool.config.annotations.readOnlyHint, false);
      assert.equal(z.toJSONSchema(tool.config.inputSchema, { io: 'input' }).additionalProperties, false);
    }
    const { deck_id } = await call('create_presentation', { title: 'Synthetic target' });
    const source = await call('create_presentation', { title: 'Synthetic source' });
    const frame = { x: 0, y: 0, width: 200, height: 100 };
    const text = { type: 'text', id: 'text', ...frame, text: 'Synthetic', font_size: 24, color: '@dk1', bold: false };
    const operations = [
      { op: 'add_elements', slide_id: 'slide-1', elements: [text] },
      { op: 'set_frame', slide_id: 'slide-1', id: 'text', frame },
      { op: 'set_text_style', slide_id: 'slide-1', ids: ['text'], style: { bold: false } },
      { op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' },
      { op: 'set_connector', slide_id: 'slide-1', id: 'edge', connector: { color: '@dk1', stroke_width: 2, arrow: true } },
      { op: 'set_picture_crop', slide_id: 'slide-1', id: 'image', crop: { left: 0.1 } },
      { op: 'set_hyperlink', slide_id: 'slide-1', id: 'text', link: null },
      { op: 'set_shape_adjustment', slide_id: 'slide-1', id: 'shape', adjustment: { name: 'adj', value: 25000 } },
      { op: 'add_picture', slide_id: 'slide-1', id: 'image', base64: 'c3ludGhldGlj', mime_type: 'image/png', alt: 'Synthetic', frame },
    ];
    const guarded = { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations };
    const { inputSchema } = registrations.get('apply_operations').config;
    assert.deepEqual(inputSchema.parse(guarded), guarded);
    for (const change of [{ operations: [] }, { operations: Array(129).fill(operations[3]) }, { expected_revision: -1 }, { expected_hash: 'invalid' }, { shell: 'no' }, { operations: [{ op: 'replace', path: '/deck', value: {} }] }]) {
      assert.equal(inputSchema.safeParse({ ...guarded, ...change }).success, false, JSON.stringify(change).slice(0, 100));
    }
    for (const operation of [
      { ...operations[0], elements: [{ ...text, unknown: true }] },
      { ...operations[0], elements: [] },
      { ...operations[1], frame: { ...frame, width: 0 } },
      { ...operations[1], frame: { ...frame, x: Infinity } },
      { ...operations[2], ids: ['text', 'text'] },
      { ...operations[2], style: {} },
      { ...operations[2], style: { bold: null } },
      { ...operations[4], connector: { ...operations[4].connector, path: 'no' } },
      { ...operations[5], crop: { left: 2 } },
      { ...operations[6], link: undefined },
      { ...operations[7], adjustment: { name: 'unsupported', value: 2 } },
      { ...operations[8], mime_type: 'image/svg+xml' },
    ]) assert.equal(inputSchema.safeParse({ ...guarded, operations: [operation] }).success, false, operation.op);
    const beforeCalls = calls.length;
    const updated = await call('apply_operations', guarded);
    assert.equal(updated.revision, 1);
    assert.equal(calls.length, beforeCalls + 1);
    assert.deepEqual(calls.at(-1).request.operations, operations);
    assert.equal(calls.at(-1).request.op, 'apply_operations');
    assert.equal((await call('get_document', { deck_id, history: true })).past.length, 1);
    const sourceBefore = await call('get_document', { deck_id: source.deck_id, history: true });
    const importInput = { deck_id, expected_revision: 1, expected_hash: 'b'.repeat(64), source_deck_id: source.deck_id, source_slide_ids: ['slide-1'], prefix: 'copy', after: null };
    const importSchema = registrations.get('import_slides').config.inputSchema;
    for (const change of [{ source: sourceBefore.document }, { path: 'source.pptx' }, { prefix: '../copy' }, { prefix: 'x'.repeat(25) }, { source_slide_ids: [] }, { source_slide_ids: ['slide-1', 'slide-1'] }, { source_deck_id: 'invalid' }]) assert.equal(importSchema.safeParse({ ...importInput, ...change }).success, false);
    await call('import_slides', importInput);
    assert.deepEqual(calls.at(-1).request.source, sourceBefore.document);
    assert.equal('source_deck_id' in calls.at(-1).request, false);
    assert.deepEqual(await call('get_document', { deck_id: source.deck_id, history: true }), sourceBefore);
    const unknown = { ...importInput, expected_revision: 2, source_deck_id: randomUUID() };
    const count = calls.length;
    await assert.rejects(() => call('import_slides', unknown), /Unknown deck handle/);
    assert.equal(calls.length, count);
  });
});

test('issue72 every deck-creating tool reports the same open-deck limit and how to free a slot', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    fixture.onRequest = request => ({ limits: { request_bytes: 100663296 }, op: request.op });
    const { limits } = await call('authoring_capabilities', { topic: 'limits' });
    assert.deepEqual(limits, { op: 'authoring_capabilities', request_bytes: 100663296, open_decks: 8 }, 'the core limits stay and the open-deck limit joins them');
    fixture.onRequest = undefined;
    const empty = await call('get_deck_summary');
    assert.equal(empty.max_decks, 8);
    assert.equal(empty.decks.length, 0);
    for (const name of ['get_deck_summary', 'close_deck', 'authoring_capabilities']) assert.match(registrations.get(name).config.description, /\b8\b|max_decks|open_decks/, name);
    assert.match(registrations.get('import_slides').config.description, /close_source_deck/);

    const handles = [];
    for (let index = 1; index <= 8; index += 1) handles.push((await call('create_presentation', { title: `Synthetic ${index}` })).deck_id);
    assert.equal((await call('get_deck_summary')).decks.length, 8);

    const report = { title: 'Synthetic', subtitle: '', period: '', source: 'Synthetic fixture', sections: [{ title: 'Statement', layout: 'statement', body: ['Synthetic'] }] };
    const mapping = { title: 'Synthetic', period: 'Synthetic', table_index: 0, category_column: 0, value_columns: [1], row_start: 0, row_count: 1, chart_kind: 'column' };
    const [{ asset_id: file }, { asset_id: template }] = [await register(call, { base64: 'UEs=', kind: 'pptx' }), await register(call, { base64: 'UEsD', kind: 'potx' })];
    const attempts = {
      create_presentation: { title: 'Synthetic 9' },
      create_guided_presentation: { input: guidedExamples()[0] },
      generate_report: { prompt: 'Synthetic', slide_count: 3 },
      compile_report: { report },
      compile_data_report: { source_id: randomUUID(), mapping },
      open_presentation: { asset_id: file },
      'open_presentation with a template': { asset_id: template },
      recover_presentation: { document_json: '{}' },
    };
    const message = 'At most 8 open decks per session (8 open). Use get_deck_summary to find handles you no longer need and close_deck to release one; export unsaved work first.';
    const requests = calls.length;
    for (const [name, input] of Object.entries(attempts)) {
      const tool = registrations.get(name.split(' ')[0]);
      assert.equal(tool.config.inputSchema.safeParse(input).success, true, `${name}: a valid input leaves the limit as the only reason to fail`);
      const result = await tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
      assert.equal(result.isError, true, name);
      assert.equal(result.content[0].text, message, name);
    }
    assert.equal(calls.length, requests, 'the limit is checked before any core request');
    assert.equal((await call('get_deck_summary')).decks.length, 8);

    await call('close_deck', { deck_id: handles[0] });
    assert.equal((await call('get_deck_summary')).decks.length, 7);
    await call('create_presentation', { title: 'Synthetic 10' });
    assert.equal((await call('get_deck_summary')).decks.length, 8);
  });
});

test('issue72 import_slides releases its source deck only when asked, after a successful import', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const target = (await call('create_presentation', { title: 'Synthetic target' })).deck_id;
    const sources = [];
    for (let index = 1; index <= 7; index += 1) sources.push((await call('create_presentation', { title: `Synthetic part ${index}` })).deck_id);
    await assert.rejects(() => call('create_presentation', { title: 'Synthetic blocked' }), /At most 8 open decks per session \(8 open\)/);

    const guard = (revision, hash) => ({ deck_id: target, expected_revision: revision, expected_hash: hash, source_slide_ids: ['slide-1'] });
    const schema = registrations.get('import_slides').config.inputSchema;
    const input = { ...guard(0, 'a'.repeat(64)), source_deck_id: sources[0], prefix: 'one' };
    for (const close_source_deck of ['yes', 1, null]) assert.equal(schema.safeParse({ ...input, close_source_deck }).success, false, String(close_source_deck));
    assert.equal(schema.safeParse({ ...input, close_source_deck: false }).success, true);

    const kept = await call('import_slides', { ...input, close_source_deck: false });
    assert.equal('closed_source_deck' in kept, false);
    assert.equal((await call('get_deck_summary')).decks.length, 8, 'the source stays open unless the caller asks');

    const merged = await call('import_slides', { ...guard(1, 'b'.repeat(64)), source_deck_id: sources[1], prefix: 'two', close_source_deck: true });
    assert.equal(merged.closed_source_deck, sources[1]);
    assert.equal(merged.revision, 2);
    assert.equal('close_source_deck' in calls.at(-1).request, false, 'the option is not forwarded to core');
    const listed = await call('get_deck_summary');
    assert.deepEqual(listed.decks.map(deck => deck.deck_id).sort(), [target, ...sources.filter(id => id !== sources[1])].sort());
    assert.equal(listed.decks.find(deck => deck.deck_id === target).last_operation.name, 'import_slides');
    await assert.rejects(() => call('get_document', { deck_id: sources[1], history: true }), /Unknown deck handle/);
    await call('create_presentation', { title: 'Synthetic fits again' });

    // Neither a same-deck import nor a failed one closes anything.
    const before = calls.length;
    await assert.rejects(() => call('import_slides', { ...guard(2, 'b'.repeat(64)), source_deck_id: target, prefix: 'self', close_source_deck: true }), /close_source_deck needs a source deck other than the target/);
    assert.equal(calls.length, before);
    fixture.onRequest = async () => { throw new Error('Synthetic import failure'); };
    await assert.rejects(() => call('import_slides', { ...guard(2, 'b'.repeat(64)), source_deck_id: sources[2], prefix: 'three', close_source_deck: true }), /Synthetic import failure/);
    fixture.onRequest = undefined;
    const remaining = (await call('get_deck_summary')).decks.map(deck => deck.deck_id);
    assert.ok(remaining.includes(target) && remaining.includes(sources[2]));
    assert.equal(remaining.length, 8);
  });
});

test('issue71 search_text documents max_matches and returns the core result with truncated', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic search' });
    const hit = { path: '/slides/0/elements/0/text', start: 6, end: 10, expected: 'page 1 / 5', snippet: 'page 1 / 5' };
    fixture.onRequest = request => request.op === 'search_text' ? { matches: [hit], truncated: true } : { ready: true };
    const found = await call('search_text', { deck_id, options: { query: ' / 5', max_matches: 1 } });
    assert.deepEqual(found, { matches: [hit], truncated: true });
    assert.deepEqual(calls.at(-1).request.options, { query: ' / 5', max_matches: 1 });
    const tool = registrations.get('search_text');
    assert.match(tool.config.description, /\{matches, truncated\}.*truncated=true when more exist/);
    const published = z.toJSONSchema(tool.config.inputSchema, { io: 'input' });
    assert.match(published.properties.options.properties.max_matches.description, /default 100.*truncated=true.*replace_all fails with a Limit error/);
    assert.equal(published.properties.options.properties.max_matches.maximum, 1024);
    assert.match(registrations.get('replace_text').config.description, /replace_all fails with a Limit error.*never replaces a prefix/);
  });
});

test('managed batch MCP stub accepts strict parts and graphs with one guarded request', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic managed batch' });
    const layout = { x: 64, y: 120, width: 1152, height: 512, show_title: false };
    const part = { version: 1, preset: 'matrix-basic', title: 'Synthetic', data: { kind: 'matrix', corner_label: 'Criterion', rows: ['First', 'Second'], columns: ['A', 'B'], cells: [['a', 'b'], ['c', 'd']] }, layout };
    const graph = { version: 1, title: 'Synthetic', show_title: false, nodes: [{ id: 'node', label: 'Heading', detail: 'Detail', x: 0, y: 0 }] };
    const operations = [
      { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: part },
      { op: 'update_part', slide_id: 'slide-1', id: 'part', spec: part },
      { op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec: graph, layout },
      { op: 'update_graph', slide_id: 'slide-1', id: 'graph', spec: graph },
    ];
    const guarded = { deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations };
    const schema = registrations.get('apply_operations').config.inputSchema;
    assert.deepEqual(schema.parse(guarded), guarded);
    const published = z.toJSONSchema(schema, { io: 'input' });
    assert.equal(published.properties.operations.items.oneOf.length, 23);
    for (const operation of operations) {
      assert.equal(schema.safeParse({ ...guarded, operations: [operation] }).success, true);
      assert.equal(schema.safeParse({ ...guarded, operations: [{ ...operation, unknown: true }] }).success, false);
      assert.equal(schema.safeParse({ ...guarded, operations: [{ ...operation, spec: { ...operation.spec, unknown: true } }] }).success, false);
      assert.equal(schema.safeParse({ ...guarded, operations: [{ ...operation, id: 'x'.repeat(41) }] }).success, false);
    }
    assert.equal(schema.safeParse({ ...guarded, operations: Array(128).fill(operations[0]) }).success, true);
    for (const invalid of [[], Array(129).fill(operations[0]),
      [{ ...operations[0], layout }],
      [{ ...operations[0], spec: { ...part, data: { ...part.data, unknown: true } } }],
      [{ ...operations[0], spec: { ...part, data: { ...part.data, corner_label: null } } }],
      [{ ...operations[0], spec: { ...part, data: { ...part.data, corner_label: 'x'.repeat(49) } } }],
      [{ ...operations[2], layout: { ...layout, width: 0 } }],
      [{ ...operations[2], layout: { ...layout, unknown: true } }],
      [{ ...operations[2], spec: { ...graph, nodes: [{ ...graph.nodes[0], unknown: true }] } }],
      [{ ...operations[2], spec: { ...graph, nodes: [{ ...graph.nodes[0], icon: { base64: 'c3ludGhldGlj', mime_type: 'image/png', unknown: true } }] } }],
      [{ ...operations[2], spec: { ...graph, edges: [{ id: 'edge', source: 'node', target: 'node', unknown: true }] } }],
      [{ ...operations[2], spec: { ...graph, groups: [{ id: 'region', label: 'Region', x: 0, y: 0, width: 500, height: 300, unknown: true }] } }],
      [{ ...operations[3], layout }],
    ]) assert.equal(schema.safeParse({ ...guarded, operations: invalid }).success, false);
    for (const value of [undefined, null]) {
      const operation = { ...operations[2], layout: value };
      assert.deepEqual(schema.parse({ ...guarded, operations: [operation] }).operations, [operation]);
    }
    const count = calls.length;
    const changed = await call('apply_operations', guarded);
    assert.equal(changed.revision, 1);
    assert.equal(calls.length, count + 1);
    assert.deepEqual(calls.at(-1).request.operations, operations);
    assert.equal(calls.at(-1).request.op, 'apply_operations');
    assert.equal((await call('get_document', { deck_id, history: true })).past.length, 1);
  });
});

test('managed batch MCP stub failures cancellation busy and no-op retain state without fallback', { timeout: 10000 }, async () => {
  await feedbackMcpFixture(async ({ calls, call, fixture }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic guarded batch' });
    const before = await call('get_document', { deck_id, history: true });
    const part = { version: 1, preset: 'list-horizontal/balanced', title: 'Synthetic', data: { kind: 'items', items: [{ label: 'First' }, { label: 'Second' }] } };
    const operations = [
      { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: part },
      { op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec: { version: 1, title: 'Synthetic', nodes: [{ id: 'node', label: 'Node', x: 0, y: 88 }] } },
    ];
    const input = { deck_id, expected_revision: before.document.revision, expected_hash: before.document.hash, operations };
    for (const mode of ['failure', 'timeout', 'late-cancel', 'early-cancel']) {
      const controller = new AbortController();
      const count = calls.length;
      fixture.onRequest = (request, options) => {
        assert.equal(request.op, 'apply_operations');
        assert.deepEqual(request.operations, operations);
        assert.equal(options.signal, controller.signal);
        if (mode === 'failure') throw new Error('Core rejected stale metadata');
        if (mode === 'timeout') throw new Error('Core request timed out');
        controller.abort();
        return { document: { ...request.document, revision: 1, hash: 'b'.repeat(64), parts: [{ spec: part }] }, receipt: { inverse: [] } };
      };
      if (mode === 'early-cancel') controller.abort();
      await assert.rejects(() => call('apply_operations', input, controller.signal), /cancelled|stale|timed out/i);
      assert.equal(calls.length, count + (mode === 'early-cancel' ? 0 : 1));
      assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    }
    let release;
    let started;
    const entered = new Promise(resolve => { started = resolve; });
    fixture.onRequest = request => new Promise(resolve => { release = () => resolve({ document: request.document, receipt: null }); started(); });
    const pending = call('apply_operations', input);
    try {
      await entered;
      const count = calls.length;
      await assert.rejects(() => call('apply_operations', input), /busy.*in progress/i);
      assert.equal(calls.length, count);
      assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    } finally { release(); await pending; }
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    fixture.onRequest = request => ({ document: request.document, receipt: null });
    const noop = await call('apply_operations', { ...input, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
    assert.equal(noop.can_undo, false);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
  }, ['--busy-timeout-ms', '0']);
});

test('managed batch MCP stub matrix corner labels share Unicode bounds and defaults across tools', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic matrix contracts' });
    const base = { version: 1, preset: 'matrix/balanced', title: 'Synthetic', data: { kind: 'matrix', rows: ['First', 'Second'], columns: ['A', 'B'], cells: [['a', 'b'], ['c', 'd']] } };
    const published = z.toJSONSchema(registrations.get('create_part').config.inputSchema, { io: 'input' });
    const matrixSchema = published.properties.spec.properties.data.oneOf.find(variant => variant.properties.kind.const === 'matrix');
    assert.equal(matrixSchema.properties.corner_label.maxLength, 48);
    assert.equal(matrixSchema.required.includes('corner_label'), false);
    const guided = structuredClone(guidedExamples()[0]);
    const count = calls.length;
    for (const variant of ['balanced', 'focus', 'labeled']) {
      const spec = { ...base, preset: `matrix/${variant}` };
      const inputs = [
        ['create_part', part => ({ id: 'part', spec: part })],
        ...['add_part', 'update_part'].map(op => ['apply_operations', part => ({ deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), operations: [{ op, slide_id: 'slide-1', id: 'part', spec: part }] })]),
        ...['validate_guided_presentation', 'create_guided_presentation'].map(name => [name, part => ({ input: { ...guided, slides: [{ ...guided.slides[0], part }] } })]),
      ];
      for (const [name, input] of inputs) {
        const schema = registrations.get(name).config.inputSchema;
        assert.deepEqual(schema.parse(input(spec)), input(spec), `${name}: omitted defaults must reach core unchanged`);
        for (const corner_label of ['', 'Criterion', 'x'.repeat(48), '\u{20000}'.repeat(48)]) {
          const value = input({ ...spec, data: { ...spec.data, corner_label } });
          assert.deepEqual(schema.parse(value), value, name);
        }
        for (const corner_label of ['x'.repeat(49), '\u{20000}'.repeat(49), null, 3]) {
          assert.equal(schema.safeParse(input({ ...spec, data: { ...spec.data, corner_label } })).success, false, name);
        }
      }
    }
    assert.equal(calls.length, count);
    for (const name of ['add_graph', 'update_graph']) {
      const schema = editSchema(registrations, name);
      const spec = { version: 1, title: 'Legacy', nodes: [{ id: 'node', label: 'Node', x: 0, y: 88 }] };
      const input = { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'graph', spec };
      assert.deepEqual(schema.safeParse(input).data, batch(name, input));
      assert.equal(schema.safeParse({ ...input, layout: null }).success, name === 'add_graph', name);
      assert.equal(schema.safeParse({ ...input, expected_revision: undefined }).success, false, name);
    }
  });
});

test('feedback MCP stub guided graph and part schemas preserve optional field semantics', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call }) => {
    const graph = { version: 1, title: 'Synthetic', show_title: false, nodes: [{ id: 'node', label: 'Heading', label_fit: 'shrink', detail: '\u{20000}'.repeat(240), detail_font_size: 12, text_align: 'left', heading_bold: false, font_size: 18, x: 0, y: 0, height: 512 }], groups: [{ id: 'region', label: 'Region', x: 0, y: 0, width: 1152, height: 512, header_color: '@accent2' }] };
    await call('create_graph', { id: 'graph', spec: graph });
    assert.deepEqual(calls.at(-1).request.spec, graph);
    const graphSchema = registrations.get('create_graph').config.inputSchema;
    for (const changes of [{ detail: ' ' }, { detail: 'x'.repeat(241) }, { detail_font_size: 41 }, { text_align: 'justify' }, { unknown: true }]) {
      assert.equal(graphSchema.safeParse({ id: 'graph', spec: { ...graph, nodes: [{ ...graph.nodes[0], ...changes }] } }).success, false);
    }
    const change = { deck_id: randomUUID(), expected_revision: 0, slide_id: 'slide-1', id: 'graph', operations: [{ op: 'put_node', node: graph.nodes[0] }, { op: 'put_group', group: { id: 'region', label: 'Region', x: 0, y: 0, width: 1152, height: 512 } }] };
    assert.deepEqual(registrations.get('apply_graph').config.inputSchema.parse(change), change);
    const legacy = { version: 1, title: 'Legacy', nodes: [{ id: 'node', label: 'Legacy', x: 0, y: 88 }] };
    await call('create_graph', { id: 'legacy', spec: legacy });
    assert.deepEqual(calls.at(-1).request.spec, legacy);
    const part = { version: 1, preset: 'process-basic', title: 'Synthetic', data: { kind: 'items', items: [{ label: 'First' }, { label: 'Second' }] }, layout: { x: 20, y: 30, width: 600, height: 300, show_title: false } };
    await call('create_part', { id: 'part', spec: part });
    assert.deepEqual(calls.at(-1).request.spec, part);
    const partSchema = registrations.get('create_part').config.inputSchema;
    for (const layout of [{ ...part.layout, width: 0 }, { ...part.layout, x: 4097 }, { ...part.layout, font_size: 12 }]) assert.equal(partSchema.safeParse({ id: 'part', spec: { ...part, layout } }).success, false);
    const input = structuredClone(guidedExamples()[0]);
    input.slides[0].part = { version: 1, preset: 'diagram/custom', title: '', data: { kind: 'diagram', graph } };
    const evidenceIds = Array.from({ length: 16 }, (_, index) => `evidence-${index}`);
    input.slides[0].support = [{ clause: 'Synthetic', body_paths: ['/data/items/0'], evidence_ids: evidenceIds }];
    input.authoring = { headline_style: 'keyword', slide_limit: 128 };
    input.slides = Array.from({ length: 128 }, (_, index) => ({ ...input.slides[0], id: `slide-${index}` }));
    await call('validate_guided_presentation', { input });
    assert.deepEqual(calls.at(-1).request.input.slides[0].part.data.graph, graph);
    assert.deepEqual(calls.at(-1).request.input.authoring, { headline_style: 'keyword', slide_limit: 128 });
    const guidedSchema = registrations.get('validate_guided_presentation').config.inputSchema;
    for (const name of ['validate_guided_presentation', 'create_guided_presentation']) {
      assert.ok(registrations.get(name).config.inputSchema.safeParse({ input }).success);
      assertGuidedFeedbackSchema(z.toJSONSchema(registrations.get(name).config.inputSchema, { io: 'input' }));
    }
    for (const authoring of [{ slide_limit: 31 }, { slide_limit: 129 }, { slide_limit: 32.5 }, { headline_style: 'freeform' }, { headline_style: 'keyword', unknown: true }]) assert.equal(guidedSchema.safeParse({ input: { ...input, authoring } }).success, false);
    assert.equal(guidedSchema.safeParse({ input: { ...input, slides: [...input.slides, input.slides[0]] } }).success, false);
  });
});

test('feedback MCP stub complete elements and the operations of one object retain strict nested types', async () => {
  await feedbackMcpFixture(async ({ registrations, calls, call }) => {
    const { deck_id } = await call('create_presentation', { title: 'Synthetic elements' });
    const frame = { x: 20, y: 20, width: 300, height: 150 };
    const text = { id: 'text', type: 'text', ...frame, text: 'Synthetic', font_size: 24, color: '@dk1', bold: false, format: { paragraphs: [{ runs: [{ text: 'Synthetic', style: { italic: true, color: '@accent1' } }], alignment: 'right' }] } };
    const elements = [
      text,
      { id: 'rect', type: 'rect', ...frame, fill: '@accent1', visual: { opacity: 0.5 } },
      { id: 'polygon', type: 'polygon', ...frame, points: [[0, 0], [1, 0], [0, 1]], fill: 'none', stroke: '@dk1', stroke_width: 1 },
      { ...text, id: 'shape', type: 'shape', preset: 'roundRect', fill: '@lt1', stroke: '@dk1', stroke_width: 1, rotation: 0, visual: { adjustments: [{ name: 'adj', value: 25000 }] } },
      { id: 'table', type: 'table', ...frame, rows: [['Synthetic']], font_size: 20, format: { cells: [{ row: 0, column: 0, style: { fill: '@lt1', text_style: { bold: true } } }] } },
      { id: 'chart', type: 'chart', ...frame, kind: 'column', categories: ['Synthetic'], series: [{ name: 'Synthetic', values: [1], color: '@accent1' }] },
      { id: 'picture', type: 'picture', ...frame, base64: 'c3ludGhldGlj', mime_type: 'image/png', alt: 'Synthetic', crop: { left: 0 } },
      { id: 'edge', type: 'connector', ...frame, color: '@dk1', stroke_width: 1, arrow: true, start: { element_id: 'rect', site: 0 }, routing: { points: [[0, 0], [1, 1]] } },
      { id: 'group', type: 'group', ...frame, view_width: 300, view_height: 150, children: [{ ...text, id: 'child' }] },
    ];
    const schema = editSchema(registrations, 'add_elements');
    const guarded = { deck_id, expected_revision: 0, slide_id: 'slide-1', elements };
    assert.deepEqual(schema.safeParse(guarded).data, batch('add_elements', guarded));
    const invalid = structuredClone(guarded);
    invalid.elements[8].children[0].format.paragraphs[0].runs[0].style.execute = 'no';
    assert.equal(schema.safeParse(invalid).success, false);
    assert.equal(schema.safeParse({ ...guarded, elements: Array(129).fill(text) }).success, false);
    const operations = [
      ['add_elements', { elements }],
      ['set_frame', { id: 'rect', frame }],
      ['set_text_style', { ids: ['text'], style: { italic: false } }],
      ['set_slide_background', { color: 'FFFFFF' }],
      ['set_connector', { id: 'edge', connector: { color: '@dk1', stroke_width: 1, arrow: false, start: null, end: null, routing: null } }],
      ['set_picture_crop', { id: 'picture', crop: { top: 0.1 } }],
      ['set_hyperlink', { id: 'text', link: 'https://example.com' }],
      ['set_shape_adjustment', { id: 'shape', adjustment: { name: 'adj', value: 10000 } }],
      ['add_picture', { id: 'new-picture', base64: 'c3ludGhldGlj', mime_type: 'image/png', alt: 'Synthetic', frame, crop: { top: 0 } }],
    ];
    for (const [index, [name, input]] of operations.entries()) {
      const count = calls.length;
      await edit(call, name, { deck_id, expected_revision: index, slide_id: 'slide-1', ...input });
      assert.equal(calls.length, count + 1, name);
      assert.equal(calls.at(-1).request.op, 'apply_operations');
      assert.deepEqual(calls.at(-1).request.operations, [{ ...input, op: name, slide_id: 'slide-1' }]);
    }
    await edit(call, 'add_picture', { deck_id, expected_revision: 9, slide_id: 'slide-1', id: 'unplaced', base64: 'c3ludGhldGlj', mime_type: 'image/png', alt: 'Synthetic' });
    assert.equal(calls.at(-1).request.operations[0].frame, undefined);
    assert.equal(schema.safeParse({ ...guarded, expected_revision: undefined }).success, false, 'the revision is never optional');
    const count = calls.length;
    await assert.rejects(() => edit(call, 'set_slide_background', { deck_id, expected_revision: 0, slide_id: 'slide-1', color: 'FFFFFF' }), /Revision conflict/);
    assert.equal(calls.length, count);
  });
});

test('managed batch MCP live 39 slides and 21 managed roots retain metadata through native updates and Undo', { timeout: 360000 }, async context => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-managed-batch-mcp-'));
  const client = new Client({ name: 'managed-batch-transport-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const requests = [];
  const progressEvents = [];
  const request = async (name, args = {}) => {
    requests.push(name);
    return client.callTool({ name, arguments: args }, undefined, { signal: context.signal, timeout: 320000, resetTimeoutOnProgress: true, maxTotalTimeout: 320000, onprogress: progress => progressEvents.push({ tool: name, ...progress }) });
  };
  const call = async (name, args = {}) => {
    const result = await request(name, args);
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content).slice(0, 2000)}`);
    return JSON.parse(result.content.find(content => content.type === 'text').text);
  };
  const guard = (deck_id, document) => ({ deck_id, expected_revision: document.revision, expected_hash: document.hash });
  const frameOf = ({ x, y, width, height }) => ({ x, y, width, height });
  const elementsOf = elements => elements.flatMap(element => [element, ...(element.type === 'group' ? elementsOf(element.children) : [])]);
  const assertManaged = document => {
    assert.equal(document.deck.slides.length, 39);
    assert.equal(new Set(document.deck.slides.map(slide => slide.id)).size, 39);
    assert.equal(document.parts.length, 21);
    assert.ok(document.parts.every(part => part.stale === false));
    assert.equal(new Set(document.parts.map(part => `${part.slide_id}/${part.element_id}`)).size, 21);
    const elements = document.deck.slides.flatMap(slide => elementsOf(slide.elements));
    assert.equal(new Set(elements.map(element => element.id)).size, elements.length);
    for (const part of document.parts) {
      const root = document.deck.slides.find(slide => slide.id === part.slide_id).elements.find(element => element.id === part.element_id);
      assert.ok(root, part.element_id);
      assert.equal(root.type, 'group');
      assert.ok(root.x >= 0 && root.y >= 0 && root.x + root.width <= 1280 && root.y + root.height <= 720);
      assert.deepEqual(frameOf(root), frameOf(part.spec.layout));
      if (part.spec.data.kind === 'matrix') {
        assert.equal(part.spec.data.corner_label, 'Criterion');
        assert.ok(elementsOf([root]).some(element => element.text === 'Criterion' || element.rows?.[0]?.[0] === 'Criterion'));
      }
    }
  };
  try {
    await client.connect(transport);
    const tools = (await client.listTools()).tools;
    assert.equal(new Set(tools.map(tool => tool.name)).size, tools.length);
    const batchSchema = tools.find(tool => tool.name === 'apply_operations').inputSchema;
    const items = resolveSchemaRef(batchSchema, resolveSchemaRef(batchSchema, batchSchema.properties.operations).items);
    const variants = items.oneOf ?? items.anyOf;
    const operations = variants.map(variant => resolveSchemaRef(batchSchema, resolveSchemaRef(batchSchema, variant).properties.op).const).sort();
    assert.equal(operations.length, 23);
    for (const name of ['set_surface', 'set_effects', 'update_chart', 'remove_elements']) assert.ok(operations.includes(name));
    const topics = await call('authoring_capabilities');
    assert.deepEqual(Object.keys(topics), ['limits', 'shapes', 'fields', 'models']);
    for (const topic of Object.keys(topics)) assert.deepEqual(await call('authoring_capabilities', { topic }), { [topic]: topics[topic] });
    assert.equal(topics.limits.typed_authoring.batch_limit, 128);
    assert.equal(topics.limits.typed_authoring.one_undo, true);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic managed assembly' });
    const initial = await call('get_document', { deck_id });
    // The core names all operations that it has when it is asked for one that it does not have.
    const [, ...known] = await requestCore({ op: 'apply_operations', document: initial, expected_revision: 0, expected_hash: initial.hash, operations: [{ op: 'none' }] }).catch(({ message }) => message.match(/(?<=`)\w+(?=`)/g));
    assert.deepEqual(known.sort(), operations);
    await call('edit_slides', { deck_id, expected_revision: initial.revision, operations: Array.from({ length: 38 }, (_, index) => ({ op: 'insert', id: `managed-slide-${index + 2}`, title: `Synthetic ${index + 2}` })) });
    const blank = await call('get_document', { deck_id });
    assert.equal(blank.deck.slides.length, 39);
    assert.ok(blank.deck.slides.every(slide => slide.elements.length === 0));
    const sourceBytes = Buffer.from('Synthetic evidence for the managed-batch test.');
    const ingested = await call('ingest_source', { name: 'synthetic.txt', format: 'text', base64: sourceBytes.toString('base64') });
    await call('apply_transaction', { deck_id, expected_revision: blank.revision, operations: [{ op: 'add', path: '/sources/-', value: ingested.source }] });
    await call('close_asset', { source_id: ingested.source_id });
    const before = await call('get_document', { deck_id, history: true });
    const catalog = await call('part_catalog', { detail: 'full' });
    const presetIds = [
      ...['balanced', 'focus', 'labeled'].map(variant => `matrix/${variant}`),
      ...['set', 'list-set', 'list-enumeration', 'list-horizontal', 'vertical-bar-graph', 'horizontal-bar-graph', 'line-graph', 'pie-chart', 'tree', 'flow', 'vertical-flow', 'cycle', 'before-after', 'layer'].map(category => `${category}/balanced`),
    ];
    assert.equal(presetIds.length, 17);
    const layout = { x: 64, y: 144, width: 1152, height: 512, show_title: false };
    const batch = presetIds.map((preset, index) => {
      const entry = catalog.presets.find(entry => entry.id === preset);
      assert.ok(entry, preset);
      const spec = { ...structuredClone(entry.example), layout: { ...layout, show_title: entry.example.data.kind === 'chart' } };
      if (spec.data.kind === 'matrix') spec.data.corner_label = 'Criterion';
      return { op: 'add_part', slide_id: before.document.deck.slides[index].id, id: `managed-part-${index}`, spec };
    });
    for (let index = 0; index < 4; index += 1) batch.push({
      op: 'add_graph', slide_id: before.document.deck.slides[index + 17].id, id: `managed-graph-${index}`, layout,
      spec: { version: 1, title: `Synthetic graph ${index}`, show_title: false, nodes: [
        { id: 'source', label: 'Source', detail: 'Synthetic input', x: 40, y: 60, width: 280, height: 120 },
        { id: 'target', label: 'Target', detail: 'Synthetic output', x: 600, y: 60, width: 280, height: 120 },
      ], edges: [{ id: 'flow', source: 'source', target: 'target', source_port: 'right', target_port: 'left', route: 'straight', arrow: true }] },
    });
    assert.equal(batch.length, 21);
    assert.ok(Buffer.byteLength(JSON.stringify(batch)) < 64 * 1024);
    const requestCount = requests.length;
    const progressCount = progressEvents.length;
    const added = await call('apply_operations', { ...guard(deck_id, before.document), operations: batch });
    assert.deepEqual(requests.slice(requestCount), ['apply_operations']);
    const batchProgress = progressEvents.slice(progressCount);
    assert.ok(batchProgress.length > 0, 'actual stdio client receives requested progress');
    assert.ok(batchProgress.every(event => event.tool === 'apply_operations' && event.total === undefined && /elapsed/.test(event.message)));
    assert.ok(batchProgress.every((event, index) => index === 0 || event.progress > batchProgress[index - 1].progress));
    const populated = await call('get_document', { deck_id, history: true });
    assert.equal(added.revision, before.document.revision + 1);
    assert.equal(populated.document.revision, added.revision);
    assert.equal(populated.past.length, before.past.length + 1);
    assertManaged(populated.document);
    assert.deepEqual(populated.document.sources, before.document.sources);
    assert.deepEqual(populated.document.bindings, before.document.bindings);
    await call('undo', { deck_id });
    const removed = await call('get_document', { deck_id, history: true });
    assert.equal(removed.document.hash, before.document.hash);
    assert.deepEqual(removed.document.deck, before.document.deck);
    assert.deepEqual(removed.document.parts, before.document.parts);
    assert.deepEqual(removed.document.sources, before.document.sources);
    assert.equal(removed.past.length, before.past.length);
    assert.equal(removed.future.length, 1);
    await call('redo', { deck_id });
    const restored = await call('get_document', { deck_id });
    assert.equal(restored.hash, populated.document.hash);
    assertManaged(restored);
    const exported = await call('export_file', { deck_id, filename: 'managed-original.pptx' });
    const originalBytes = await readFile(exported.path);
    const opened = await openFile(call, originalBytes.toString('base64'));
    const native = await call('get_document', { deck_id: opened.deck_id, history: true });
    assertManaged(native.document);
    assert.deepEqual(Buffer.from(native.document.origin.base64, 'base64'), originalBytes);
    assert.deepEqual(native.document.sources, before.document.sources);
    assert.deepEqual(native.document.bindings, before.document.bindings);
    const noop = await call('export_file', { deck_id: opened.deck_id, filename: 'managed-noop.pptx' });
    assert.deepEqual(await readFile(noop.path), originalBytes);
    const part = native.document.parts.find(part => part.element_id === 'managed-part-0');
    const graph = native.document.parts.find(part => part.element_id === 'managed-graph-0');
    const updatedPart = structuredClone(part.spec);
    updatedPart.data.cells[0][0] = 'Updated';
    const updatedGraph = structuredClone(graph.spec.data.graph);
    updatedGraph.nodes[0].label = 'Changed source';
    const updates = [
      { op: 'update_part', slide_id: part.slide_id, id: part.element_id, spec: updatedPart },
      { op: 'update_graph', slide_id: graph.slide_id, id: graph.element_id, spec: updatedGraph },
    ];
    await call('apply_operations', { ...guard(opened.deck_id, native.document), operations: updates });
    const changed = await call('get_document', { deck_id: opened.deck_id, history: true });
    assert.equal(changed.document.revision, native.document.revision + 1);
    assert.equal(changed.past.length, native.past.length + 1);
    assertManaged(changed.document);
    assert.equal(changed.document.parts.find(entry => entry.element_id === part.element_id).spec.data.cells[0][0], 'Updated');
    assert.equal(changed.document.parts.find(entry => entry.element_id === graph.element_id).spec.data.graph.nodes[0].label, 'Changed source');
    assert.deepEqual(changed.document.parts.find(entry => entry.element_id === graph.element_id).spec.layout, graph.spec.layout);
    assert.deepEqual(changed.document.origin, native.document.origin);
    assert.deepEqual(changed.document.sources, native.document.sources);
    assert.deepEqual(changed.document.bindings, native.document.bindings);
    for (const entry of native.document.parts.filter(entry => ![part.element_id, graph.element_id].includes(entry.element_id))) {
      assert.deepEqual(changed.document.parts.find(candidate => candidate.element_id === entry.element_id), entry);
    }
    await call('apply_operations', { ...guard(opened.deck_id, changed.document), operations: updates });
    assert.deepEqual(await call('get_document', { deck_id: opened.deck_id, history: true }), changed);
    const root = changed.document.deck.slides.find(slide => slide.id === part.slide_id).elements.find(element => element.id === part.element_id);
    const child = elementsOf(root.children).find(element => element.type === 'text' && element.text);
    assert.ok(child);
    const failed = await request('apply_operations', { ...guard(opened.deck_id, changed.document), operations: [
      { op: 'set_text_style', slide_id: part.slide_id, ids: [child.id], style: { color: 'CC0011' } },
      updates[0],
    ] });
    assert.equal(failed.isError, true);
    assert.match(failed.content[0].text, /stale|modified/i);
    assert.deepEqual(await call('get_document', { deck_id: opened.deck_id, history: true }), changed);
    const changedExport = await call('export_file', { deck_id: opened.deck_id, filename: 'managed-changed.pptx' });
    const changedBytes = await readFile(changedExport.path);
    const changedOpened = await openFile(call, changedBytes.toString('base64'));
    const persisted = await call('get_document', { deck_id: changedOpened.deck_id });
    assertManaged(persisted);
    assert.equal(persisted.parts.find(entry => entry.element_id === part.element_id).spec.data.cells[0][0], 'Updated');
    assert.equal(persisted.parts.find(entry => entry.element_id === graph.element_id).spec.data.graph.nodes[0].label, 'Changed source');
    assert.deepEqual(persisted.parts.find(entry => entry.element_id === graph.element_id).spec.layout, graph.spec.layout);
    assert.deepEqual(persisted.sources, native.document.sources);
    await call('undo', { deck_id: opened.deck_id });
    const undone = await call('get_document', { deck_id: opened.deck_id, history: true });
    assert.equal(undone.document.hash, native.document.hash);
    for (const field of ['deck', 'parts', 'sources', 'bindings', 'origin']) assert.deepEqual(undone.document[field], native.document[field]);
    assert.equal(undone.past.length, native.past.length);
    assert.equal(undone.future.length, 1);
    const undoneExport = await call('export_file', { deck_id: opened.deck_id, filename: 'managed-undone.pptx' });
    assert.deepEqual(await readFile(undoneExport.path), originalBytes);
    assert.deepEqual(await readFile(exported.path), originalBytes);
    assert.deepEqual(Buffer.from(ingested.source.text), sourceBytes);
  } finally {
    try { await client.close(); } finally { await rm(directory, { recursive: true, force: true }); }
  }
});

test('feedback MCP live typed batches and authored slide import preserve content and atomic history', { timeout: 120000 }, async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-feedback-mcp-'));
  const client = new Client({ name: 'feedback-batch-transport-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  const guard = (deck_id, document) => ({ deck_id, expected_revision: document.revision, expected_hash: document.hash });
  try {
    await client.connect(transport);
    const tools = (await client.listTools()).tools;
    for (const name of ['apply_operations', 'import_slides']) {
      const tool = tools.find(tool => tool.name === name);
      assert.ok(tool, name);
      assert.equal(tool.annotations.openWorldHint, false, name);
      assert.equal(tool.annotations.readOnlyHint, false, name);
      assert.equal(tool.inputSchema.additionalProperties, false, name);
    }
    for (const [name, property] of [['apply_operations', 'operations'], ['import_slides', 'source_slide_ids']]) {
      const schema = tools.find(tool => tool.name === name).inputSchema;
      assert.equal(schema.properties[property].minItems, 1);
      assert.equal(schema.properties[property].maxItems, 128);
    }
    const { typed_authoring, slide_import } = (await call('authoring_capabilities', { topic: 'limits' })).limits;
    assert.deepEqual([typed_authoring.scale_fonts, slide_import.source, slide_import.office_visual_parity], [false, 'authored_document_only', false]);
    assertFeedbackWorkflow(await client.getPrompt({ name: 'author_presentation' }), await client.readResource({ uri: 'aislide://authoring/workflow' }));
    const source = await call('create_presentation', { title: 'Synthetic batch source' });
    const target = await call('create_presentation', { title: 'Synthetic merge target' });
    const sourceInitial = await call('get_document', { deck_id: source.deck_id, history: true });
    const targetInitial = await call('get_document', { deck_id: target.deck_id, history: true });
    for (const initial of [sourceInitial, targetInitial]) {
      assert.equal(initial.document.deck.slides.length, 1);
      assert.deepEqual(initial.document.deck.slides[0].elements, []);
      assert.deepEqual(initial.past, []);
    }
    const slide_id = sourceInitial.document.deck.slides[0].id;
    const picture = { base64: (await sharp({ create: { width: 40, height: 40, channels: 3, background: 'red' } }).png().toBuffer()).toString('base64') };
    assert.equal(Buffer.from(picture.base64, 'base64').subarray(0, 8).toString('hex'), '89504e470d0a1a0a');
    const elements = [
      { type: 'text', id: 'text', x: 40, y: 40, width: 600, height: 140, text: 'One\nTwo', font_size: 28, color: '202525', bold: false, format: { paragraphs: [
        { alignment: 'right', space_after: { kind: 'points', value: 600 }, runs: [{ text: 'One', style: { italic: true } }] },
        { bullet: 'bullet', bullet_character: '-', runs: [{ text: 'Two', style: { color: 'AA0000' } }] },
      ] } },
      { type: 'shape', id: 'shape', x: 760, y: 40, width: 240, height: 140, preset: 'roundRect', fill: '087F73', stroke: '202525', stroke_width: 3, text: 'Label', font_size: 28, color: 'FFFFFF', bold: true, format: { alignment: 'center', vertical: 'middle' }, visual: { opacity: 0.7, adjustments: [{ name: 'adj', value: 10000 }] } },
      { type: 'connector', id: 'edge', x: 640, y: 110, width: 120, height: 1, color: '087F73', stroke_width: 2, arrow: true, start: { element_id: 'text', site: 3 }, end: { element_id: 'shape', site: 1 } },
      { type: 'polygon', id: 'polygon', x: 40, y: 280, width: 200, height: 100, points: [[0, 0], [1, 0], [0.5, 1]], fill: '087F73', stroke: '202525', stroke_width: 2 },
    ];
    const frame = { x: 300, y: 280, width: 240, height: 120 };
    const crop = { left: 0.1, right: 0.2, top: 0.05, bottom: 0.15 };
    const added = await call('apply_operations', { ...guard(source.deck_id, sourceInitial.document), operations: [
      { op: 'add_elements', slide_id, elements },
      { op: 'add_picture', slide_id, id: 'image', base64: picture.base64, mime_type: 'image/png', alt: 'Synthetic square', frame, crop },
    ] });
    const populated = await call('get_document', { deck_id: source.deck_id, history: true });
    assert.equal(added.revision, 1);
    assert.equal(added.hash, populated.document.hash);
    assert.equal(added.can_undo, true);
    assert.equal(populated.past.length, 1);
    assert.equal(populated.document.deck.slides[0].elements.length, 5);
    const find = (document, id) => document.deck.slides[0].elements.find(element => element.id === id);
    for (const expected of elements) {
      const actual = find(populated.document, expected.id);
      for (const [key, value] of Object.entries(expected)) {
        if (key !== 'format' && key !== 'visual') assert.deepEqual(actual[key], value, `${expected.id}.${key}`);
      }
    }
    const image = find(populated.document, 'image');
    assert.deepEqual(image, { ...image, ...frame, crop, base64: picture.base64, alt: 'Synthetic square' });
    const paragraphs = find(populated.document, 'text').format.paragraphs;
    assert.equal(paragraphs[0].alignment, 'right');
    assert.deepEqual(paragraphs[0].space_after, elements[0].format.paragraphs[0].space_after);
    assert.equal(paragraphs[0].runs[0].style.italic, true);
    assert.equal(paragraphs[1].bullet, 'bullet');
    assert.equal(paragraphs[1].bullet_character, '-');
    assert.equal(paragraphs[1].runs[0].style.color, 'AA0000');
    const shape = find(populated.document, 'shape');
    assert.equal(shape.format.alignment, 'center');
    assert.equal(shape.format.vertical, 'middle');
    assert.equal(shape.visual.opacity, 0.7);
    assert.deepEqual(shape.visual.adjustments, elements[1].visual.adjustments);
    const textFrame = { x: 80, y: 60, width: 420, height: 120 };
    const shapeFrame = { x: 760, y: 60, width: 300, height: 160 };
    await call('apply_operations', { ...guard(source.deck_id, populated.document), operations: [
      { op: 'set_frame', slide_id, id: 'text', frame: textFrame },
      { op: 'set_frame', slide_id, id: 'shape', frame: shapeFrame },
      { op: 'set_text_style', slide_id, ids: ['text'], style: { font_size: 20, bold: true } },
      { op: 'set_slide_background', slide_id, color: 'F3F5F7' },
      { op: 'set_picture_crop', slide_id, id: 'image', crop: { left: 0.2 } },
    ] });
    const changed = await call('get_document', { deck_id: source.deck_id, history: true });
    assert.equal(changed.document.revision, 2);
    assert.equal(changed.past.length, 2);
    assert.deepEqual(find(changed.document, 'shape'), { ...shape, ...shapeFrame });
    const expectedText = { ...structuredClone(find(populated.document, 'text')), ...textFrame, font_size: 20, bold: true };
    for (const paragraph of expectedText.format.paragraphs) for (const run of paragraph.runs) Object.assign(run.style, { font_size: 20, bold: true });
    assert.deepEqual(find(changed.document, 'text'), expectedText);
    assert.equal(changed.document.deck.slides[0].background, 'F3F5F7');
    assert.equal(changed.document.deck.slides[0].inherit_background ?? false, false);
    assert.deepEqual(find(changed.document, 'image'), { ...image, crop: { left: 0.2, right: 0, top: 0, bottom: 0 } });
    for (const id of ['edge', 'polygon']) assert.deepEqual(find(changed.document, id), find(populated.document, id));
    await call('undo', { deck_id: source.deck_id });
    const undone = await call('get_document', { deck_id: source.deck_id, history: true });
    assert.equal(undone.document.hash, populated.document.hash);
    assert.deepEqual(undone.document.deck, populated.document.deck);
    assert.equal(undone.past.length, 1);
    assert.equal(undone.future.length, 1);
    const validOperation = { op: 'set_slide_background', slide_id, color: 'ABCDEF' };
    const guarded = guard(source.deck_id, undone.document);
    for (const input of [
      { ...guarded, operations: [validOperation, { op: 'set_frame', slide_id, id: 'missing', frame: textFrame }] },
      { ...guarded, operations: [validOperation, { op: 'set_frame', slide_id, id: 'text', frame: { ...textFrame, unknown: true } }] },
      { ...guarded, expected_revision: 0, operations: [validOperation] },
      { ...guarded, expected_hash: '0'.repeat(64), operations: [validOperation] },
    ]) {
      const result = await client.callTool({ name: 'apply_operations', arguments: input });
      assert.equal(result.isError, true, JSON.stringify(result.content));
      assert.deepEqual(await call('get_document', { deck_id: source.deck_id, history: true }), undone);
    }
    await call('redo', { deck_id: source.deck_id });
    const sourceBefore = await call('get_document', { deck_id: source.deck_id, history: true });
    assert.equal(sourceBefore.document.hash, changed.document.hash);
    assert.deepEqual(sourceBefore.document.deck, changed.document.deck);
    assert.equal(sourceBefore.past.length, 2);
    assert.deepEqual(sourceBefore.future, []);
    const merged = await call('import_slides', { ...guard(target.deck_id, targetInitial.document), source_deck_id: source.deck_id, source_slide_ids: [slide_id], prefix: 'copy', after: targetInitial.document.deck.slides[0].id });
    const targetBefore = await call('get_document', { deck_id: target.deck_id, history: true });
    assert.equal(merged.revision, 1);
    assert.equal(merged.slides, 2);
    assert.equal(merged.hash, targetBefore.document.hash);
    assert.equal(targetBefore.past.length, 1);
    assert.deepEqual(targetBefore.document.deck.design, targetInitial.document.deck.design);
    assert.deepEqual(targetBefore.document.deck.slides[0], targetInitial.document.deck.slides[0]);
    const imported = targetBefore.document.deck.slides[1];
    assert.notEqual(imported.id, slide_id);
    assert.deepEqual(imported.elements, sourceBefore.document.deck.slides[0].elements);
    assert.equal(imported.background, 'F3F5F7');
    assert.equal(imported.layout_id, targetInitial.document.deck.slides[0].layout_id);
    assert.deepEqual(await call('get_document', { deck_id: source.deck_id, history: true }), sourceBefore);
    const exported = await call('export_file', { deck_id: target.deck_id, filename: 'merged.pptx' });
    const bytes = await readFile(exported.path);
    const native = await openFile(call, bytes.toString('base64'));
    const nativeBefore = await call('get_document', { deck_id: native.deck_id, history: true });
    assert.ok(nativeBefore.document.origin);
    assert.equal(nativeBefore.document.deck.slides[1].elements.find(element => element.id === 'image').base64, picture.base64);
    assert.equal(nativeBefore.document.deck.slides[1].elements.find(element => element.id === 'text').text, 'One\nTwo');
    const rejected = await client.callTool({ name: 'import_slides', arguments: { ...guard(target.deck_id, targetBefore.document), source_deck_id: native.deck_id, source_slide_ids: [nativeBefore.document.deck.slides[1].id], prefix: 'native' } });
    assert.equal(rejected.isError, true);
    assert.match(rejected.content[0].text, /authored|native/i);
    assert.deepEqual(await call('get_document', { deck_id: target.deck_id, history: true }), targetBefore);
    assert.deepEqual(await call('get_document', { deck_id: native.deck_id, history: true }), nativeBefore);
    const unchanged = await call('export_file', { deck_id: native.deck_id, filename: 'native-noop.pptx' });
    assert.deepEqual(await readFile(unchanged.path), bytes);
    await call('undo', { deck_id: target.deck_id });
    const restored = await call('get_document', { deck_id: target.deck_id, history: true });
    assert.equal(restored.document.hash, targetInitial.document.hash);
    assert.deepEqual(restored.document.deck, targetInitial.document.deck);
    assert.deepEqual(restored.past, []);
    assert.equal(restored.future.length, 1);
    assert.deepEqual(await call('get_document', { deck_id: source.deck_id, history: true }), sourceBefore);
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('feedback MCP live guided keyword opt-in and titleless graph part layouts survive cross-API updates', { timeout: 120000 }, async () => {
  const client = new Client({ name: 'feedback-layout-transport-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const tools = (await client.listTools()).tools;
    for (const name of ['validate_guided_presentation', 'create_guided_presentation']) {
      assertGuidedFeedbackSchema(tools.find(tool => tool.name === name).inputSchema);
    }
    const input = structuredClone(guidedExamples().find(input => input.profile_id === 'technical-explainer'));
    const template = input.slides[0];
    input.language = 'en';
    input.title = 'Synthetic transport briefing';
    input.audience = 'Test reviewers';
    input.purpose = 'Exercise guided authoring with synthetic assumptions';
    input.governing_message = 'Review the evidence before proceeding.';
    input.evidence = [{ id: 'proposal', kind: 'assumption', reference: 'Synthetic test fixture', statement: 'Illustrative review and action stages, not observed results.' }];
    template.headline = input.governing_message;
    template.part = { version: 1, preset: 'list-horizontal/balanced', title: 'Stages', subtitle: 'Synthetic review sequence', data: { kind: 'items', items: [{ label: 'Check', detail: 'Review' }, { label: 'Act', detail: 'Proceed' }] } };
    template.support = [{ clause: template.headline, body_paths: ['/data/items'], evidence_ids: ['proposal'] }];
    template.numbers = [];
    input.slides = Array.from({ length: 32 }, (_, index) => ({ ...structuredClone(template), id: `page-${index}` }));
    const defaultReview = await call('validate_guided_presentation', { input });
    assert.equal(defaultReview.ready, true, JSON.stringify(defaultReview));
    input.slides.push(...Array.from({ length: 7 }, (_, index) => ({ ...structuredClone(template), id: `page-${index + 32}` })));
    const overDefault = await call('validate_guided_presentation', { input });
    assert.equal(overDefault.ready, false);
    assert.match(JSON.stringify(overDefault.issues), /1\.\.32/);
    input.authoring = { headline_style: 'keyword', slide_limit: 39 };
    for (const slide of input.slides) { slide.headline = 'Boundary'; slide.support[0].clause = 'Boundary'; }
    const sentenceInput = { ...input, profile_id: 'consulting-decision', language: 'ja', authoring: { slide_limit: 39 }, slides: [input.slides[0]] };
    const sentenceDefault = await call('validate_guided_presentation', { input: sentenceInput });
    assert.equal(sentenceDefault.ready, false);
    assert.match(JSON.stringify(sentenceDefault.issues), /30-56/);
    assert.equal((await call('validate_guided_presentation', { input: { ...sentenceInput, authoring: { headline_style: 'keyword' } } })).ready, true);
    const review = await call('validate_guided_presentation', { input });
    assert.equal(review.ready, true, JSON.stringify(review));
    assert.equal(input.issues, undefined);
    const created = await call('create_guided_presentation', { input });
    assert.equal(created.slides, 39);
    assert.equal(created.profile_id, 'technical-explainer');
    assert.equal(created.model_inference, false);
    const guided = await call('get_document', { deck_id: created.deck_id });
    assert.equal(guided.deck.slides.length, 39);
    assert.equal(new Set(guided.deck.slides.map(slide => slide.id)).size, 39);
    assert.equal(guided.parts.length, 39);
    assert.ok(guided.parts.every(part => !part.stale));
    assert.ok(guided.deck.slides.every(slide => slide.elements.some(element => element.type === 'text' && element.text === 'Boundary')));
    const unsupported = { ...input, slides: [structuredClone(input.slides[0])] };
    unsupported.slides[0].support[0].evidence_ids = ['missing'];
    const evidenceReview = await call('validate_guided_presentation', { input: unsupported });
    assert.equal(evidenceReview.ready, false);
    assert.match(JSON.stringify(evidenceReview.issues), /missing evidence/);
    const numeric = structuredClone(guidedExamples().find(input => input.profile_id === 'status-report'));
    numeric.profile_id = 'technical-explainer';
    numeric.authoring = { headline_style: 'keyword' };
    numeric.slides = [numeric.slides[0]];
    assert.equal((await call('validate_guided_presentation', { input: numeric })).ready, true);
    numeric.slides[0].numbers = [];
    const numericReview = await call('validate_guided_presentation', { input: numeric });
    assert.equal(numericReview.ready, false);
    assert.match(JSON.stringify(numericReview.issues), /no source/);
    await call('close_deck', { deck_id: created.deck_id });

    const { deck_id } = await call('create_presentation', { title: 'Synthetic layout transport' });
    const graph = { version: 1, title: 'Hidden graph heading', subtitle: 'Hidden subtitle', show_title: false, nodes: [
      { id: 'client', label: 'Client', detail: 'Validate access\nRecord outcome', detail_font_size: 16, text_align: 'left', heading_bold: false, font_size: 24, x: 40, y: 0, width: 320, height: 200 },
      { id: 'api', label: 'API', x: 600, y: 120, width: 220, height: 112 },
    ], edges: [{ id: 'request', source: 'client', target: 'api', source_port: 'right', target_port: 'left', route: 'straight' }], groups: [] };
    const assertDetails = (group, detailText) => {
      assert.ok(group.children.every(child => !child.id.endsWith('-title') && !child.id.endsWith('-subtitle')));
      assert.ok(group.children.every(child => !child.id.endsWith('-nt-client') && !child.id.endsWith('-nd-client')));
      const shape = group.children.find(child => child.id.endsWith('-n-client'));
      assert.equal(shape.type, 'shape');
      const [heading, ...detail] = shape.format.paragraphs;
      assert.equal(shape.text, `Client\n${detailText}`);
      assert.equal(heading.runs[0].text, 'Client');
      assert.equal(heading.runs[0].style.bold, false);
      assert.equal(heading.alignment, 'left');
      assert.equal(shape.format.vertical, 'top');
      assert.equal(detail[0].alignment, 'left');
      assert.equal(detail.map(paragraph => paragraph.runs[0].text).join('\n'), detailText);
      assert.ok(detail[0].space_before.value > 0);
      const detailSize = detail[0].runs[0].style.font_size;
      assert.ok(detailSize >= 12 && detailSize <= heading.runs[0].style.font_size);
    };
    const inserted = await edit(call, 'add_graph', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'direct', spec: graph });
    let current = await call('get_document', { deck_id });
    assert.equal(inserted.revision, 1);
    assertDetails(current.deck.slides[0].elements[0], graph.nodes[0].detail);
    assert.equal(current.deck.slides[0].elements[0].children.find(child => child.id.endsWith('-n-client')).y, 0);
    graph.nodes[0].detail = 'Updated direct detail';
    await edit(call, 'update_graph', { deck_id, expected_revision: current.revision, slide_id: 'slide-1', id: 'direct', spec: graph });
    current = await call('get_document', { deck_id });
    assertDetails(current.deck.slides[0].elements[0], graph.nodes[0].detail);
    assert.equal((await call('get_document', { deck_id, slide_id: 'slide-1', id: 'direct' })).spec.data.graph.show_title, false);
    await call('edit_slides', { deck_id, expected_revision: current.revision, operations: [{ op: 'insert', id: 'part-slide', after: 'slide-1', title: 'Explicit body box' }] });
    current = await call('get_document', { deck_id });
    const bodyGraph = structuredClone(graph);
    delete bodyGraph.show_title;
    bodyGraph.nodes[0].y = 120;
    const layout = { x: 24, y: 36, width: 1152, height: 424, show_title: false };
    const part = { version: 1, preset: 'diagram/custom', title: bodyGraph.title, subtitle: bodyGraph.subtitle, data: { kind: 'diagram', graph: bodyGraph }, layout };
    await edit(call, 'add_part', { deck_id, expected_revision: current.revision, slide_id: 'part-slide', id: 'bounded', spec: part });
    const snapshot = await call('get_document', { deck_id, history: true });
    const assertLayout = document => {
      const metadata = document.parts.find(entry => entry.element_id === 'bounded');
      assert.deepEqual(metadata.spec.layout, layout);
      assert.equal(metadata.stale, false);
      const group = document.deck.slides.find(slide => slide.id === 'part-slide').elements.find(element => element.id === 'bounded');
      for (const key of ['x', 'y', 'width', 'height']) assert.equal(group[key], layout[key], key);
      assert.equal(group.view_width, layout.width);
      assert.equal(group.view_height, layout.height);
      assertDetails(group, metadata.spec.data.graph.nodes[0].detail);
      return group;
    };
    assertLayout(snapshot.document);
    const bounded = { deck_id, expected_revision: snapshot.document.revision, slide_id: 'part-slide', id: 'bounded' };
    for (const [name, change] of [
      ['update_graph', () => edit(call, 'update_graph', { ...bounded, spec: bodyGraph })],
      ['apply_graph', () => call('apply_graph', { ...bounded, operations: [{ op: 'move', ids: ['client'], dx: 0, dy: 0 }] })],
    ]) {
      await change();
      assert.deepEqual(await call('get_document', { deck_id, history: true }), snapshot, `${name} must preserve layout, hash and both histories`);
    }
    part.data.graph.nodes[0].detail = 'Updated part detail';
    await edit(call, 'update_part', { deck_id, expected_revision: snapshot.document.revision, slide_id: 'part-slide', id: 'bounded', spec: part });
    current = await call('get_document', { deck_id });
    assert.equal(current.revision, snapshot.document.revision + 1);
    assertLayout(current);
    await call('apply_graph', { deck_id, expected_revision: current.revision, slide_id: 'part-slide', id: 'bounded', operations: [{ op: 'move', ids: ['client'], dx: 16, dy: 0 }] });
    current = await call('get_document', { deck_id });
    assert.equal(assertLayout(current).children.find(child => child.id.endsWith('-n-client')).x, 56);
    const updatedGraph = (await call('get_document', { deck_id, slide_id: 'part-slide', id: 'bounded' })).spec.data.graph;
    updatedGraph.nodes[0].detail = 'Updated through graph API';
    await edit(call, 'update_graph', { deck_id, expected_revision: current.revision, slide_id: 'part-slide', id: 'bounded', spec: updatedGraph });
    const beforeReject = await call('get_document', { deck_id, history: true });
    assertLayout(beforeReject.document);
    await assert.rejects(() => edit(call, 'update_part', { ...bounded, expected_revision: beforeReject.document.revision, spec: { ...part, layout: { ...layout, width: 20, height: 20 } } }), /label does not fit at 12px/);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), beforeReject);
    await call('undo', { deck_id });
    const restored = await call('get_document', { deck_id, history: true });
    assert.equal(restored.document.hash, current.hash);
    assert.deepEqual(restored.document.deck, current.deck);
    assertLayout(restored.document);
  } finally { await client.close(); }
});

test('master import MCP schemas are bounded, strict and expose read-only inspection and preview', async () => {
  const client = new Client({ name: 'master-import-schema-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const deck_id = '00000000-0000-4000-8000-000000000001';
  const input = { kind: 'potx', base64: 'c3ludGhldGlj', source_sha256: 'a'.repeat(64), mode: 'masters', ids: ['master-1'], prefix: 'brand', name: 'Synthetic brand' };
  const guarded = { deck_id, expected_revision: 0, expected_hash: 'b'.repeat(64), input };
  try {
    await client.connect(transport);
    const tools = (await client.listTools()).tools;
    for (const [name, readOnly, required] of [
      ['inspect_file', true, ['asset_id']],
      ['preview_master_import', true, ['deck_id', 'expected_revision', 'expected_hash', 'input']],
      ['import_masters', false, ['deck_id', 'expected_revision', 'expected_hash', 'input', 'expected_candidate_hash']],
    ]) {
      const tool = tools.find(tool => tool.name === name);
      assert.ok(tool, name);
      assert.equal(tool.annotations.readOnlyHint, readOnly);
      assert.equal(tool.annotations.openWorldHint, false);
      assert.equal(tool.inputSchema.additionalProperties, false);
      assert.deepEqual([...tool.inputSchema.required].sort(), required.sort());
      if (name !== 'inspect_file') {
        const schema = resolveSchemaRef(tool.inputSchema, tool.inputSchema.properties.input);
        assert.equal(schema.additionalProperties, false);
        assert.deepEqual([...schema.required].sort(), Object.keys(input).sort());
        const ids = resolveSchemaRef(tool.inputSchema, schema.properties.ids);
        assert.equal(ids.minItems, 1);
        assert.equal(ids.maxItems, 8);
        assert.equal(resolveSchemaRef(tool.inputSchema, ids.items).maxLength, 80);
      }
    }
    const call = async (name, args) => JSON.parse((await client.callTool({ name, arguments: args })).content[0].text);
    const { asset_id } = await register(call, { base64: Buffer.alloc(3.5 * 1048576).toString('base64'), kind: 'potx' });
    const invalid = [
      ['inspect_file', {}],
      ['inspect_file', { asset_id, base64: input.base64 }],
      ['inspect_file', { asset_id: 'photo:meeting' }],
      ['inspect_file', { asset_id, include: [] }],
      ['inspect_file', { asset_id, include: ['layouts'] }],
      ['inspect_file', { asset_id, include: ['masters'], template: {} }],
      ['inspect_file', { asset_id, path: 'source.potx' }],
      ['inspect_file', { asset_id, capacity_profile: 'unlimited' }],
      ['preview_master_import', { ...guarded, expected_revision: -1 }],
      ['preview_master_import', { ...guarded, expected_revision: Number.MAX_SAFE_INTEGER + 1 }],
      ['preview_master_import', { ...guarded, expected_hash: 'not-a-hash' }],
      ['preview_master_import', { ...guarded, capacity_profile: 'large' }],
      ['import_masters', { ...guarded, expected_candidate_hash: 'not-a-hash' }],
      ['import_masters', guarded],
    ];
    for (const change of [
      { kind: 'thmx' }, { mode: 'all' }, { ids: [] }, { ids: Array.from({ length: 9 }, (_, index) => `master-${index}`) },
      { ids: ['master-1', 'master-1'] }, { ids: [' '] }, { ids: ['x'.repeat(81)] }, { source_sha256: 'g'.repeat(64) },
      { source_sha256: 'a'.repeat(63) }, { prefix: '' }, { prefix: '../brand' }, { prefix: 'x'.repeat(33) },
      { name: ' ' }, { name: 'x'.repeat(61) }, { unknown: true }, { base64: '' },
    ]) {
      invalid.push(['preview_master_import', { ...guarded, input: { ...input, ...change } }]);
      invalid.push(['import_masters', { ...guarded, expected_candidate_hash: 'c'.repeat(64), input: { ...input, ...change } }]);
    }
    for (const [name, arguments_] of invalid) {
      const result = await client.callTool({ name, arguments: arguments_ });
      assert.equal(result.isError, true, name);
      assert.doesNotMatch(result.content[0].text, /Unknown deck handle|Core execution failed|unknown variant/i);
    }
    const overBudget = await client.callTool({ name: 'inspect_file', arguments: { asset_id, capacity_profile: 'legacy' } });
    assert.equal(overBudget.isError, true);
    assert.match(overBudget.content[0].text, /exceeds capacity byte limit/i);
  } finally { await client.close(); }
});

test('master import MCP POTX inspection, preview, apply and one Undo preserve the target', { timeout: 120000 }, async () => {
  const { AislideClient } = await import('../packages/client/index.mjs');
  const { requestCore } = await import('./core-client.mjs');
  const { createHash } = await import('node:crypto');
  const sdk = new AislideClient(requestCore);
  const source = await sdk.createPresentation('master-source-mcp', 'Synthetic source');
  const sourceBefore = source.recoveryEnvelope;
  const exported = await source.exportTemplate('potx');
  const client = new Client({ name: 'master-import-workflow-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    assert.ok(result.content.every(block => block.type === 'text'));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const catalog = (await withFile(call, 'inspect_file', exported.base64, { kind: 'potx', include: ['masters'], capacity_profile: 'standard' })).masters;
    assert.equal(catalog.kind, 'potx');
    assert.equal(catalog.source_sha256, createHash('sha256').update(Buffer.from(exported.base64, 'base64')).digest('hex'));
    assert.equal(catalog.office_visual_parity, false);
    assert.equal(catalog.width, source.document.deck.width);
    assert.equal(catalog.height, source.document.deck.height);
    const master = catalog.masters.find(master => master.importable);
    assert.ok(master, JSON.stringify(catalog));
    assert.equal(master.reason, null);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic target', capacity_profile: 'standard' });
    await edit(call, 'update_notes', { deck_id, expected_revision: 0, slide_id: 'slide-1', notes: 'Retain target notes' });
    const before = await call('get_document', { deck_id, history: true });
    const input = { kind: 'potx', base64: exported.base64, source_sha256: catalog.source_sha256, mode: 'masters', ids: [master.id], prefix: 'brand', name: 'Imported brand' };
    const args = { deck_id, expected_revision: before.document.revision, expected_hash: before.document.hash, input };
    const preview = await call('preview_master_import', args);
    assert.equal(preview.base_revision, before.document.revision);
    assert.equal(preview.base_hash, before.document.hash);
    assert.equal(preview.source_sha256, catalog.source_sha256);
    assert.equal(preview.office_visual_parity, false);
    assert.match(preview.candidate_hash, /^[a-f0-9]{64}$/);
    assert.notEqual(preview.candidate_hash, before.document.hash);
    assert.equal(preview.design.masters.length, before.document.deck.design.masters.length + 1);
    assert.equal(preview.master_ids.length, 1);
    assert.equal(preview.layout_ids.length, master.layout_count);
    assert.equal(preview.preview_slides.length, master.layout_count);
    assert.deepEqual(preview.preview_slides.map(slide => slide.layout_id), preview.layout_ids);
    assert.equal('candidate_id' in preview, false);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    const apply = { ...args, expected_candidate_hash: preview.candidate_hash };
    for (const change of [
      { expected_revision: before.document.revision - 1 }, { expected_hash: '0'.repeat(64) },
      { input: { ...input, source_sha256: '0'.repeat(64) } }, { input: { ...input, ids: ['missing-master'] } },
    ]) {
      for (const name of ['preview_master_import', 'import_masters']) {
        const result = await client.callTool({ name, arguments: { ...(name === 'import_masters' ? apply : args), ...change } });
        assert.equal(result.isError, true, name);
      }
    }
    for (const change of [{ expected_candidate_hash: '0'.repeat(64) }, { input: { ...input, name: 'Changed after preview' } }]) {
      assert.equal((await client.callTool({ name: 'import_masters', arguments: { ...apply, ...change } })).isError, true);
    }
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    const applied = await call('import_masters', apply);
    assert.equal(applied.revision, before.document.revision + 1);
    assert.equal(applied.hash, preview.candidate_hash);
    const after = await call('get_document', { deck_id, history: true });
    assert.deepEqual(after.document.deck.design, preview.design);
    assert.deepEqual({ ...after.document.deck, design: before.document.deck.design }, before.document.deck);
    for (const field of ['id', 'origin', 'sources', 'bindings', 'parts', 'report']) assert.deepEqual(after.document[field], before.document[field], field);
    assert.equal(after.past.length, before.past.length + 1);
    assert.equal((await client.callTool({ name: 'import_masters', arguments: apply })).isError, true);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), after);
    await call('undo', { deck_id });
    const restored = await call('get_document', { deck_id, history: true });
    assert.equal(restored.document.hash, before.document.hash);
    assert.deepEqual(restored.document.deck, before.document.deck);
    assert.equal(restored.past.length, before.past.length);
    assert.equal(restored.future.length, 1);
    assert.equal((await client.callTool({ name: 'import_masters', arguments: apply })).isError, true);
    await call('preview_master_import', { ...args, expected_revision: restored.document.revision });
    assert.deepEqual(await call('get_document', { deck_id, history: true }), restored);
    assert.deepEqual(source.recoveryEnvelope, sourceBefore);
  } finally { await client.close(); }
});

test('P1 MCP finalization publishes a traceable new bundle without changing the session', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-finalize-mcp-'));
  const client = new Client({ name: 'finalization-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], cwd: directory, stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content)); return result;
  };
  const metadata = result => JSON.parse(result.content[0].text);
  try {
    await client.connect(transport);
    const { deck_id, hash } = metadata(await call('create_presentation', { title: 'Synthetic delivery' }));
    await edit(call, 'update_notes', { deck_id, expected_revision: 0, expected_hash: hash, slide_id: 'slide-1', notes: 'User supplied delivery notes.' });
    const before = metadata(await call('get_document', { deck_id, history: true }));
    const request = { deck_id, expected_revision: before.document.revision, expected_hash: before.document.hash, name: 'delivery', options: { page_indices: [0], pdf: true, preview: 'contact_sheet', notes: true, source_report: true, preflight: true, max_dimension: 640 } };
    const response = await call('finalize_presentation', request);
    const delivery = metadata(response);
    assert.equal(delivery.status, 'complete');
    assert.equal(delivery.revision, before.document.revision);
    assert.equal(delivery.hash, before.document.hash);
    assert.equal(response.content.filter(block => block.type === 'image').length, 1);
    assert.deepEqual(delivery.files.map(file => file.kind).sort(), ['notes', 'pdf', 'pptx', 'preview', 'source_report']);
    const manifestBytes = await readFile(delivery.manifest.path);
    const manifest = JSON.parse(manifestBytes.toString('utf8'));
    assert.equal(manifest.format, 'aislide.delivery');
    assert.equal(manifest.document.hash, before.document.hash);
    assert.equal(manifest.producer.name, 'aislide');
    assert.equal(manifest.producer.transport, 'mcp-stdio');
    assert.match(manifest.producer.git_commit, /^[0-9a-f]{7,40}$/);
    assert.match(manifest.producer.core_git_commit, /^[0-9a-f]{7,40}$/);
    assert.match(manifest.producer.mcp_git_commit, /^[0-9a-f]{7,40}$/);
    assert.equal(manifest.checks.office_visual_parity, false);
    assert.deepEqual(manifest.checks.preflight_page_indices, [0]);
    assert.equal(manifest.multi_file_atomic, false);
    const { createHash } = await import('node:crypto');
    assert.equal(delivery.manifest.sha256, createHash('sha256').update(manifestBytes).digest('hex'));
    for (const file of delivery.files) {
      const bytes = await readFile(file.path);
      assert.equal(bytes.length, file.bytes);
      assert.equal(createHash('sha256').update(bytes).digest('hex'), file.sha256);
      assert.deepEqual(file.page_indices, [0]);
      assert.ok(manifest.files.some(entry => entry.filename === file.filename && entry.sha256 === file.sha256));
      if (file.kind === 'pptx') assert.equal(bytes.subarray(0, 2).toString(), 'PK');
      if (file.kind === 'notes') assert.match(bytes.toString('utf8'), /User supplied delivery notes/);
      if (file.kind === 'source_report') assert.equal(JSON.parse(bytes.toString('utf8')).source_authenticity_verified, false);
    }
    assert.equal((await client.callTool({ name: 'finalize_presentation', arguments: request })).isError, true);
    assert.deepEqual(await readFile(delivery.manifest.path), manifestBytes);
    for (const change of [{ name: '../escape' }, { name: 'CON' }, { expected_hash: '0'.repeat(64) }, { options: { ...request.options, page_indices: [1] } }]) {
      assert.equal((await client.callTool({ name: 'finalize_presentation', arguments: { ...request, name: 'invalid', ...change } })).isError, true);
    }
    assert.deepEqual(metadata(await call('get_document', { deck_id, history: true })), before);
    assert.equal((await readdir(directory)).length, 6);
    await writeFile(join(directory, 'collision.manifest.json'), 'Unrelated existing manifest', { flag: 'wx' });
    const conflict = await client.callTool({ name: 'finalize_presentation', arguments: { ...request, name: 'collision', options: { preview: 'none', preflight: false } } });
    assert.equal(conflict.isError, true);
    const failure = metadata(conflict);
    // A name that is taken has a code of its own and is listed; the other fields are those of every bundle failure.
    assert.equal(failure.code, 'NAME_TAKEN');
    assert.deepEqual(failure.existing_filenames, ['collision.manifest.json']);
    assert.equal(failure.message, 'collision.manifest.json already exists in the output directory; choose another filename. Nothing is overwritten. Multi-file publication is not crash-atomic; partial published files are never deleted.');
    assert.equal(failure.status, 'not_published');
    assert.deepEqual(failure.published_paths, []);
    assert.deepEqual(failure.pending_filenames, ['collision.pptx', 'collision.manifest.json']);
    assert.equal(failure.multi_file_atomic, false);
    assert.equal(failure.manifest_filename, 'collision.manifest.json');
    assert.ok(!conflict.content[0].text.includes(directory.split(/[\\/]/).at(-1)), 'no local path');
    assert.equal(await readFile(join(directory, 'collision.manifest.json'), 'utf8'), 'Unrelated existing manifest');
    assert.equal((await readdir(directory)).length, 7);
    // The first delivery took both of its names: a second one under the same name lists them.
    const again = metadata(await client.callTool({ name: 'finalize_presentation', arguments: { ...request, options: { preview: 'none', preflight: false } } }));
    assert.equal(again.code, 'NAME_TAKEN');
    assert.ok(again.existing_filenames.length >= 2 && again.existing_filenames.every(filename => filename.startsWith(`${request.name}.`)), JSON.stringify(again.existing_filenames));
    assert.equal(again.status, 'not_published');
    // A single file onto a name that is taken: the error names the file and not the directory, and the file stays as it was.
    const exported = metadata(await call('export_file', { deck_id, filename: 'taken.pptx' }));
    const first = await readFile(exported.path);
    const refused = await client.callTool({ name: 'export_file', arguments: { deck_id, filename: 'taken.pptx' } });
    assert.equal(refused.isError, true);
    assert.equal(refused.content[0].text, 'taken.pptx already exists in the output directory; choose another filename');
    assert.deepEqual(await readFile(exported.path), first);
    assert.deepEqual((await readdir(directory)).filter(name => name.endsWith('.tmp')), []);
    assert.equal((await readdir(directory)).length, 8);
    assert.equal((await client.listTools()).tools.find(tool => tool.name === 'finalize_presentation').annotations.readOnlyHint, false);
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('MCP PowerPoint content export publishes add-in and integrity manifests last without overwriting', async () => {
  const directory = await realpath(await mkdtemp(join(tmpdir(), 'aislide-office-content-')));
  const client = new Client({ name: 'office-integration', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic Office component' });
    const catalog = await call('part_catalog', { preset_id: 'interactive/dashboard', detail: 'full' });
    const spec = catalog.presets[0].example;
    await edit(call, 'add_part', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'office', spec });
    const before = await call('get_document', { deck_id });
    const options = { runtime_url: 'https://localhost:4198/office.html', catalog: { kind: 'file_system', location: '\\\\localhost\\AISlideAddins' } };
    assert.ok((await sdk.compileInteractive({ id: 'office', spec })).views.length > 1);
    const rich = structuredClone(spec);
    rich.data.spec.appearance = 'showcase';
    rich.layout = { x: 0, y: 0, width: 1280, height: 720, show_title: true };
    const richPayload = await sdk.compileInteractive({ id: 'rich-office', spec: rich });
    assert.ok(richPayload.views.every(view => view.hotspots.length > 0));
    const result = await call('export_interactive', { deck_id, filename: 'office.pptx', target: 'powerpoint', ...options });
    assert.equal(result.powerpoint_playback_verified, false);
    assert.deepEqual(await readdir(directory).then(names => names.sort()), ['office.addin.xml', 'office.manifest.json', 'office.pptx']);
    assert.equal(result.paths.at(-1), join(directory, 'office.manifest.json'));
    const receipt = JSON.parse(await readFile(join(directory, 'office.manifest.json'), 'utf8'));
    for (const file of receipt.files) assert.equal(createHash('sha256').update(await readFile(join(directory, file.filename))).digest('hex'), file.sha256);
    const failed = await client.callTool({ name: 'export_interactive', arguments: { deck_id, filename: 'office.pptx', target: 'powerpoint', ...options } });
    assert.equal(failed.isError, true);
    // What a target lacks and what belongs to the other one is said in one answer, before anything is written.
    for (const [target, more, message] of [['powerpoint', { acknowledged_experimental: true }, /needs runtime_url and catalog; acknowledged_experimental belongs to the other target/], ['copilot', options, /needs acknowledged_experimental; runtime_url and catalog belong to/]]) {
      const { isError, content: [{ text }] } = await client.callTool({ name: 'export_interactive', arguments: { deck_id, filename: 'other.pptx', target, ...more } });
      assert.ok(isError && message.test(text), text);
    }
    assert.equal((await client.callTool({ name: 'export_interactive', arguments: { deck_id, filename: 'copilot.pptx', target: 'copilot', acknowledged_experimental: false } })).isError, true);
    const experiment = await call('export_interactive', { deck_id, filename: 'copilot.pptx', target: 'copilot', acknowledged_experimental: true });
    assert.equal(experiment.catalog_id, 'fa000000210');
    assert.equal(experiment.experimental, true);
    assert.equal(experiment.powerpoint_playback_verified, false);
    assert.equal(experiment.paths.length, 2);
    const experimentReceipt = JSON.parse(await readFile(join(directory, 'copilot.manifest.json'), 'utf8'));
    assert.equal(createHash('sha256').update(await readFile(join(directory, 'copilot.pptx'))).digest('hex'), experimentReceipt.files[0].sha256);
    assert.equal((await readdir(directory)).some(name => name === 'copilot.addin.xml'), false);
    assert.equal((await client.callTool({ name: 'export_interactive', arguments: { deck_id, filename: 'copilot.pptx', target: 'copilot', acknowledged_experimental: true } })).isError, true);
    const lab = await call('export_interactive', { deck_id, filename: 'javascript-lab.pptx', target: 'copilot', acknowledged_experimental: true,
      javascript_labs: [{ slide_id: 'slide-1', element_id: 'office', kind: 'simulator' }] });
    assert.equal(lab.javascript_lab_components, 1);
    assert.equal(lab.powerpoint_playback_verified, false);
    assert.equal((await client.callTool({ name: 'export_interactive', arguments: { deck_id, filename: 'bad-lab.pptx', target: 'copilot', acknowledged_experimental: true,
      javascript_labs: [{ slide_id: 'slide-1', element_id: 'office', kind: 'arbitrary_code', html: '<script/>' }] } })).isError, true);
    assert.deepEqual(await call('get_document', { deck_id }), before);
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('MCP interactive prototypes validate typed data and preview without document changes', async () => {
  const client = new Client({ name: 'interactive-integration-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const catalog = await call('part_catalog', { query: 'interactive', detail: 'full' });
    assert.equal(catalog.presets.length, 5);
    const tools = await client.listTools();
    assert.equal(tools.tools.find(tool => tool.name === 'preview_interactive').annotations.readOnlyHint, true);
    for (const entry of catalog.presets) {
      const preview = await call('preview_interactive', { id: 'interactive', spec: entry.example, state: { selected_id: 'resource' } });
      assert.equal(preview.state.selected_id, 'resource');
      assert.equal(preview.powerpoint_interactive, false);
      assert.equal(preview.executes_imported_html, false);
    }
    const spec = catalog.presets.find(entry => entry.id === 'interactive/dashboard').example;
    const { deck_id } = await call('create_presentation', { title: 'Synthetic interactive example' });
    await edit(call, 'add_part', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'interactive', spec });
    const before = await call('get_document', { deck_id });
    await call('preview_interactive', { id: 'interactive', spec, state: { selected_id: 'resource', group_id: 'after' } });
    assert.deepEqual(await call('get_document', { deck_id }), before);
    const bad = structuredClone(spec);
    bad.data.spec.html = '<script>throw new Error("untrusted")</script>';
    assert.equal((await client.callTool({ name: 'preview_interactive', arguments: { id: 'bad', spec: bad } })).isError, true);
  } finally { await client.close(); }
});

test('MCP open list recommendations render native text and keep failed edits atomic', async () => {
  const client = new Client({ name: 'open-list-integration-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const catalog = await call('part_catalog', { detail: 'full' });
    assert.equal(catalog.presets.length, 145);
    for (const id of ['list/rows', 'list-horizontal/columns', 'list-enumeration/grid']) {
      const preset = catalog.presets.find(entry => entry.id === id);
      assert.equal(preset.recommended, true);
      assert.ok(preset.use_when.length > 0); assert.ok(preset.avoid_when.length > 0);
      const element = await call('create_part', { id: 'open-list', spec: preset.example });
      assert.ok(element.children.every(child => child.type === 'text'));
      assert.ok(element.children.every(child => ['@dk1', '@dk2'].includes(child.color)));
    }
    for (const id of ['flow/open-steps', 'vertical-flow/rail', 'flow/roadmap', 'list-horizontal/icon-columns', 'list-horizontal/fact-columns', 'list-horizontal/image-columns']) {
      const preset = catalog.presets.find(entry => entry.id === id);
      assert.equal(preset.recommended, true, id);
      assert.ok(preset.use_when && preset.avoid_when, id);
      const element = await call('create_part', { id: 'editorial-part', spec: { ...preset.example, layout: { x: 48, y: 120, width: 1184, height: 540, show_title: false } } });
      assert.equal(element.type, 'group', id);
      assert.equal(element.width, element.view_width, id);
      assert.equal(element.height, element.view_height, id);
      assert.ok(element.children.length > 0, id);
      assert.ok(element.children.every(child => child.type !== 'chart'), id);
    }
    const { deck_id } = await call('create_presentation', { title: 'Synthetic open lists' });
    const original = await call('get_document', { deck_id });
    const spec = catalog.presets.find(entry => entry.id === 'list/rows').example;
    await edit(call, 'add_part', { deck_id, expected_revision: 0, slide_id: 'slide-1', id: 'open-list', spec });
    const before = await call('get_document', { deck_id });
    assert.equal(before.parts[0].spec.preset, 'list/rows');
    const invalid = structuredClone(spec); invalid.preset = 'list-horizontal/columns'; invalid.data.items.push({ label: 'Excess topic', detail: 'Synthetic' });
    await assert.rejects(() => edit(call, 'update_part', { deck_id, expected_revision: before.revision, slide_id: 'slide-1', id: 'open-list', spec: invalid }), /2-4 items/);
    assert.deepEqual(await call('get_document', { deck_id }), before);
    await call('undo', { deck_id });
    assert.equal((await call('get_document', { deck_id })).hash, original.hash);
  } finally { await client.close(); }
});

test('MCP layout patterns are always there and resolve frames for the deck canvas', async () => {
  const connect = async (...args) => {
    const client = new Client({ name: 'layout-patterns-test', version: '1.0.0' });
    const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), ...args], stderr: 'pipe', env: coreEnvironment });
    const said = [];
    transport.stderr.on('data', data => said.push(data));
    await client.connect(transport);
    const call = async (tool, input = {}) => {
      const result = await client.callTool({ name: tool, arguments: input });
      assert.ok(!result.isError, JSON.stringify(result.content));
      return JSON.parse(result.content[0].text);
    };
    return { client, call, said: () => Buffer.concat(said).toString().split('\n').filter(line => line.includes('--layout-patterns')) };
  };
  // The former option changes nothing but one line for the operator, whatever its value is.
  const enabled = await connect();
  for (const value of ['on', 'off']) {
    const former = await connect('--layout-patterns', value);
    try {
      assert.deepEqual((await former.client.listTools()).tools, (await enabled.client.listTools()).tools);
      assert.equal(former.client.getInstructions(), enabled.client.getInstructions());
      assert.match((await former.call('discover_tools', { query: 'layout_patterns' })).tools[0].name, /^layout_patterns$/);
      assert.equal(former.said().length, 1);
    } finally { await former.client.close(); }
  }
  try {
    assert.deepEqual(enabled.said(), []);
    const contrast = await enabled.call('layout_patterns', { relationship: 'contrast' });
    assert.ok(contrast.patterns.some(pattern => pattern.id === 'split/1-1'));
    assert.equal(contrast.patterns[0].slots, undefined);
    assert.equal(contrast.guidance.length, 8);
    const all = await enabled.call('layout_patterns', { limit: 50, offset: 50 });
    assert.equal(all.total, 61);
    assert.equal(all.next_offset, null);
    const standard = await enabled.call('layout_patterns', { pattern_id: 'columns/4', canvas: { width: 960, height: 720 } });
    assert.equal(standard.fits, false);
    assert.equal(standard.fallback, 'grid/2x2');
    const { deck_id } = await enabled.call('create_presentation', { title: 'Synthetic layout pattern canvas' });
    const resolved = await enabled.call('layout_patterns', { pattern_id: 'split/2-1', deck_id, message_band: true });
    assert.deepEqual(resolved.slots.map(slot => [slot.id, slot.frame]), [
      ['primary', { x: 48, y: 120, width: 768, height: 444 }],
      ['support', { x: 848, y: 120, width: 384, height: 444 }],
      ['message', { x: 48, y: 588, width: 1184, height: 72 }],
    ]);
    // The titles of a design preset, and those of a very large page, reach further down than the plain ones. The slots begin below them.
    for (const [design_preset, width, height] of [['public', 1280, 720], ['minimal', 1280, 720], [undefined, 3840, 2160]]) {
      const created = await enabled.call('create_presentation', { title: 'Synthetic slots below a title', ...(design_preset ? { setup: { design_preset } } : {}) });
      const own = { deck_id: created.deck_id };
      if (width !== 1280) await enabled.call('resize_canvas', { ...own, expected_revision: 0, width, height, mode: 'scale' });
      const { frames, gaps } = await enabled.call('get_design', own);
      const { body, slots: [left, right] } = await enabled.call('layout_patterns', { ...own, pattern_id: 'split/1-1' });
      assert.deepEqual(body, Object.fromEntries(Object.entries(frames.body).map(([side, value]) => [side, Math.round(value)])), `${design_preset} ${width}`);
      assert.ok(Math.min(left.frame.y, right.frame.y) >= frames.title.y + frames.title.height, `${design_preset} ${width}`);
      assert.equal(right.frame.x - left.frame.x - left.frame.width, Math.round(gaps.contrast), `${design_preset} ${width}`);
    }
    const ranked = await enabled.call('layout_patterns', { part_preset: 'grow/balanced' });
    assert.equal(ranked.part.sensitivity, 'strict');
    assert.equal(ranked.patterns[0].fit, 'stretch');
    const fitted = await enabled.call('layout_patterns', { pattern_id: 'sequence/cycle', deck_id, part_preset: 'grow/balanced' });
    assert.equal(fitted.slots[0].part_fit.fit, 'contain');
    // A part whose boxes are drawn in the size of its frame fits every slot.
    const free = await enabled.call('layout_patterns', { part_preset: 'cycle/balanced' });
    assert.equal(free.part.sensitivity, 'free');
    assert.equal(fitted.slots[1].part_fit, null);
    for (const input of [{ pattern_id: 'split/1-1', query: 'contrast' }, { mirror: true }, { pattern_id: 'split/1-1', deck_id, canvas: { width: 1280, height: 720 } }, { pattern_id: 'columns/3', count: 3 }]) {
      assert.equal((await enabled.client.callTool({ name: 'layout_patterns', arguments: input })).isError, true, JSON.stringify(input));
    }
  } finally { await enabled.client.close(); }
});

test('get_design answers what a deck looks like, and update_design takes its design back', { timeout: 120000 }, async () => {
  const client = new Client({ name: 'get-design-test', version: '1.0.0' });
  const refused = async (name, input) => { const { isError, content } = await client.callTool({ name, arguments: input }); assert.equal(isError, true, JSON.stringify(input)); return content[0].text; };
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs')], stderr: 'pipe', env: coreEnvironment }));
    const { presets } = await call('get_design');
    const [trust] = (await call('get_design', { preset_id: 'trust' })).presets;
    assert.deepEqual([presets.length, trust.id, trust.design.layouts.map(({ id }) => id)], [7, 'trust', presets.find(({ id }) => id === 'trust').design.layouts.map(({ id }) => id)]);
    assert.ok(!presets.some(({ design }) => JSON.stringify(design).includes('"elements"')) && trust.design.layouts.every(({ elements }) => elements));
    const { deck_id } = await call('create_presentation', { title: 'Synthetic design', setup: { design_preset: 'trust' } });
    const short = await call('get_design', { deck_id });
    assert.deepEqual([short.source, short.revision, short.embedded_fonts, short.frames.title.x > 0, short.card.surface], ['preset:trust', 0, [], true, 'tint']);
    assert.deepEqual(['design', 'component_profile'].filter(field => field in short), []);
    const { component_profile, ...tokens } = await call('get_design', { deck_id, component_profile: 'technical_briefing' });
    assert.equal(component_profile.profile, 'technical_briefing');
    assert.deepEqual(tokens, short);

    // Read and sent back, a design changes nothing: that of a preset, of a deck with a second master, a theme of its own, a picture and a page number, and
    // of the files made from them.
    const unchanged = async deck_id => {
      const { design, revision, hash } = await call('get_design', { deck_id, detail: 'full' });
      const answer = await call('update_design', { deck_id, expected_revision: revision, design });
      assert.deepEqual([answer.revision, answer.hash, answer.renderWarnings], [revision, hash, undefined]);
      return design;
    };
    const design = await unchanged(deck_id);
    assert.deepEqual(design, (await call('get_document', { deck_id })).deck.design);
    const picture = { type: 'picture', id: 'logo', x: 1100, y: 24, width: 96, height: 48, base64: (await sharp({ create: { width: 2, height: 1, channels: 3, background: '#0017c1' } }).png().toBuffer()).toString('base64'), mime_type: 'image/png', alt: 'Logo' };
    design.masters.push({ id: 'second', name: 'Second', background: '@lt1', elements: [picture], theme: { ...design.theme, name: 'Second theme' } });
    design.layouts.push({ id: 'own', name: 'Own', master_id: 'second', hide_master_graphics: true, background: '@lt2', elements: [{ type: 'text', id: 'heading', x: 64, y: 80, width: 900, height: 90, text: 'Heading', font_size: 40, color: '@dk1', bold: true, format: { placeholder: { kind: 'title', index: 0 } } }] });
    await call('update_design', { deck_id, expected_revision: 0, design });
    await call('set_design_field', { deck_id, expected_revision: 1, field: { master_id: 'second', kind: 'slide_number', reference_date: '2027-01-15' } });
    assert.equal((await unchanged(deck_id)).masters[1].elements[0].base64, picture.base64);
    for (const [op, input, open] of [['export_presentation', {}, base64 => openFile(call, base64)], ...['potx', 'thmx'].map(kind => ['export_template', { kind }, base64 => openFile(call, base64, { kind })])]) {
      const { base64 } = await requestCore({ op, ...input, document: await call('get_document', { deck_id }) });
      await unchanged((await open(base64)).deck_id);
    }
    const plain = await call('compile_report', { report: { title: 'Synthetic', subtitle: '', period: '', source: '', sections: [{ title: 'Statement', layout: 'statement', body: ['Synthetic'] }] } });
    assert.equal((await call('get_design', { deck_id: plain.deck_id, detail: 'full' })).design, null);
    assert.match(await refused('get_design', { deck_id, preset_id: 'trust' }), /not both/);
    for (const more of [{ detail: 'full' }, { component_profile: 'technical_briefing' }]) assert.match(await refused('get_design', more), /belong to deck_id/);
  } finally { await client.close(); }
});

test('MCP bounded graph annotations honor small fonts and report actionable group bounds', async () => {
  const client = new Client({ name: 'bounded-graph-feedback-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic small graph annotations' });
    const current = await call('get_document', { deck_id });
    const slide_id = current.deck.slides[0].id;
    const spec = { version: 1, title: 'Small annotations', show_title: false, nodes: [
      { id: 'source', label: 'Source', x: 48, y: 40, width: 200, height: 96, group: 'boundary' },
      { id: 'target', label: 'Target', x: 560, y: 240, width: 220, height: 112, group: 'boundary' },
    ], edges: [{ id: 'flow', source: 'source', target: 'target', label: 'HTTPS', label_font_size: 11, badge: { number: 2, position: 0.75, font_size: 11 } }],
    groups: [{ id: 'boundary', label: 'Boundary', x: 0, y: 10, width: 1000, height: 450, padding: 12, header_height: 30, header_font_size: 11 }] };
    const operation = { op: 'add_graph', slide_id, id: 'architecture', spec, layout: { x: 64, y: 144, width: 1152, height: 512, show_title: false } };
    await call('apply_operations', { deck_id, expected_revision: current.revision, expected_hash: current.hash, operations: [operation] });
    const inserted = await call('get_document', { deck_id });
    const children = inserted.deck.slides[0].elements[0].children;
    for (const suffix of ['-et-flow', '-eb-flow', '-g-boundary']) assert.equal(children.find(child => child.id.endsWith(suffix)).font_size, 11);
    const invalid = structuredClone(operation);
    invalid.id = 'invalid'; invalid.spec.nodes[0].x = 8;
    const rejected = await client.callTool({ name: 'apply_operations', arguments: { deck_id, expected_revision: inserted.revision, expected_hash: inserted.hash, operations: [invalid] } });
    assert.equal(rejected.isError, true);
    const error = JSON.stringify(rejected.content);
    for (const detail of ['source', 'boundary', 'x >= 12', 'y >= 40', 'actual x=8, y=40']) assert.ok(error.includes(detail), error);
    assert.deepEqual(await call('get_document', { deck_id }), inserted);
    await call('undo', { deck_id });
    assert.equal((await call('get_document', { deck_id })).hash, current.hash);
  } finally { await client.close(); }
});

test('MCP layout preflight reports rounded-container warnings and informational badges without mutation', async () => {
  const client = new Client({ name: 'layout-preflight-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic layout checks' });
    const current = await call('get_document', { deck_id });
    await call('apply_operations', { deck_id, expected_revision: current.revision, expected_hash: current.hash, operations: [{ op: 'add_elements', slide_id: current.deck.slides[0].id, elements: [
      { type: 'shape', id: 'card', preset: 'roundRect', x: 40, y: 40, width: 400, height: 240, fill: 'FFFFFF', stroke: '087F73', stroke_width: 2, text: '', font_size: 16, color: '000000', bold: false },
      { type: 'rect', id: 'accent', x: 40, y: 40, width: 8, height: 240, fill: '087F73' },
      { type: 'connector', id: 'route', x: 100, y: 216, width: 220, height: 0.01, color: '000000', stroke_width: 2, arrow: true },
      { type: 'shape', id: 'badge', preset: 'ellipse', x: 200, y: 200, width: 32, height: 32, fill: '087F73', stroke: '087F73', stroke_width: 1, text: '2', font_size: 12, color: 'FFFFFF', bold: true },
    ] }] });
    const before = await call('get_document', { deck_id, history: true });
    const { layout: result } = await call('preflight_presentation', { deck_id, options: { page_indices: [0] } });
    assert.ok(result.checks.includes('container_clearance'));
    assert.ok(result.findings.some(finding => finding.code === 'CONTAINER_CORNER_OVERFLOW' && finding.severity === 'warning' && finding.element_ids.join(',') === 'accent,card'));
    assert.ok(result.findings.some(finding => finding.code === 'CONNECTOR_BADGE_OVERLAP' && finding.severity === 'info' && finding.element_ids.join(',') === 'badge,route'));
    assert.equal(result.hash, before.document.hash);
    assert.equal(result.office_visual_parity, false);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
  } finally { await client.close(); }
});

test('P0 MCP guided options, diagnostics and staged revisions form a guarded visual loop', async () => {
  const client = new Client({ name: 'authoring-loop-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const prompts = await client.listPrompts();
    assert.ok(prompts.prompts.some(prompt => prompt.name === 'author_presentation'));
    const workflow = await client.getPrompt({ name: 'author_presentation' });
    assert.match(workflow.messages[0].content.text, /preview_slide_revision/);
    const resource = await client.readResource({ uri: 'aislide://authoring/workflow' });
    assert.match(resource.contents[0].text, /preflight_presentation/);
    const input = structuredClone(guidedExamples().find(input => input.profile_id === 'event-talk'));
    input.authoring = { context: 'projection', body_font_min: 24, density: 'comfortable', spacing: 'standard' };
    input.slides[0].speaker_notes = 'Synthetic speaker notes supplied through MCP.';
    const review = await call('validate_guided_presentation', { input });
    assert.equal(review.ready, true, JSON.stringify(review));
    const created = await call('create_guided_presentation', { input });
    const deck_id = created.deck_id;
    const before = await call('get_document', { deck_id, history: true });
    assert.match(before.document.deck.slides[0].notes, /Synthetic speaker notes/);
    const slide = before.document.deck.slides[0];
    const target = slide.elements.find(element => element.type === 'text' && element.id.endsWith('-headline')) ?? slide.elements.find(element => element.type === 'text');
    assert.ok(target);
    const { layout: diagnostics } = await call('preflight_presentation', { deck_id, options: { page_indices: [0], min_font_size: 24 } });
    assert.equal(diagnostics.hash, before.document.hash);
    assert.equal(diagnostics.office_visual_parity, false);
    assert.ok(diagnostics.checks.includes('renderer_warnings'));
    const args = { deck_id, expected_revision: before.document.revision, expected_hash: before.document.hash, slide_id: slide.id, edits: [{ op: 'replace_text', id: target.id, text: 'Revised synthetic headline' }], max_dimension: 640 };
    const response = await client.callTool({ name: 'preview_slide_revision', arguments: args });
    assert.ok(!response.isError, JSON.stringify(response.content));
    assert.equal(response.content.filter(block => block.type === 'image').length, 2);
    const candidate = JSON.parse(response.content[0].text);
    assert.ok(candidate.candidate_id);
    assert.notEqual(candidate.before.images[0].sha256, candidate.after.images[0].sha256);
    assert.ok(candidate.expires_in_seconds > 0);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    const other = await call('create_presentation', { title: 'Other document' });
    assert.equal((await client.callTool({ name: 'apply_slide_revision', arguments: { deck_id: other.deck_id, candidate_id: candidate.candidate_id, expected_revision: 0, expected_hash: before.document.hash } })).isError, true);
    const apply = { deck_id, candidate_id: candidate.candidate_id, expected_revision: before.document.revision, expected_hash: before.document.hash };
    const applied = await call('apply_slide_revision', apply);
    assert.equal(applied.hash, candidate.candidate_hash);
    assert.equal(applied.revision, before.document.revision + 1);
    assert.equal((await call('get_document', { deck_id, history: true })).past.length, before.past.length + 1);
    assert.equal((await client.callTool({ name: 'apply_slide_revision', arguments: apply })).isError, true);
    await call('undo', { deck_id });
    assert.equal((await call('get_document', { deck_id })).hash, before.document.hash);
    const current = await call('get_document', { deck_id });
    const stale = await call('preview_slide_revision', { ...args, expected_revision: current.revision });
    await edit(call, 'update_notes', { deck_id, expected_revision: current.revision, slide_id: slide.id, notes: 'Later edit' });
    assert.equal((await client.callTool({ name: 'apply_slide_revision', arguments: { ...apply, candidate_id: stale.candidate_id, expected_revision: current.revision } })).isError, true);
    for (const invalid of [{ authoring: { body_font_min: 41 } }, { authoring: { unknown: true } }]) {
      assert.equal((await client.callTool({ name: 'create_guided_presentation', arguments: { input: { ...input, ...invalid } } })).isError, true);
    }
    const tools = (await client.listTools()).tools;
    for (const name of ['preflight_presentation', 'preview_slide_revision']) assert.equal(tools.find(tool => tool.name === name).annotations.readOnlyHint, true);
    assert.equal(tools.find(tool => tool.name === 'apply_slide_revision').annotations.readOnlyHint, false);
  } finally { await client.close(); }
});

test('MCP guided ledger notes separate presenter text and preserve native creation records', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-guided-notes-mcp-'));
  const client = new Client({ name: 'guided-notes-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory, '--asset-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  const template = structuredClone(guidedExamples().find(input => input.profile_id === 'status-report'));
  template.slides = [template.slides[0]];
  const speaker = 'Synthetic comparison only.\nExplain the evidence before the recommendation.';
  try {
    await client.connect(transport);
    for (const mode of ['full', 'summary', 'none']) {
      const input = { ...structuredClone(template), authoring: { ledger_notes: mode } };
      input.slides[0].speaker_notes = speaker;
      assert.equal((await call('validate_guided_presentation', { input })).ready, true);
      const { deck_id } = await call('create_guided_presentation', { input });
      const original = await call('get_document', { deck_id });
      const notes = original.deck.slides[0].notes;
      if (mode === 'full') {
        assert.match(notes, /^Profile:/);
        assert.match(notes, /\nLedger:.*\nEvidence:/);
        assert.equal(Object.hasOwn(original, 'guided_record'), false);
      } else {
        assert.ok(notes.startsWith(speaker));
        assert.doesNotMatch(notes, /"body_paths"|"evidence_ids"/);
        if (mode === 'none') assert.equal(notes, speaker);
        assert.deepEqual(original.guided_record.input.evidence, input.evidence);
        assert.deepEqual(original.guided_record.input.slides[0].numbers, input.slides[0].numbers);
        assert.equal(Object.hasOwn(original.guided_record.input.slides[0], 'speaker_notes'), false);
      }
      const filename = `guided-notes-${mode}.pptx`;
      const saved = await call('export_file', { deck_id, filename });
      const bytes = await readFile(saved.path);
      assert.equal(bytes.subarray(0, 2).toString(), 'PK');
      const asset = await register(call, { path: filename });
      const reopened = await call('open_presentation', { asset_id: asset.asset_id });
      const native = await call('get_document', { deck_id: reopened.deck_id });
      assert.equal(native.deck.slides[0].notes, notes);
      assert.deepEqual(native.guided_record, original.guided_record);
      assert.deepEqual(await readFile(saved.path), bytes);
      await call('apply_operations', { deck_id, expected_revision: original.revision, expected_hash: original.hash, operations: [{ op: 'update_notes', slide_id: original.deck.slides[0].id, notes: 'Later presenter edit' }] });
      assert.deepEqual((await call('get_document', { deck_id })).guided_record, original.guided_record);
      await call('undo', { deck_id });
      assert.equal((await call('get_document', { deck_id })).hash, original.hash);
      await call('close_deck', { deck_id: reopened.deck_id });
      await call('close_deck', { deck_id });
    }
    for (const mode of ['private', true, 1, {}, []]) {
      const input = { ...structuredClone(template), authoring: { ledger_notes: mode } };
      for (const name of ['validate_guided_presentation', 'create_guided_presentation']) {
        assert.equal((await client.callTool({ name, arguments: { input } })).isError, true);
      }
    }
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

// The input of issue 94 (synthetic): comparison panels with two and three items, and an icon column whose detail has four lines.
function issue94Input() {
  return {
    version: 1, title: 'Repro', language: 'ja', profile_id: 'technical-explainer', audience: '検証担当', purpose: '不具合の再現', governing_message: '合成データで不具合を再現する',
    authoring: { context: 'reading', headline_style: 'keyword', ledger_notes: 'summary' },
    evidence: [{ id: 'E1', kind: 'source', reference: 'synthetic', statement: '合成データ' }],
    slides: [
      { id: 'r1', section: '再現', headline: '左右の比較', question: '何が違うか', parent_message: 'governing', pattern_id: 'native-part', sentence_form: 'comparison', parallel_basis: '方式', transition: '次へ',
        support: [{ clause: '左右の比較', body_paths: ['/data/panels/0/items/0/text'], evidence_ids: ['E1'] }],
        part: { version: 1, preset: 'contrast/panels', title: '比較', data: { kind: 'comparison_panels', panels: [
          { label: '方式 A', items: [{ text: '項目 1' }, { text: '項目 2' }] },
          { label: '方式 B', items: [{ text: '項目 1' }, { text: '項目 2' }, { text: '項目 3' }] }] } } },
      { id: 'r2', section: '再現', headline: '三つの区分', question: '何があるか', parent_message: 'governing', pattern_id: 'native-part', sentence_form: 'explanation', parallel_basis: '区分', transition: '終わり',
        support: [{ clause: '三つの区分', body_paths: ['/data/items/0/label'], evidence_ids: ['E1'] }],
        part: { version: 1, preset: 'list-horizontal/icon-columns', title: '区分', data: { kind: 'icon_columns', items: [
          { label: '区分 1', detail: '製品 A\n製品 B\n製品 C\n製品 D' }, { label: '区分 2', detail: '製品 E' }] } } },
    ],
  };
}

test('issue 94 the line rules and the paired panel counts are published, and a changed shape is not accepted by the strict schema only', async () => {
  await feedbackMcpFixture(async ({ registrations }) => {
    const publish = name => z.toJSONSchema(registrations.get(name).config.inputSchema, { io: 'input' });
    const open = (root, schema) => resolveSchemaRef(root, schema);
    const variant = (root, schema, kind) => (open(root, schema).anyOf ?? open(root, schema).oneOf).map(branch => open(root, branch)).find(branch => branch.properties?.kind?.const === kind);
    const part = publish('create_part');
    const data = open(part, part.properties.spec.properties.data);
    const items = (kind, key = 'items') => open(part, open(part, variant(part, data, kind).properties[key]).items);
    const text = schema => { const value = open(part, schema); return value.anyOf ? open(part, value.anyOf.find(branch => branch.type !== 'null')) : value; };
    const oneLine = '^[^\\r\\n]*$';
    const threeLines = '^[^\\r\\n]*(\\n[^\\r\\n]*){0,2}$';
    assert.equal(text(items('icon_rows', 'rows').properties.detail).pattern, threeLines);
    assert.equal(text(items('icon_columns').properties.detail).pattern, threeLines);
    assert.equal(text(items('icon_columns').properties.detail).maxLength, 200);
    assert.equal(text(items('fact_columns').properties.value).pattern, oneLine);
    assert.equal(text(items('agenda').properties.meta).pattern, oneLine);
    assert.equal(text(items('agenda').properties.meta).maxLength, 16);
    assert.match(open(part, variant(part, data, 'comparison_panels').properties.panels).description, /same number of items/);

    // The patterns say what the rules say: no CR, at most three LF-separated lines, and none for a line.
    const detail = new RegExp(threeLines);
    const line = new RegExp(oneLine);
    const strictRow = detail => registrations.get('create_part').config.inputSchema.safeParse({ id: 'part', spec: { version: 1, preset: 'list/icon-rows', title: 'T', data: { kind: 'icon_rows', rows: [{ label: 'A', detail }, { label: 'B' }] } } }).success;
    const strictFact = value => registrations.get('create_part').config.inputSchema.safeParse({ id: 'part', spec: { version: 1, preset: 'list-horizontal/fact-columns', title: 'T', data: { kind: 'fact_columns', items: [{ value, label: 'A' }, { value: '2', label: 'B' }] } } }).success;
    for (const value of ['', 'a', 'a\nb\nc', 'a\nb\nc\nd', 'a\r\nb', 'a\rb', 'a\n', 'a\nb\n', 'a\nb\nc\n', '\n\n', '\n\n\n']) {
      assert.equal(detail.test(value), strictRow(value), `three lines: ${JSON.stringify(value)}`);
      // A fact value is required, so its lines are compared on text that is not blank.
      assert.equal(line.test(`x${value}`), strictFact(`x${value}`), `one line: ${JSON.stringify(`x${value}`)}`);
    }

    const guided = publish('validate_guided_presentation');
    const label = open(guided, open(guided, open(guided, guided.properties.input).properties.evidence).items).properties.label;
    assert.deepEqual([text(label).minLength, text(label).maxLength, text(label).pattern], [1, 60, oneLine]);
    assert.match(label.description ?? text(label).description, /source line/);
    // The tool that checks accepts a violation, the tools that create and edit do not, and what is published is the same.
    assert.deepEqual(publish('create_guided_presentation').properties.input, guided.properties.input);
    const violating = issue94Input();
    assert.equal(registrations.get('validate_guided_presentation').config.inputSchema.safeParse({ input: violating }).success, true);
    for (const name of ['create_guided_presentation']) assert.equal(registrations.get(name).config.inputSchema.safeParse({ input: violating }).success, false, name);
    assert.equal(registrations.get('create_part').config.inputSchema.safeParse({ id: 'part', spec: violating.slides[0].part }).success, false);
    // A rule is still not a way around what is structural.
    const broken = issue94Input();
    broken.slides[1].part.data.items[1].label = '';
    assert.equal(registrations.get('validate_guided_presentation').config.inputSchema.safeParse({ input: broken }).success, false);

    const graph = publish('create_graph');
    const node = open(graph, open(graph, graph.properties.spec.properties.nodes).items);
    assert.match(node.properties.y.description, /title band.*show_title is false.*512/);
    assert.match(node.properties.x.description, /1152/);
  });
});

test('issue 94 validate_guided_presentation reports a line rule or unpaired panels as diagnostics with their path, and create rejects them', async () => {
  const client = new Client({ name: 'issue94-rules', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const validate = async input => {
    const result = await client.callTool({ name: 'validate_guided_presentation', arguments: { input } });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const input = issue94Input();
    // An independent problem of the same input is still found: r2 says less than its headline does.
    input.slides[1].support[0].clause = '三つ';
    const review = await validate(input);
    assert.equal(review.ready, false);
    const parts = review.diagnostics.filter(diagnostic => diagnostic.code === 'PART_INVALID');
    assert.deepEqual(parts.map(({ slide_id, preset, path }) => ({ slide_id, preset, path })), [
      { slide_id: 'r1', preset: 'contrast/panels', path: '/data/panels/1/items' },
      { slide_id: 'r2', preset: 'list-horizontal/icon-columns', path: '/data/items/0/detail' },
    ], JSON.stringify(review));
    assert.equal(parts[0].message, 'Comparison panels require paired row counts');
    assert.equal(parts[1].message, 'Icon column detail allows at most three LF-separated lines');
    assert.ok(review.issues.includes('r1 / /data/panels/1/items: Comparison panels require paired row counts'), JSON.stringify(review.issues));
    assert.ok(review.issues.includes('r2 / /data/items/0/detail: Icon column detail allows at most three LF-separated lines'), JSON.stringify(review.issues));
    assert.ok(review.issues.some(issue => issue.startsWith('r2: ordered support clauses')), `the checks of the outline still run: ${JSON.stringify(review.issues)}`);
    assert.equal(review.issues.filter(issue => /paired row counts|three LF-separated lines|three lines/.test(issue)).length, 2, `core says the same thing a second time: ${JSON.stringify(review.issues)}`);
    assert.equal(review.diagnostics.length, parts.length, JSON.stringify(review.diagnostics));
    // The premise of the above: core meets the same two problems, names only the slides, and words them as mcp.mjs expects, so that they are not listed twice.
    const { requestCore } = await import('./core-client.mjs');
    const raw = await requestCore({ op: 'validate_guided_presentation', input });
    const named = raw.diagnostics.filter(diagnostic => diagnostic.code === 'PART_INVALID');
    assert.deepEqual(named.map(diagnostic => [diagnostic.slide_id, diagnostic.path]), [['r1', undefined], ['r2', undefined]], JSON.stringify(raw.diagnostics));
    for (const diagnostic of named) assert.match(diagnostic.message, /must use LF line breaks|allows at most three lines|must be one line|require paired row counts/);

    // Every violation of a part is listed, not only the first one core meets, and a one-line field says which one.
    const several = issue94Input();
    several.slides[1].part = { version: 1, preset: 'list-horizontal/fact-columns', title: '値', data: { kind: 'fact_columns', items: [{ value: '1\n2', label: '区分 1', detail: 'a\nb\nc\nd' }, { value: '3', label: '区分 2' }] } };
    several.slides[1].support[0].body_paths = ['/data/items/0/label'];
    const listed = await validate(several);
    assert.deepEqual(listed.diagnostics.filter(diagnostic => diagnostic.slide_id === 'r2').map(diagnostic => [diagnostic.path, diagnostic.message]), [
      ['/data/items/0/value', 'Fact value must be one line'],
      ['/data/items/0/detail', 'Fact detail allows at most three LF-separated lines'],
    ], JSON.stringify(listed));

    // Creation does not accept them: the strict input is what it was.
    const created = await client.callTool({ name: 'create_guided_presentation', arguments: { input: issue94Input() } });
    assert.equal(created.isError, true);
    assert.match(created.content[0].text, /paired row counts|three LF-separated lines/);

    // Once the input obeys the rules it is as ready as before, and nothing of the review changes.
    const fixed = issue94Input();
    fixed.slides[0].part.data.panels[1].items.pop();
    fixed.slides[1].part.data.items[0].detail = '製品 A\n製品 B\n製品 C';
    const ready = await validate(fixed);
    assert.equal(ready.ready, true, JSON.stringify(ready));
    assert.equal(ready.diagnostics, undefined);
    assert.deepEqual(ready.issues, []);
  } finally { await client.close(); }
});

test('issue 94 the diagnostics of the rules are listed in the order of the slides and counted with those that core left out', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const base = { review_required: [], semantic_truth_verified: false, office_visual_parity: false };
    const sentence = ({ slide_id, path, message }) => `${slide_id}${path ? ` / ${path}` : ''}: ${message}`;
    const own = [
      { code: 'PART_INVALID', slide_id: 'r1', preset: 'contrast/panels', message: 'comparison panels require paired row counts' },
      { code: 'PART_INVALID', slide_id: 'r2', preset: 'list-horizontal/icon-columns', message: 'a problem that the rules do not cover' },
    ];
    fixture.onRequest = request => request.op === 'validate_guided_presentation'
      ? { ...base, ready: false, issues: ['r2: ordered support clauses must reconstruct the whole headline', ...own.map(sentence), '7 more problems in the slides are not listed; fix the listed ones and validate again'], diagnostics: own }
      : { ready: true, op: request.op };
    const review = await call('validate_guided_presentation', { input: issue94Input() });
    assert.equal(review.ready, false);
    // Core's sentence for a rule is replaced by the one with the path; a problem that is not a rule stays where its slide is.
    assert.deepEqual(review.diagnostics.map(({ slide_id, path }) => [slide_id, path ?? null]), [['r1', '/data/panels/1/items'], ['r2', null], ['r2', '/data/items/0/detail']]);
    assert.deepEqual(review.issues, [
      'r2: ordered support clauses must reconstruct the whole headline',
      'r1 / /data/panels/1/items: Comparison panels require paired row counts',
      'r2: a problem that the rules do not cover',
      'r2 / /data/items/0/detail: Icon column detail allows at most three LF-separated lines',
      '7 more problems in the slides are not listed; fix the listed ones and validate again',
    ]);

    // At most 200 are listed, whoever found them, and what is cut is counted together with what core cut.
    const many = Array.from({ length: 200 }, (_, index) => ({ code: 'PART_TEXT_OVERFLOW', slide_id: 'r2', preset: 'list-horizontal/icon-columns', path: `/data/items/${index % 2}/label`, message: `text ${index}`, measured_px: 90, available_px: 80 }));
    fixture.onRequest = () => ({ ...base, ready: false, issues: [...many.map(sentence), '3 more problems in the slides are not listed; fix the listed ones and validate again'], diagnostics: many });
    const cut = await call('validate_guided_presentation', { input: issue94Input() });
    assert.equal(cut.diagnostics.length, 200);
    assert.equal(cut.diagnostics[0].slide_id, 'r1', 'the slide that comes first comes first');
    assert.deepEqual(cut.issues.slice(0, 200), cut.diagnostics.map(sentence), 'every sentence has its diagnostic');
    assert.equal(cut.issues.length, 201);
    assert.equal(cut.issues.at(-1), '5 more problems in the slides are not listed; fix the listed ones and validate again');
  });
});

test('issue 93 an evidence label is published and shown on the source line, and a label that is not one line is reported', async () => {
  const client = new Client({ name: 'issue93-label', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, input) => {
    const result = await client.callTool({ name, arguments: { input } });
    return { result, body: result.isError ? undefined : JSON.parse(result.content[0].text) };
  };
  try {
    await client.connect(transport);
    const input = issue94Input();
    input.slides = [input.slides[1]];
    input.slides[0].part.data.items[0].detail = '製品 A';
    input.slides[0].transition = '終わり';
    input.evidence = [{ id: 'E1', kind: 'source', reference: 'Synthetic design note A https://example.com/docs/synthetic/design-note-a '.repeat(8).trim(), label: '設計メモ A', statement: '合成データ' }];
    const review = (await call('validate_guided_presentation', input)).body;
    assert.equal(review.ready, true, JSON.stringify(review));
    assert.equal(review.warnings, undefined, 'the label is short enough: the line does not need to fall back');
    const created = await call('create_guided_presentation', input);
    assert.ok(!created.result.isError, JSON.stringify(created.result.content));
    const document = await (async () => {
      const { deck_id } = created.body;
      const fetched = await client.callTool({ name: 'get_document', arguments: { deck_id } });
      return JSON.parse(fetched.content[0].text);
    })();
    assert.equal(document.deck.slides[0].elements.find(element => element.id === 'source').text, '[E1] 設計メモ A');

    // Without the label the same reference does not fit, and the review says what happened.
    delete input.evidence[0].label;
    const shortened = (await call('validate_guided_presentation', input)).body;
    assert.equal(shortened.ready, true, JSON.stringify(shortened));
    assert.deepEqual(shortened.warnings.map(({ code, slide_id, field, evidence_ids }) => ({ code, slide_id, field, evidence_ids })), [{ code: 'SOURCE_LINE_SHORTENED', slide_id: 'r2', field: 'source', evidence_ids: ['E1'] }]);

    // A label on two lines is the author's to correct: it is a problem of the input, reported as one, not a refusal of the call.
    input.evidence[0].label = '設計\nメモ';
    const multiline = (await call('validate_guided_presentation', input)).body;
    assert.equal(multiline.ready, false);
    assert.ok(multiline.issues.includes('evidence label must be one line'), JSON.stringify(multiline.issues));
    assert.equal((await call('create_guided_presentation', input)).result.isError, true);
    input.evidence[0].label = 'x'.repeat(61);
    assert.equal((await call('validate_guided_presentation', input)).result.isError, true, 'the length is part of the structure');
  } finally { await client.close(); }
});

test('issues 97-105 MCP preserves paragraph styles, rehomes or reports dropped table headers, rejects layoutless table overflow and cleans provenance', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-issues-97-105-'));
  const client = new Client({ name: 'issues-97-105', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Issues 97-105' });

    // #104: replace_text_content preserves paragraph 2's style even when neither prefix nor suffix matches.
    let step = await edit(call, 'add_elements', {
      deck_id, expected_revision: 0, slide_id: 'slide-1',
      elements: [{
        type: 'text', id: 'cite', x: 64, y: 40, width: 800, height: 80, text: '見出しA\nhttps://example.com/a',
        font_size: 20, color: '1F2933', bold: true,
        format: { paragraphs: [
          { runs: [{ text: '見出しA', style: { bold: true, color: '1F2933', font_size: 20 } }] },
          { runs: [{ text: 'https://example.com/a', style: { bold: false, color: '6B7280', font_size: 14 } }] },
        ] },
      }],
    });
    step = await call('replace_text_content', { deck_id, expected_revision: step.revision, slide_id: 'slide-1', id: 'cite', text: '別の見出しB\nhttps://example.org/b' });
    const afterReplace = await call('get_document', { deck_id });
    const citeParagraphs = afterReplace.deck.slides[0].elements.find(el => el.id === 'cite').format.paragraphs;
    assert.deepEqual(
      citeParagraphs.map(p => ({ bold: p.runs[0].style.bold, color: p.runs[0].style.color, font_size: p.runs[0].style.font_size })),
      [{ bold: true, color: '1F2933', font_size: 20 }, { bold: false, color: '6B7280', font_size: 14 }],
    );

    // #99 & #100: matrix/labeled sets table headers automatically, rejects layoutless cell overflow, and reports droppedReview when replaced by a non-table preset.
    // A row with more lines gets more height, so it takes 24 of them.
    const overflowingMatrix = {
      version: 1, preset: 'matrix/labeled', title: '比較',
      data: {
        kind: 'matrix', rows: ['行 1', '行 2', '行 3', '行 4'], columns: ['列 A', '列 B', '列 C'], corner_label: '観点',
        cells: [['値 1A', '値 1B', '値 1C'], [Array.from({ length: 24 }, (_, index) => String.fromCharCode(65 + index)).join('\n'), '値 2B', '値 2C'], ['値 3A', '値 3B', '値 3C'], ['値 4A', '値 4B', '値 4C']],
      },
    };
    await assert.rejects(() => edit(call, 'add_part', { deck_id, expected_revision: step.revision, slide_id: 'slide-1', id: 'mx', spec: overflowingMatrix }), /cells\[1\]\[0\]/);

    const validMatrix = {
      version: 1, preset: 'matrix/labeled', title: '比較',
      data: { kind: 'matrix', rows: ['行 1', '行 2'], columns: ['列 A', '列 B'], corner_label: '観点', cells: [['短 A', '短 B'], ['短 C', '短 D']] },
    };
    step = await edit(call, 'add_part', { deck_id, expected_revision: step.revision, slide_id: 'slide-1', id: 'mx', spec: validMatrix });
    const a11y = (await call('preflight_presentation', { deck_id, checks: ['accessibility'] })).accessibility;
    assert.ok(a11y.issues.every(issue => issue.code !== 'table_headers_unknown'), JSON.stringify(a11y.issues));

    await assert.rejects(() => edit(call, 'update_part', { deck_id, expected_revision: step.revision, slide_id: 'slide-1', id: 'mx', spec: overflowingMatrix }), /cells\[1\]\[0\]/);

    step = await edit(call, 'update_part', {
      deck_id, expected_revision: step.revision, slide_id: 'slide-1', id: 'mx',
      spec: { ...validMatrix, preset: 'matrix/balanced' },
    });
    assert.equal(step.droppedReview.dropped.length, 1);
    assert.equal(step.droppedReview.dropped[0].kind, 'table_headers');
    assert.equal(step.droppedReview.dropped[0].part_id, 'mx');

    // #105: manually edit a part child so the part becomes stale, the check personal_data discloses stale_parts, and export_clean_copy removes provenance unless it is told what else to remove.
    const docBeforeEdit = await call('get_document', { deck_id });
    const mxTitleId = docBeforeEdit.deck.slides[0].elements.find(el => el.id === 'mx').children[0].id;
    step = await call('replace_text_content', { deck_id, expected_revision: step.revision, slide_id: 'slide-1', id: mxTitleId, text: '手で直した見出し（合成）' });
    const inspected = (await call('preflight_presentation', { deck_id, checks: ['personal_data'] })).personal_data;
    const definition = inspected.findings.find(finding => finding.category === 'definition');
    assert.deepEqual([definition.preselected, definition.aislide_provenance, definition.stale_parts], [true, true, 1]);

    const cleaned = await call('export_clean_copy', { deck_id, expected_revision: step.revision, confirmed: true, filename: 'clean.pptx' });
    assert.ok(cleaned.warnings?.some(w => w.includes('AISlide provenance metadata was removed')), JSON.stringify(cleaned));
    assert.equal(cleaned.inspection.findings.find(finding => finding.category === 'definition').count, 0);
  } finally { await client.close(); }
});

test('P0 MCP previews return bounded images without changing documents or writing files', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-preview-mcp-'));
  const client = new Client({ name: 'preview-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const created = await call('create_presentation', { title: 'Preview only' });
    const deck_id = created.deck_id;
    await call('edit_slides', { deck_id, expected_revision: 0, operations: [{ op: 'duplicate', slide_id: 'slide-1', id: 'second' }] });
    const before = await call('get_document', { deck_id, history: true });
    const options = { page_indices: [1, 0], max_dimension: 640, layout: 'contact_sheet' };
    const result = await client.callTool({ name: 'preview_presentation', arguments: { deck_id, options, detail: 'full' } });
    assert.ok(!result.isError, JSON.stringify(result.content));
    const metadata = JSON.parse(result.content[0].text);
    assert.equal(metadata.revision, before.document.revision);
    assert.equal(metadata.hash, before.document.hash);
    assert.deepEqual(metadata.pages.map(page => page.slide_id), ['second', 'slide-1']);
    assert.equal(metadata.office_visual_parity, false);
    assert.equal(metadata.images.length, 1);
    const images = result.content.filter(block => block.type === 'image');
    assert.equal(images.length, 1);
    assert.equal(images[0].mimeType, 'image/png');
    const sharp = (await import('sharp')).default;
    const decoded = await sharp(Buffer.from(images[0].data, 'base64')).metadata();
    assert.equal(decoded.width, metadata.images[0].width);
    assert.equal(decoded.height, metadata.images[0].height);
    assert.ok(decoded.width <= 640 && decoded.height <= 640);
    assert.ok(Buffer.byteLength(JSON.stringify(result)) <= 4 * 1048576);
    const plain = await client.callTool({ name: 'preview_presentation', arguments: { deck_id, options, include_images: false, detail: 'full' } });
    assert.ok(!plain.isError, JSON.stringify(plain.content));
    assert.equal(plain.content.length, 1);
    for (const invalid of [
      { options: { ...options, page_indices: [0, 0] } },
      { options: { ...options, page_indices: [2] } },
      { options: { ...options, page_indices: Array.from({ length: 9 }, (_, index) => index) } },
      { options: { ...options, max_dimension: 4096 } },
      { filename: '../preview.png' },
    ]) assert.equal((await client.callTool({ name: 'preview_presentation', arguments: { deck_id, options, detail: 'full', ...invalid } })).isError, true);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    assert.deepEqual(await readdir(directory), []);
    const tools = (await client.listTools()).tools;
    assert.equal(tools.find(tool => tool.name === 'preview_presentation').annotations.readOnlyHint, true);
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('P0 MCP revision capacity rejects the seventeenth candidate and releases stale candidates', async () => {
  const client = new Client({ name: 'candidate-capacity-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Candidate budgets' });
    await call('apply_transaction', { deck_id, expected_revision: 0, operations: [{ op: 'add', path: '/deck/slides/0/elements/-', value: { type: 'text', id: 'target', x: 20, y: 20, width: 300, height: 60, text: 'Before', font_size: 24, color: '000000', bold: false } }] });
    const before = await call('get_document', { deck_id, history: true });
    const request = { deck_id, expected_revision: before.document.revision, expected_hash: before.document.hash, slide_id: 'slide-1', edits: [{ op: 'replace_text', id: 'target', text: 'After' }], max_dimension: 160, include_images: false };
    const candidates = [];
    for (let index = 0; index < 16; index++) candidates.push(await call('preview_slide_revision', request));
    const rejected = await client.callTool({ name: 'preview_slide_revision', arguments: request });
    assert.equal(rejected.isError, true); assert.match(rejected.content[0].text, /16 live/);
    assert.deepEqual(await call('get_document', { deck_id, history: true }), before);
    await edit(call, 'update_notes', { deck_id, expected_revision: before.document.revision, slide_id: 'slide-1', notes: 'New base' });
    const current = await call('get_document', { deck_id });
    const fresh = await call('preview_slide_revision', { ...request, expected_revision: current.revision, expected_hash: current.hash });
    assert.ok(fresh.candidate_id);
    assert.equal((await client.callTool({ name: 'apply_slide_revision', arguments: { deck_id, candidate_id: candidates[0].candidate_id, expected_revision: current.revision, expected_hash: current.hash } })).isError, true);
    await call('close_deck', { deck_id });
    assert.equal((await client.callTool({ name: 'apply_slide_revision', arguments: { deck_id, candidate_id: fresh.candidate_id, expected_revision: current.revision, expected_hash: current.hash } })).isError, true);
  } finally { await client.close(); }
});

test('a new chart gets its look through MCP and the answer says what was filled in', async () => {
  const client = new Client({ name: 'chart-look-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => { const result = await client.callTool({ name, arguments: args }); assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text); };
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic chart look' });
    const guard = async () => { const { revision, hash } = await call('get_document', { deck_id }); return { deck_id, expected_revision: revision, expected_hash: hash }; };
    const apply = async (...operations) => call('apply_operations', { ...await guard(), operations });
    const refused = async (pattern, operation) => {
      const before = await guard();
      const result = await client.callTool({ name: 'apply_operations', arguments: { ...before, operations: [operation] } });
      assert.equal(result.isError, true); assert.match(result.content[0].text, pattern);
      assert.deepEqual(await guard(), before);
    };
    const chart = { type: 'chart', y: 120, width: 560, height: 420, categories: ['North', 'East', 'South'] };
    const sales = { name: 'Sales (units)', values: [3, 5, 4] };
    const update = { op: 'update_chart', slide_id: 'slide-1', id: 'several' };
    const added = await apply({ op: 'add_elements', slide_id: 'slide-1', elements: [
      { ...chart, id: 'several', x: 60, kind: 'column', series: [sales, { name: 'Plan', values: [4, 4, 4], color: '@accent1' }, { name: 'Last year', values: [1, 2, 3] }] },
      { ...chart, id: 'single', x: 660, kind: 'bar', series: [sales], options: { style: { highlight: [1] } } },
    ] });
    assert.deepEqual(added.charts, [
      { slide_id: 'slide-1', id: 'several', colors: ['@accent2', '@accent1', '@accent3'], style: { text_size: 16 } },
      { slide_id: 'slide-1', id: 'single', colors: ['@accent1'], style: { text_size: 16, highlight: [1] } },
    ]);
    const turned = await apply({ ...update, kind: 'doughnut', series: [sales], options: { style: { highlight: [0], text_size: 18 } } });
    assert.deepEqual(turned.charts, [{ slide_id: 'slide-1', id: 'several', colors: ['@accent2'], style: { text_size: 18, highlight: [0] } }]);
    assert.deepEqual((await apply({ ...update, options: { style: { highlight: [] } } })).charts[0].style, { text_size: 18 });
    await refused(/highlight needs one series/, { ...update, kind: 'area', options: { style: { highlight: [0] } } });
    await refused(/highlight/, { ...update, options: { style: { highlight: [3] } } });
    await refused(/text_size/, { ...update, options: { style: { text_size: 7 } } });
    await refused(/series_title is not available for waterfall, funnel/, { ...update, kind: 'funnel', options: { style: { series_title: false } } });
    assert.deepEqual((await apply({ ...update, options: { style: { highlight: [0] } } }, { ...update, kind: 'funnel' })).charts.at(-1).style, { text_size: 18 }, 'a chartEx kind keeps the text size and has no highlight');
    const bridge = { ...update, id: 'single' };
    const steps = await apply({ ...bridge, kind: 'waterfall', series: [{ ...sales, values: [5, -2, 3] }], options: { waterfall_totals: [2] } });
    assert.deepEqual(steps.charts[0].style, { text_size: 16, fall_color: '@accent4' }, 'the answer names the accent of the falls');
    assert.deepEqual((await apply({ ...bridge, options: { style: { fall_color: 'C00000' } } })).charts[0].style, { text_size: 16, fall_color: 'C00000' });
    const plan = { name: 'Plan', values: [4, 4, 4] };
    const second = await apply({ ...update, kind: 'column', options: { style: { highlight: [0] } } }, { ...update, series: [sales, plan], options: { style: { highlight: null } } });
    assert.deepEqual(second.charts.at(-1).style, { text_size: 18 }, 'an edit never fails because of a highlight that it does not ask for');
    assert.deepEqual(second.renderWarnings.warnings.filter(({ code }) => code === 'CHART_HIGHLIGHT_DROPPED').map(({ element_id, page_index }) => [element_id, page_index]), [['several', 0]]);
    await refused(/highlight: \[\]/, { ...update, options: { style: { highlight: [0] } } });

    // A deck from outside keeps its charts plain; only the missing color is filled in. The look comes with the first call that asks for it.
    const { deck } = await call('get_document', { deck_id });
    deck.slides[0].elements = [{ ...chart, id: 'plain', x: 60, kind: 'column', series: [sales] }];
    const { expected_revision } = await guard();
    await call('apply_transaction', { deck_id, expected_revision, operations: [{ op: 'replace', path: '/deck', value: deck }] });
    const plain = async () => (await call('get_document', { deck_id })).deck.slides[0].elements[0];
    assert.deepEqual([(await plain()).series[0].color, (await plain()).options?.style], ['@accent1', undefined]);
    const single = async options => edit(call, 'update_chart', { ...await guard(), slide_id: 'slide-1', id: 'plain', ...options });
    assert.deepEqual((await single({ series: [{ ...sales, values: [6, 5, 4] }] })).charts, [{ slide_id: 'slide-1', id: 'plain', colors: ['@accent1'] }]);
    assert.deepEqual((await single({ options: { style: {} } })).charts[0].style, { text_size: 16 });
    await single({ options: { primary_axis: { max: 50 } } });
    assert.match((await single({ kind: 'pie' })).renderWarnings.warnings.find(({ code }) => code === 'CHART_SETTINGS_LEFT_OUT').message, /left out: primary_axis\.max$/);
  } finally { await client.close(); }
});

test('G25 G27 MCP notes and auxiliary masters are strict atomic operations', async () => {
  const client = new Client({ name: 'native-notes-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => { const result = await client.callTool({ name, arguments: args }); assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text); };
  try {
    await client.connect(transport);
    const created = await call('create_presentation', { title: 'Synthetic rich notes' });
    const before = await call('get_document', { deck_id: created.deck_id });
    const paragraphs = [{ runs: [{ text: 'Notes', style: { bold: true } }] }];
    await call('update_rich_notes', { deck_id: created.deck_id, expected_revision: 0, slide_id: 'slide-1', paragraphs });
    const updated = await call('get_document', { deck_id: created.deck_id });
    assert.equal(updated.deck.slides[0].notes, 'Notes');
    for (const extra of [{ expected_revision: 0 }, { unknown: true }]) {
      const result = await client.callTool({ name: 'update_rich_notes', arguments: { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', paragraphs, ...extra } });
      assert.equal(result.isError, true);
    }
    const design = { width: 720, height: 960, handout_master: { name: 'Handout', background: '@lt1', theme: before.deck.design.theme, elements: [] } };
    await call('update_auxiliary_design', { deck_id: created.deck_id, expected_revision: 1, design });
    assert.equal((await call('get_document', { deck_id: created.deck_id })).deck.auxiliary_design.handout_master.name, 'Handout');
    await call('undo', { deck_id: created.deck_id });
    assert.equal((await call('get_document', { deck_id: created.deck_id })).hash, updated.hash);
  } finally { await client.close(); }
});

test('G23 G25 MCP master fields and themes use strict typed revisioned tools', async () => {
  const client = new Client({ name: 'design-fields-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => { const result = await client.callTool({ name, arguments: args }); assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text); };
  try {
    await client.connect(transport);
    const created = await call('create_presentation', { title: 'Synthetic master fields' });
    const design = await requestCore({ op: 'design_defaults' });
    await call('update_design', { deck_id: created.deck_id, expected_revision: 0, design });
    const before = await call('get_document', { deck_id: created.deck_id });
    const field = { master_id: 'master-1', kind: 'slide_number', reference_date: '2026-09-18' };
    assert.equal((await client.callTool({ name: 'set_design_field', arguments: { deck_id: created.deck_id, expected_revision: before.revision, field: { ...field, unknown: true } } })).isError, true);
    await call('set_design_field', { deck_id: created.deck_id, expected_revision: before.revision, field });
    const updated = await call('get_document', { deck_id: created.deck_id });
    assert.ok(updated.deck.slides[0].elements.some(element => element.format?.paragraphs?.some(paragraph => paragraph.runs.some(run => run.field?.kind === 'slidenum'))));
    assert.equal((await client.callTool({ name: 'set_master_theme', arguments: { deck_id: created.deck_id, expected_revision: before.revision, master_id: 'master-1', theme: null } })).isError, true);
    await call('undo', { deck_id: created.deck_id });
    assert.equal((await call('get_document', { deck_id: created.deck_id })).hash, before.hash);
  } finally { await client.close(); }
});

test('MCP takes the frame of a turned object that begins beyond the edge of the page', async () => {
  const client = new Client({ name: 'turned-object-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const run = async (name, args) => client.callTool({ name, arguments: args });
  // PowerPoint writes such a frame for a date that stands at the side of a page: what is drawn covers 40 by 300 px from 11.2, 170 on.
  const upright = { type: 'text', id: 'note', x: 400, y: 300, width: 300, height: 40, text: 'Note', font_size: 16, color: '@dk1', bold: false };
  const date = { ...upright, id: 'date', x: -118.8, text: '2026', visual: { rotation: 90 } };
  try {
    await client.connect(transport);
    const { deck_id } = JSON.parse((await run('create_presentation', { title: 'A turned object' })).content[0].text);
    let revision = 0;
    const call = async (name, args) => JSON.parse((await run(name, args)).content[0].text);
    const change = async (name, args) => {
      const result = await (name === 'edit_selection' ? run(name, { deck_id, expected_revision: revision, ...args }) : edit(call, name, { deck_id, expected_revision: revision, ...args }, run));
      assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`); revision++;
      const { deck } = JSON.parse((await run('get_document', { deck_id })).content[0].text);
      return deck.slides[0].elements.find(element => element.id === 'date');
    };
    const frame = ({ x, y, width, height }) => ({ x, y, width, height });
    assert.deepEqual(frame(await change('add_elements', { slide_id: 'slide-1', elements: [date, upright] })), frame(date));
    assert.deepEqual(frame(await change('set_frame', { slide_id: 'slide-1', id: 'date', frame: { x: -120, y: 280, width: 300, height: 40 } })), { x: -120, y: 280, width: 300, height: 40 });
    assert.deepEqual(frame(await change('edit_selection', { slide_id: 'slide-1', operation: { op: 'resize', ids: ['date'], x: -60, y: 300, width: 150, height: 20 } })), { x: -60, y: 300, width: 150, height: 20 });
    // The object itself stays on the page, and so does an upright one.
    for (const [id, x] of [['date', -300], ['note', -10]]) {
      const refused = await edit(call, 'set_frame', { deck_id, expected_revision: revision, slide_id: 'slide-1', id, frame: { x, y: 300, width: 150, height: 20 } }, run);
      assert.ok(refused.isError && /below 0|must lie inside|frame/i.test(refused.content[0].text), refused.content[0].text);
    }
  } finally { await client.close(); }
});

test('MCP edit_vector is a strict read-only candidate and cell batches are atomic and undoable', async () => {
  const client = new Client({ name: 'cell-path-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text);
  };
  const table = { type: 'table', id: 'table', x: 40, y: 80, width: 600, height: 200, font_size: 20, rows: [['A', ''], ['', '']], format: { merges: [{ row: 0, column: 0, row_span: 1, col_span: 2 }], cells: [{ row: 0, column: 0, style: { fill: '@accent2', text_format: { paragraphs: [{ runs: [{ text: 'A', style: { italic: true } }] }] } } }] } };
  const polygon = { type: 'polygon', id: 'polygon', x: 40, y: 320, width: 300, height: 200, points: [[0, 0], [1, 0], [0, 1]], fill: '@accent1', stroke: '@dk1', stroke_width: 1, visual: { opacity: 0.5 } };
  const path = { commands: [{ op: 'move', point: [0, 0] }, { op: 'quadratic', control: [0.5, 0], point: [1, 1] }, { op: 'line', point: [0, 1] }, { op: 'close' }] };
  try {
    await client.connect(transport);
    const tools = (await client.listTools()).tools;
    assert.equal(tools.find(tool => tool.name === 'edit_vector')?.annotations?.readOnlyHint, true);
    const created = await call('create_presentation', { title: 'Cell path test' });
    await call('apply_transaction', { deck_id: created.deck_id, expected_revision: 0, operations: [{ op: 'add', path: '/deck/slides/0/elements/-', value: table }, { op: 'add', path: '/deck/slides/0/elements/-', value: polygon }] });
    const before = await call('get_document', { deck_id: created.deck_id });
    const vector = await call('edit_vector', { element: polygon, path });
    assert.deepEqual(vector.visual, { ...polygon.visual, path });
    assert.deepEqual(vector.points, [[0, 0], [0.5, 0], [1, 1], [0, 1]]);
    assert.deepEqual(await call('get_document', { deck_id: created.deck_id }), before);
    for (const [name, args] of [
      ['edit_vector', { element: { ...polygon, unknown: true }, path }],
      ['edit_vector', { element: polygon, path: { ...path, unknown: true } }],
      ['edit_vector', { element: polygon, path, unknown: true }],
      ['edit_table', { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'table', operations: [{ op: 'set_cell_text', row: 0, column: 0, text: 'Changed' }, { op: 'set_cell_text', row: 0, column: 1, text: 'Follower' }] }],
      ['edit_table', { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'table', operations: [{ op: 'set_cell_text', row: 0, column: 0, text: 'Changed', unknown: true }] }],
    ]) assert.equal((await client.callTool({ name, arguments: args })).isError, true, name);
    assert.deepEqual(await call('get_document', { deck_id: created.deck_id }), before);
    await call('edit_table', { deck_id: created.deck_id, expected_revision: 1, slide_id: 'slide-1', id: 'table', operations: [{ op: 'set_cell_text', row: 0, column: 0, text: 'Changed' }] });
    const [cell] = (await call('get_document', { deck_id: created.deck_id })).deck.slides[0].elements;
    assert.deepEqual([cell.rows[0][0], cell.format.cells[0].style.text_format.paragraphs[0].runs[0].style.italic], ['Changed', true]);
    await call('undo', { deck_id: created.deck_id });
    assert.equal((await call('get_document', { deck_id: created.deck_id })).hash, before.hash);
  } finally { await client.close(); }
});

test('MCP static export preflights every output and verifies recovery without replacing decks', async () => {
  const directory = await realpath(await mkdtemp(join(tmpdir(), 'aislide-static-mcp-')));
  const client = new Client({ name: 'static-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content)); return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const tools = (await client.listTools()).tools;
    assert.ok(tools.some(tool => tool.name === 'export_file'));
    const created = await call('create_presentation', { title: 'Static MCP' });
    await call('edit_slides', { deck_id: created.deck_id, expected_revision: 0, operations: [{ op: 'duplicate', slide_id: 'slide-1', id: 'second' }] });
    const before = await call('get_document', { deck_id: created.deck_id });
    const request = { deck_id: created.deck_id, filename: 'pages.png', options: { page_indices: [1, 0], scale: 0.5 } };
    await writeFile(join(directory, 'pages-page-001.png'), 'existing', { flag: 'wx' });
    // A name that is taken is refused by name: the error does not show the output directory.
    const taken = await client.callTool({ name: 'export_file', arguments: request });
    assert.equal(taken.isError, true);
    assert.equal(taken.content[0].text, 'pages-page-001.png already exists in the output directory; choose another filename');
    assert.deepEqual(await readdir(directory), ['pages-page-001.png']);
    const exported = await call('export_file', { ...request, filename: 'new.png' });
    assert.deepEqual(exported.files.map(file => file.page_indices), [[1], [0]]);
    for (const file of exported.files) assert.equal((await readFile(file.path)).subarray(1, 4).toString(), 'PNG');
    const pdf = await call('export_file', { deck_id: created.deck_id, filename: 'new.pdf' });
    assert.equal(pdf.files.length, 1); assert.equal(pdf.pdf_text_outlined, true);
    assert.equal(pdf.pdf_searchable_text, true); assert.equal(pdf.pdf_selectable_text, true);
    assert.equal(pdf.pdf_tagged, true); assert.equal(pdf.pdf_semantic_overlay, true);
    assert.equal(pdf.pdf_editable_text, false); assert.equal(pdf.pdf_ua_certified, false);
    assert.equal((await readFile(pdf.files[0].path)).subarray(0, 5).toString(), '%PDF-');
    const [jpeg] = (await call('export_file', { ...request, filename: 'one.jpg', options: { page_indices: [0], jpeg_quality: 50 } })).files;
    assert.deepEqual([jpeg.filename, jpeg.mime_type, jpeg.path], ['one.jpg', 'image/jpeg', join(directory, 'one.jpg')]);
    for (const filename of ['wrong.gif', 'wrong.jpeg', '../bad.png', 'CON.png', 'options.pptx', 'options.potx']) {
      assert.equal((await client.callTool({ name: 'export_file', arguments: { ...request, filename } })).isError, true);
    }
    assert.equal((await client.callTool({ name: 'export_file', arguments: { ...request, options: { shell: true } } })).isError, true);
    const recovered = await call('recover_presentation', { document_json: JSON.stringify(before) });
    assert.notEqual(recovered.deck_id, created.deck_id);
    assert.deepEqual(await call('get_document', { deck_id: recovered.deck_id }), before);
    assert.equal((await client.callTool({ name: 'undo', arguments: { deck_id: recovered.deck_id } })).isError, true);
    assert.equal((await client.callTool({ name: 'recover_presentation', arguments: { document_json: JSON.stringify({ ...before, hash: '0'.repeat(64) }) } })).isError, true);
    assert.deepEqual(await call('get_document', { deck_id: created.deck_id }), before);
    assert.equal(await readFile(join(directory, 'pages-page-001.png'), 'utf8'), 'existing');
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
});

test('MCP generates, edits and saves with the GUI closed', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-mcp-'));
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'aislide-test', version: '1.0.0' });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const tools = await client.listTools();
    assert.ok(tools.tools.some((tool) => tool.name === 'compile_report'));
    const report = await requestCore({ op: 'sample' });
    const result = await call('compile_report', { report });
    assert.equal(result.slides, 12);
    await call('update_text', { deck_id: result.deck_id, slide_id: 's1', element_id: 'title', text: 'MCP edited title' });
    const deck = (await call('get_document', { deck_id: result.deck_id })).deck;
    assert.equal(deck.slides[0].elements.find((element) => element.id === 'title').text, 'MCP edited title');
    await call('export_file', { deck_id: result.deck_id, filename: 'test-report.pptx' });
    const bytes = await readFile(join(directory, 'test-report.pptx'));
    assert.equal(bytes.subarray(0, 2).toString(), 'PK');
    const duplicate = await client.callTool({ name: 'export_file', arguments: { deck_id: result.deck_id, filename: 'test-report.pptx' } });
    assert.equal(duplicate.isError, true);
    assert.deepEqual(await readFile(join(directory, 'test-report.pptx')), bytes);
    const traversal = await client.callTool({ name: 'export_file', arguments: { deck_id: result.deck_id, filename: '../escape.pptx' } });
    assert.equal(traversal.isError, true);
  } finally {
    await client.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test('a full preview of a deck of more than eight pages asks for its pages', async () => {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-validate-mcp-'));
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'aislide-validate-test', version: '1.0.0' });
  const raw = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return result.content[0].text;
  };
  try {
    await client.connect(transport);
    const compiled = JSON.parse(await raw('compile_report', { report: await requestCore({ op: 'sample' }) }));
    assert.equal(compiled.slides, 12);
    const deck_id = compiled.deck_id;
    const summary12 = JSON.parse(await raw('get_deck_summary', { deck_id, limit: 1 }));

    const fullPreview12 = await client.callTool({ name: 'preview_presentation', arguments: { deck_id, detail: 'full', include_images: false } });
    assert.equal(fullPreview12.isError, true);
    assert.match(fullPreview12.content[0].text, /options\.page_indices/);
    assert.match(fullPreview12.content[0].text, /omit detail or set detail:"summary"/);

    const fullFinalize12 = await client.callTool({ name: 'finalize_presentation', arguments: { deck_id, expected_revision: summary12.revision, expected_hash: summary12.hash, name: 'full12', detail: 'full', include_images: false } });
    assert.equal(fullFinalize12.isError, true);
    assert.match(fullFinalize12.content[0].text, /options\.page_indices/);
    assert.match(fullFinalize12.content[0].text, /PPTX always contains the whole deck/);
    assert.match(fullFinalize12.content[0].text, /omit detail or set detail:"summary"/);

    for (const badPreviewArgs of [
      { deck_id, detail: 'full', options: { page_indices: [0, 0] }, include_images: false },
      { deck_id, detail: 'summary', options: { page_indices: [99] }, include_images: false },
    ]) {
      const badPreview = await client.callTool({ name: 'preview_presentation', arguments: badPreviewArgs });
      assert.equal(badPreview.isError, true);
      assert.match(badPreview.content[0].text, /options\.page_indices/);
      assert.doesNotMatch(badPreview.content[0].text, /detail:"summary"|omit detail/);
    }
    for (const badFinalizeArgs of [
      { deck_id, expected_revision: summary12.revision, expected_hash: summary12.hash, name: 'bad-dup', detail: 'full', options: { page_indices: [0, 0] }, include_images: false },
      { deck_id, expected_revision: summary12.revision, expected_hash: summary12.hash, name: 'bad-range', detail: 'summary', options: { page_indices: [99] }, include_images: false },
    ]) {
      const badFinalize = await client.callTool({ name: 'finalize_presentation', arguments: badFinalizeArgs });
      assert.equal(badFinalize.isError, true);
      assert.match(badFinalize.content[0].text, /options\.page_indices/);
      assert.doesNotMatch(badFinalize.content[0].text, /detail:"summary"|omit detail/);
    }
    assert.deepEqual(await readdir(directory), []);
  } finally {
    await client.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test('issue78, issue79 and issue85 MCP reports theme fonts, template effects and deck composition through the real core', { timeout: 120000 }, async () => {
  const { AislideClient } = await import('../packages/client/index.mjs');
  const { requestCore } = await import('./core-client.mjs');
  const sdk = new AislideClient(requestCore);
  const source = await sdk.createPresentation('template-report-mcp', 'Synthetic source');
  const exported = await source.exportTemplate('potx');
  const client = new Client({ name: 'template-report-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const template = { strip_transitions: true, strip_animations: true };
    const { asset_id } = await register(call, { base64: exported.base64, kind: 'potx' });
    const { template: inspected, masters, fonts: embedded } = await call('inspect_file', { asset_id, template });
    assert.deepEqual([masters.masters.length, embedded.fonts], [1, []]);
    const [fonts] = inspected.theme_fonts;
    assert.equal(fonts.master_id, inspected.masters[0].id);
    for (const group of ['major', 'minor']) for (const script of ['latin', 'east_asian', 'complex_script']) assert.equal(fonts[group][script].state, 'specified', `${group}.${script}`);
    assert.deepEqual(fonts.notes, []);
    assert.deepEqual(inspected.import.removed, { transitions: 0, animations: 0 });
    assert.equal(inspected.import.masters.length, inspected.masters.length);
    assert.equal('import' in (await call('inspect_file', { asset_id })).template, false, 'the dry run is reported only when a choice asks for it');

    const imported = await call('open_presentation', { asset_id, template });
    assert.equal(imported.theme_fonts[0].scope, 'default');
    assert.equal(imported.theme_fonts[0].minor.latin.state, 'specified');
    assert.deepEqual(imported.template_effects.removed, { transitions: 0, animations: 0 });
    assert.deepEqual((await call('get_design', { deck_id: imported.deck_id })).theme_fonts, imported.theme_fonts);

    const { layout: preflight } = await call('preflight_presentation', { deck_id: imported.deck_id });
    assert.ok(preflight.checks.map(check => check.id ?? check).includes('slide_transitions'));
    assert.equal(preflight.deck_composition.slides, 1);
    assert.equal(preflight.deck_composition.without_parts, 1);
    assert.equal(preflight.deck_composition.relationship_diagrams, 0);
  } finally { await client.close(); }
});

test('inspect_file and open_presentation tell what a file of another kind has not', { timeout: 120000 }, async () => {
  const client = new Client({ name: 'file-kinds-test', version: '1.0.0' });
  const answer = async (name, args) => { const { isError, content: [{ text }] } = await client.callTool({ name, arguments: args }); return isError ? text : JSON.parse(text); };
  const source = await sdk.createPresentation('file-kinds', 'Synthetic source');
  try {
    await client.connect(new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs')], stderr: 'pipe', env: coreEnvironment }));
    const files = {};
    for (const [kind, { base64 }] of [['pptx', await source.exportPresentation()], ['thmx', await source.exportTemplate('thmx')], ['png', { base64: (await sharp({ create: { width: 2, height: 1, channels: 3, background: 'red' } }).png().toBuffer()).toString('base64') }]]) files[kind] = (await register(answer, { base64, kind })).asset_id;
    // An encrypted presentation is an OLE file.
    files.locked = (await register(answer, { base64: Buffer.concat([Buffer.from('d0cf11e0a1b11ae1', 'hex'), Buffer.alloc(504)]).toString('base64'), kind: 'pptx' })).asset_id;

    const both = await answer('inspect_file', { asset_id: files.pptx, include: ['template', 'masters'] });
    assert.match(both.template.unavailable, /^only a POTX/);
    assert.equal(both.masters.masters.length, 1);
    assert.deepEqual(Object.keys(await answer('inspect_file', { asset_id: files.pptx })), ['asset_id', 'format', 'masters', 'fonts']);
    assert.match(await answer('inspect_file', { asset_id: files.thmx }), /open_presentation takes a THMX whole/);
    assert.match(await answer('inspect_file', { asset_id: files.png }), /^This png asset has nothing to show: only a POTX/);
    assert.match(await answer('inspect_file', { asset_id: files.locked }), /encrypted|protected|legacy/i);

    assert.match(await answer('open_presentation', { asset_id: files.png }), /takes a PPTX, POTX or THMX; this asset is png/);
    assert.match(await answer('open_presentation', { asset_id: files.locked }), /encrypted|protected|legacy/i);
    assert.match(await answer('open_presentation', { asset_id: files.pptx, template: {} }), /is a PPTX, which is opened as it is/);
    assert.match(await answer('open_presentation', { asset_id: files.thmx, template: {} }), /only to POTX/);
    assert.equal((await answer('open_presentation', { asset_id: files.thmx })).format, 'thmx');
    assert.equal((await answer('get_deck_summary', {})).decks.length, 1, 'what is refused leaves no deck');
  } finally { await client.close(); }
});

test('issue85 MCP part_catalog finds the relationship diagram by architecture and concept terms while the listing stays paged', { timeout: 120000 }, async () => {
  const client = new Client({ name: 'relationship-catalog-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const catalog = async (args = {}) => {
    const result = await client.callTool({ name: 'part_catalog', arguments: args });
    assert.ok(!result.isError, JSON.stringify(result.content));
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    for (const query of ['architecture', 'concept map', '構成図', 'handoff']) {
      assert.equal((await catalog({ query })).presets[0]?.id, 'diagram/custom', `a search for "${query}" lists the relationship diagram first`);
    }
    const direct = await catalog({ preset_id: 'diagram/custom' });
    assert.equal(direct.total, 1);
    assert.equal(direct.presets[0].example.preset, 'diagram/custom');
    assert.match(direct.presets[0].avoid_when, /icons/);
    // Issue 139: a sequence diagram is a preset of its own, found by its name in either language, and the relationship diagram points to it.
    assert.equal((await catalog({ query: 'シーケンス図' })).presets[0]?.id, 'flow/sequence');
    const sequence = await catalog({ query: 'sequence diagram', limit: 50 });
    assert.ok(sequence.presets.some(preset => preset.id === 'flow/sequence'), JSON.stringify(sequence.presets.map(preset => preset.id)));
    assert.match(direct.presets[0].avoid_when, /flow\/sequence/);
    const { presets } = await requestCore({ op: 'part_catalog' });
    const listing = await catalog();
    assert.equal(listing.total, presets.length);
    assert.equal(listing.presets.some(preset => preset.id === 'diagram/custom'), false, 'the paged listing stays the presets of the catalog');
    assert.equal(listing.next_offset, 12);
    const everything = await catalog({ detail: 'full' });
    assert.equal(everything.presets.length, presets.length, 'the complete catalog keeps every preset');
  } finally { await client.close(); }
});

test('issue113 MCP queues same-deck calls in FIFO order and lets a call for another deck wait for the core instead of failing', async () => {
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const deckA = await call('create_presentation', { title: 'Deck A' });
    const deckB = await call('create_presentation', { title: 'Deck B' });
    const invoke = (name, input, signal = new AbortController().signal) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal });
    };
    const order = [];
    const firstGate = Promise.withResolvers();
    const firstStarted = Promise.withResolvers();
    let deckACalls = 0;
    fixture.onRequest = async request => {
      if (request.op === 'preview_presentation' && request.document.id === deckA.deck_id) {
        deckACalls += 1;
        const n = deckACalls;
        order.push(`preview-${n}-start`);
        if (n === 1) {
          firstStarted.resolve();
          await firstGate.promise;
        }
        order.push(`preview-${n}-end`);
        return { revision: request.document.revision, hash: request.document.hash, images: [], pages: [{ page_index: 0, image_index: 0, width: 10, height: 10 }], warnings: [], office_visual_parity: false };
      }
      if (request.op === 'apply_operations' && request.document.id === deckB.deck_id) {
        order.push('deckB-edit');
        return { document: { ...request.document, revision: request.document.revision + 1, hash: 'b'.repeat(64) }, receipt: { document_id: deckB.deck_id, after_hash: 'b'.repeat(64), inverse: [] } };
      }
      if (request.op === 'apply_operations' && request.document.id === deckA.deck_id) {
        order.push(`deckA-edit-rev${request.expected_revision}`);
        return { document: { ...request.document, revision: request.document.revision + 1, hash: 'c'.repeat(64) }, receipt: { document_id: deckA.deck_id, after_hash: 'c'.repeat(64), inverse: [] } };
      }
      return undefined;
    };

    // 1. Preview 1 on deckA holds the core. Preview 2 on deckA waits for the deck; an edit of deckB, whose deck is free, waits for the core.
    const p1 = invoke('preview_presentation', { deck_id: deckA.deck_id, include_images: false });
    await firstStarted.promise;
    const p2 = invoke('preview_presentation', { deck_id: deckA.deck_id, include_images: false });
    const pB = invoke('apply_operations', { deck_id: deckB.deck_id, expected_revision: 0, expected_hash: deckB.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] });
    // While they wait, get_deck_summary reports deckA busy with 1 queued call and deckB held by its own edit.
    const decksStatus = await call('get_deck_summary');
    const aStatus = decksStatus.decks.find(d => d.deck_id === deckA.deck_id);
    assert.equal(aStatus.busy, true);
    assert.equal(aStatus.active_tool, 'preview_presentation');
    assert.equal(aStatus.queued_calls, 1);
    const bStatus = decksStatus.decks.find(d => d.deck_id === deckB.deck_id);
    assert.equal(bStatus.busy, true);
    assert.equal(bStatus.active_tool, 'apply_operations');
    assert.equal(bStatus.queued_calls, 0);
    assert.deepEqual(order, ['preview-1-start'], 'no other request reaches the core while it is occupied');

    // Release preview 1. The deckB edit asked for the core before preview 2 could, so it runs next; preview 2 runs after it and nothing fails.
    firstGate.resolve();
    const [r1, r2, bRes] = await Promise.all([p1, p2, pB]);
    assert.equal(r1.isError, undefined, JSON.stringify(r1));
    assert.equal(r2.isError, undefined, JSON.stringify(r2));
    assert.equal(bRes.isError, undefined, JSON.stringify(bRes));
    assert.deepEqual(order, ['preview-1-start', 'preview-1-end', 'deckB-edit', 'preview-2-start', 'preview-2-end']);

    // 2. Two concurrent mutations on deckA with the same expected_revision=0: first succeeds (rev 0->1), second waits and then fails with Revision conflict!
    const editGate = Promise.withResolvers();
    const editStarted = Promise.withResolvers();
    let editCount = 0;
    fixture.onRequest = async request => {
      if (request.op === 'apply_operations' && request.document.id === deckA.deck_id) {
        editCount += 1;
        if (editCount === 1) { editStarted.resolve(); await editGate.promise; }
        return { document: { ...request.document, revision: request.document.revision + 1, hash: 'd'.repeat(64) }, receipt: { document_id: deckA.deck_id, after_hash: 'd'.repeat(64), inverse: [] } };
      }
      return undefined;
    };
    const editArgs = { deck_id: deckA.deck_id, expected_revision: 0, expected_hash: deckA.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] };
    const m1 = invoke('apply_operations', editArgs);
    await editStarted.promise;
    const m2 = invoke('apply_operations', editArgs);
    editGate.resolve();
    const [mr1, mr2] = await Promise.all([m1, m2]);
    assert.equal(mr1.isError, undefined, JSON.stringify(mr1));
    assert.equal(mr2.isError, true);
    assert.match(mr2.content[0].text, /revision|conflict/i);
    assert.equal((await call('get_deck_summary', { deck_id: deckA.deck_id })).revision, 1);
  }, ['--busy-timeout-ms', '5000']);
});

test('issue113 MCP busy timeout returns structured error and omits edit advice on read-only tools', async () => {
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const deck = await call('create_presentation', { title: 'Timeout deck' });
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    fixture.onRequest = async () => { started.resolve(); return gate.promise; };
    const first = invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false });
    await started.promise;
    try {
      const readTimedOut = await invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false });
      assert.equal(readTimedOut.isError, true);
      const readErr = JSON.parse(readTimedOut.content[0].text);
      assert.equal(readErr.code, 'busy');
      assert.equal(readErr.retryable, true);
      assert.equal(readErr.deck_id, deck.deck_id);
      assert.equal(readErr.active_tool, 'preview_presentation');
      assert.equal(readErr.revision, 0);
      assert.doesNotMatch(readErr.message, /planned edit/i);
    } finally {
      gate.reject(new Error('stopped'));
      await first;
    }
  }, ['--busy-timeout-ms', '40']);
});

test('issue110 MCP export_file and finalize_presentation accept Japanese NFC/NFD filenames', { timeout: 60000 }, async () => {
  const outDir = await mkdtemp(join(tmpdir(), 'aislide-jp-name-'));
  try {
    const client = new Client({ name: 'issue110-test', version: '1.0.0' });
    const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', outDir], stderr: 'pipe', env: coreEnvironment });
    const call = async (name, args = {}) => {
      const res = await client.callTool({ name, arguments: args });
      assert.ok(!res.isError, `${name}: ${JSON.stringify(res.content)}`);
      return JSON.parse(res.content[0].text);
    };
    try {
      await client.connect(transport);
      const created = await call('create_presentation', { title: '日本語ファイル名テスト' });
      const summary = await call('get_deck_summary', { deck_id: created.deck_id });
      const exported = await call('export_file', { deck_id: created.deck_id, filename: '109_取り込み量の検証結果_性能の説明.pptx' });
      assert.ok(exported.path.endsWith('109_取り込み量の検証結果_性能の説明.pptx'), exported.path);
      // NFD decomposed name normalizes to NFC and matches manifest filename!
      const finalized = await call('finalize_presentation', {
        deck_id: created.deck_id,
        expected_revision: summary.revision,
        expected_hash: summary.hash,
        name: '見本_テ\u3099ッキ検証',
        include_images: false,
      });
      assert.equal(finalized.files[0].filename, '見本_デッキ検証.pptx');
      assert.equal(finalized.manifest.filename, '見本_デッキ検証.manifest.json');
      const manifestOnDisk = JSON.parse(await readFile(finalized.manifest.path, 'utf8'));
      assert.equal(manifestOnDisk.files[0].filename, '見本_デッキ検証.pptx');
    } finally { await client.close(); }
  } finally { await rm(outDir, { recursive: true, force: true }); }
});

test('pr121 overlapping calls for different decks and new decks take turns at the real core instead of failing', { timeout: 60000 }, async () => {
  // The real server, core client and core binary. The stand-in core of the fixture tests cannot show what the real core client does with requests that arrive together.
  const client = new Client({ name: 'pr121-core-turns', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  try {
    await client.connect(transport);
    const edits = [];
    for (const title of ['Synthetic A', 'Synthetic B']) {
      const { deck_id } = await call('create_presentation', { title });
      const summary = await call('get_deck_summary', { deck_id });
      edits.push({ deck_id, expected_revision: summary.revision, expected_hash: summary.hash, operations: [{ op: 'set_slide_background', slide_id: summary.slides[0].id, color: 'F2F2F2' }] });
    }
    // Sent together, so every later call arrives while an earlier one is still in the core.
    const [editedA, editedB, created, createdToo] = await Promise.all([
      call('apply_operations', edits[0]), call('apply_operations', edits[1]),
      call('create_presentation', { title: 'Synthetic C' }), call('create_presentation', { title: 'Synthetic D' }),
    ]);
    assert.deepEqual([editedA.revision, editedB.revision], [1, 1]);
    const listed = await call('get_deck_summary');
    assert.deepEqual(listed.decks.map(deck => deck.deck_id).sort(), [edits[0].deck_id, edits[1].deck_id, created.deck_id, createdToo.deck_id].sort());
    assert.equal(listed.mutation_in_progress, false);
  } finally { await client.close(); }
});

test('pr121 a call that cannot wait for the core is refused with the busy reply for its own deck', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const invoke = async (name, input) => {
      const tool = registrations.get(name);
      const result = await tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
      return { isError: result.isError, payload: JSON.parse(result.content[0].text) };
    };
    const deckA = await call('create_presentation', { title: 'Synthetic A' });
    const deckB = await call('create_presentation', { title: 'Synthetic B' });
    const edit = { deck_id: deckB.deck_id, expected_revision: 0, expected_hash: deckB.hash, operations: [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }] };
    const started = Promise.withResolvers();
    const gate = Promise.withResolvers();
    fixture.onRequest = async request => {
      started.resolve();
      await gate.promise;
      return { revision: request.document.revision, hash: request.document.hash, images: [], pages: [{ page_index: 0, image_index: 0, width: 10, height: 10 }], warnings: [], office_visual_parity: false };
    };
    const preview = invoke('preview_presentation', { deck_id: deckA.deck_id, include_images: false });
    await started.promise;
    const requests = calls.length;
    try {
      // deckB is free, but the core is occupied by the deckA preview and this server does not wait (--busy-timeout-ms 0).
      assert.deepEqual(await invoke('apply_operations', edit), { isError: true, payload: {
        code: 'busy', retryable: true, scope: 'core:editing', deck_id: deckB.deck_id, revision: 0, hash: deckB.hash, active_tool: 'preview_presentation', queued_count: 0,
        message: "Core is busy while 'preview_presentation' is in progress. Wait for the active call to finish and inspect the current revision/hash before retrying a planned edit.",
      } });
      const read = await invoke('preview_presentation', { deck_id: deckB.deck_id, include_images: false });
      assert.equal(read.isError, true);
      assert.equal(read.payload.message, "Core is busy while 'preview_presentation' is in progress. Wait for the active call to finish and retry this read-only request.");
      // A call that addresses no deck reports none.
      assert.deepEqual(await invoke('create_presentation', { title: 'Synthetic C' }), { isError: true, payload: {
        code: 'busy', retryable: true, scope: 'core:editing', active_tool: 'preview_presentation', queued_count: 0,
        message: "Core is busy while 'preview_presentation' is in progress. Wait for the active call to finish and inspect the current revision/hash before retrying a planned edit.",
      } });
      assert.equal(calls.length, requests, 'a refused call does not reach the core');
    } finally { gate.resolve(); }
    assert.equal((await preview).isError, undefined);
    fixture.onRequest = undefined;
    // The refused calls left nothing held: the edit goes through, and the refused create returned its deck slot.
    assert.equal((await call('apply_operations', edit)).revision, 1);
    const listed = await call('get_deck_summary');
    assert.equal(listed.decks.length, 2);
    assert.equal(listed.mutation_in_progress, false);
  }, ['--busy-timeout-ms', '0']);
});

test('the review page renders as a read-only caller of its own, not as the call that opened the review', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const { request } = await import('node:http');
    const invoke = async (name, input) => {
      const tool = registrations.get(name);
      const result = await tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
      return { isError: result.isError, payload: JSON.parse(result.content[0].text) };
    };
    const png = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+jg7EAAAAASUVORK5CYII=';
    const started = Promise.withResolvers();
    const gate = Promise.withResolvers();
    fixture.onRequest = async coreRequest => {
      if (coreRequest.op === 'create_presentation') {
        // Five slides, which the page asks for in two renders: four slides and one.
        const created = fixture.answer(coreRequest);
        created.deck.slides = Array.from({ length: 5 }, (_, index) => ({ id: `slide-${index + 1}`, title: `Synthetic ${index + 1}`, background: 'FFFFFF', elements: [], notes: '' }));
        return created;
      }
      if (coreRequest.op !== 'preview_presentation') return fixture.answer(coreRequest);
      started.resolve();
      await gate.promise;
      return { revision: coreRequest.document.revision, hash: coreRequest.document.hash, warnings: [], office_visual_parity: false,
        images: [{ base64: png, mime_type: 'image/png', width: 1, height: 1 }], pages: coreRequest.options.page_indices.map(page_index => ({ page_index, image_index: 0, width: 1, height: 1 })) };
    };
    const { deck_id } = await call('create_presentation', { title: 'Synthetic review' });
    const opened = await call('open_review', { deck_id });
    const url = new URL(opened.url);
    // The status of the page's request for the image of a slide.
    const image = index => new Promise((done, fail) => {
      const sent = request({ host: '127.0.0.1', port: url.port, path: `/api/decks/${deck_id}/pages/${index}?hash=${opened.hash}`, agent: false,
        headers: { Host: url.host, 'X-AISlide-Review-Token': url.hash.slice('#token='.length) } }, response => { response.resume(); response.on('end', () => done(response.statusCode)); });
      sent.on('error', fail);
      sent.end();
    });
    const first = image(0);
    await started.promise;
    try {
      // While a render of the page holds the core, no call changes anything, and a call that cannot wait learns what holds the core.
      assert.equal((await call('get_deck_summary')).mutation_in_progress, false);
      const refused = await invoke('preview_presentation', { deck_id, include_images: false });
      assert.equal(refused.isError, true);
      assert.equal(refused.payload.active_tool, 'review_page');
      assert.equal(refused.payload.message, "Core is busy while 'review_page' is in progress. Wait for the active call to finish and retry this read-only request.");
      // Another render of the page is a request of its own, not one more request of the call that opened the review: on a server that
      // does not wait, it is refused at once instead of waiting for the first one.
      const requests = calls.length;
      assert.equal(await image(4), 503);
      assert.equal(calls.length, requests, 'the refused render did not reach the core');
    } finally { gate.resolve(); }
    assert.equal(await first, 200);
  }, ['--tool-profile', 'full', '--review-mode', 'on', '--busy-timeout-ms', '0']);
});

test('pr121 overlapping deck-creating calls each hold a slot, so the open-deck limit also bounds decks still being opened', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    // Core answers wait for the gate, so calls started together overlap; the answer itself is the fixture default.
    const hold = () => {
      const gate = Promise.withResolvers();
      fixture.onRequest = async request => { await gate.promise; return fixture.answer(request); };
      return gate;
    };
    for (let index = 1; index <= 6; index += 1) await call('create_presentation', { title: `Synthetic ${index}` });

    const gate = hold();
    const requests = calls.length;
    const overlapping = [7, 8, 9, 10].map(index => invoke('create_presentation', { title: `Synthetic ${index}` }));
    // A refused call settles without the core. `undefined` here means the call is still waiting for the core.
    const settled = promise => Promise.race([promise, new Promise(resolve => setImmediate(resolve))]);
    // The two calls beyond the limit fail at once, before any core request, and say why six open decks are not enough.
    for (const pending of overlapping.slice(2)) {
      const refused = await settled(pending);
      assert.equal(refused?.isError, true, 'a call beyond the limit is refused before any core request');
      assert.equal(refused.content[0].text, 'At most 8 open decks per session (6 open, 2 opening). Use get_deck_summary to find handles you no longer need and close_deck to release one; export unsaved work first.');
    }
    // Of the two calls that hold a slot, one is in the core and the other waits its turn for it.
    assert.equal(calls.length, requests + 1);
    const during = await call('get_deck_summary');
    assert.equal(during.decks.length, 6);
    assert.equal(during.mutation_in_progress, true, 'decks still being opened are reported as work in progress');
    gate.resolve();
    for (const opened of await Promise.all(overlapping.slice(0, 2))) assert.equal(opened.isError, undefined, JSON.stringify(opened));
    assert.equal(calls.length, requests + 2, 'only the two calls that held a slot reached the core');
    fixture.onRequest = undefined;
    const after = await call('get_deck_summary');
    assert.equal(after.decks.length, 8);
    assert.equal(after.mutation_in_progress, false);
    await assert.rejects(() => call('create_presentation', { title: 'Synthetic 11' }), /At most 8 open decks per session \(8 open\)\./);

    // A call that fails gives its slot back.
    await call('close_deck', { deck_id: after.decks[0].deck_id });
    fixture.onRequest = async () => { throw new Error('Synthetic core failure'); };
    assert.equal((await invoke('create_presentation', { title: 'Synthetic failing' })).isError, true);
    fixture.onRequest = undefined;
    await call('create_presentation', { title: 'Synthetic 12' });
    assert.equal((await call('get_deck_summary')).decks.length, 8);

    // Sources have the same kind of limit.
    const source = index => ({ name: `synthetic-${index}.txt`, format: 'text', base64: Buffer.from(`Synthetic ${index}`).toString('base64') });
    for (let index = 1; index <= 7; index += 1) await call('ingest_source', source(index));
    const sourceGate = hold();
    const ingesting = [8, 9].map(index => invoke('ingest_source', source(index)));
    const refused = await settled(ingesting[1]);
    assert.equal(refused?.isError, true, 'a source beyond the limit is refused before any core request');
    assert.equal(refused.content[0].text, 'At most 8 sources per session; get_deck_summary lists them and close_asset releases one');
    sourceGate.resolve();
    assert.equal((await ingesting[0]).isError, undefined);
    fixture.onRequest = undefined;
    await assert.rejects(() => call('ingest_source', source(10)), /At most 8 sources per session/);
  });
});

test('pr121 a tool that returns the deck summary does not report its own call as the reason the deck is busy', async () => {
  await feedbackMcpFixture(async ({ call, fixture }) => {
    const created = await call('create_presentation', { title: 'Synthetic reference test' });
    fixture.onRequest = async request => ({ document: { ...request.document, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, publication: { supplied: 1, published: 0, excluded: 1 } });
    const result = await call('set_references', { deck_id: created.deck_id, expected_revision: 0, expected_hash: 'a'.repeat(64), options: { placement: 'appendix_only', entries: [{ id: 'learn', name: 'Microsoft Learn', url: 'https://learn.microsoft.com/azure/', slide_ids: ['slide-1'] }] } });
    assert.equal(result.revision, 1);
    assert.equal(result.busy, false, 'the session is idle again once the call has done its work');
    for (const field of ['active_tool', 'queued_calls']) assert.equal(field in result, false, field);
  });
});

// Lets the calls already sent run until each one waits for something.
const settled = async () => { for (let turn = 0; turn < 3; turn += 1) await new Promise(resolve => setImmediate(resolve)); };
const syntheticPreview = request => ({ revision: request.document.revision, hash: request.document.hash, images: [], pages: [{ page_index: 0, image_index: 0, width: 10, height: 10 }], warnings: [], office_visual_parity: false });

test('multiplex with a core concurrency of two, calls for different decks run in the core side by side and a third takes the next free place', async () => {
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input, signal = new AbortController().signal) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal });
    };
    const decks = [];
    for (const title of ['Synthetic A', 'Synthetic B', 'Synthetic C']) decks.push(await call('create_presentation', { title }));
    const names = new Map(decks.map((deck, index) => [deck.deck_id, 'ABC'[index]]));
    const gates = Object.fromEntries('ABC'.split('').map(name => [name, Promise.withResolvers()]));
    const started = Object.fromEntries('ABC'.split('').map(name => [name, Promise.withResolvers()]));
    const order = [];
    let running = 0;
    let most = 0;
    fixture.onRequest = async request => {
      const name = names.get(request.document.id);
      order.push(`start-${name}`);
      running += 1;
      most = Math.max(most, running);
      started[name].resolve();
      await gates[name].promise;
      running -= 1;
      order.push(`end-${name}`);
      return syntheticPreview(request);
    };
    const preview = deck => invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false });
    const a = preview(decks[0]);
    const b = preview(decks[1]);
    await Promise.all([started.A.promise, started.B.promise]);
    const c = preview(decks[2]);
    await settled();
    // Deck C is free, so its call holds the deck; both places of the core are taken, so it waits there.
    assert.deepEqual(order, ['start-A', 'start-B']);
    const listed = await call('get_deck_summary');
    for (const deck of decks) {
      const status = listed.decks.find(entry => entry.deck_id === deck.deck_id);
      assert.deepEqual([status.busy, status.active_tool, status.queued_calls], [true, 'preview_presentation', 0]);
    }
    gates.A.resolve();
    await started.C.promise;
    assert.deepEqual(order, ['start-A', 'start-B', 'end-A', 'start-C']);
    gates.B.resolve();
    gates.C.resolve();
    for (const result of await Promise.all([a, b, c])) assert.equal(result.isError, undefined, JSON.stringify(result));
    assert.equal(most, 2);
    const idle = await call('get_deck_summary');
    assert.equal(idle.mutation_in_progress, false);
    assert.ok(idle.decks.every(deck => deck.busy === false));
  }, ['--busy-timeout-ms', '5000', '--core-concurrency', '2']);
});

test('multiplex a request that runs alone waits for the core to empty, holds back the calls behind it, and frees them when it gives up', async () => {
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input, signal = new AbortController().signal) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal });
    };
    const deckA = await call('create_presentation', { title: 'Synthetic A' });
    const deckB = await call('create_presentation', { title: 'Synthetic B' });
    let gates;
    let started;
    let order;
    const reset = () => {
      gates = Object.fromEntries(['A', 'B', 'assist'].map(name => [name, Promise.withResolvers()]));
      started = Object.fromEntries(['A', 'B', 'assist'].map(name => [name, Promise.withResolvers()]));
      order = [];
    };
    fixture.onRequest = async request => {
      const name = request.op === 'text_assist' ? 'assist' : request.document.id === deckA.deck_id ? 'A' : 'B';
      order.push(`start-${name}`);
      started[name].resolve();
      await gates[name].promise;
      order.push(`end-${name}`);
      return request.op === 'text_assist' ? { ready: true } : syntheticPreview(request);
    };
    const preview = deck => invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false });
    const assistInput = { input: { task: 'proofread', text: 'Synthetic text', language: 'en' } };

    // text_assist calls a model, so it runs alone: it waits for the preview although one place is free, and the deck B preview,
    // which would fit beside the deck A preview, waits behind it.
    reset();
    const a = preview(deckA);
    await started.A.promise;
    const assist = invoke('text_assist', assistInput);
    await settled();
    const b = preview(deckB);
    await settled();
    assert.deepEqual(order, ['start-A']);
    gates.A.resolve();
    await started.assist.promise;
    await settled();
    assert.deepEqual(order, ['start-A', 'end-A', 'start-assist']);
    gates.assist.resolve();
    await started.B.promise;
    gates.B.resolve();
    for (const result of await Promise.all([a, assist, b])) assert.equal(result.isError, undefined, JSON.stringify(result));
    assert.deepEqual(order, ['start-A', 'end-A', 'start-assist', 'end-assist', 'start-B', 'end-B']);

    // The waiting text_assist is cancelled: the deck B preview behind it starts beside the deck A preview.
    reset();
    const controller = new AbortController();
    const a2 = preview(deckA);
    await started.A.promise;
    const assist2 = invoke('text_assist', assistInput, controller.signal);
    await settled();
    const b2 = preview(deckB);
    await settled();
    assert.deepEqual(order, ['start-A']);
    controller.abort();
    await started.B.promise;
    assert.deepEqual(order, ['start-A', 'start-B']);
    const cancelled = await assist2;
    assert.equal(cancelled.isError, true);
    assert.match(cancelled.content[0].text, /cancel/i);
    gates.A.resolve();
    gates.B.resolve();
    for (const result of await Promise.all([a2, b2])) assert.equal(result.isError, undefined, JSON.stringify(result));
    assert.equal((await call('get_deck_summary')).mutation_in_progress, false);
  }, ['--busy-timeout-ms', '5000', '--core-concurrency', '2']);
});

test('multiplex a waiting call that runs out of time at the head of the queue reports the oldest running call and lets the next one in', async () => {
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const deckA = await call('create_presentation', { title: 'Synthetic A' });
    const deckB = await call('create_presentation', { title: 'Synthetic B' });
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    const order = [];
    fixture.onRequest = async request => {
      order.push(request.op);
      if (request.document?.id === deckA.deck_id) { started.resolve(); await gate.promise; }
      return request.op === 'text_assist' ? { ready: true } : syntheticPreview(request);
    };
    const a = invoke('preview_presentation', { deck_id: deckA.deck_id, include_images: false });
    await started.promise;
    // text_assist needs both places and gets none within the busy timeout.
    const refused = await invoke('text_assist', { input: { task: 'proofread', text: 'Synthetic text', language: 'en' } });
    assert.equal(refused.isError, true);
    const reply = JSON.parse(refused.content[0].text);
    assert.deepEqual([reply.code, reply.retryable, reply.scope, reply.active_tool, reply.queued_count], ['busy', true, 'core:editing', 'preview_presentation', 0]);
    assert.match(reply.message, /^Core is busy after waiting \d+ms while 'preview_presentation' is in progress\. Wait for the active call to finish and retry this read-only request\.$/);
    assert.equal(refused._meta.aislide_timing.core_calls, 0, 'a request that got no place did not reach the core');
    // The place beside the deck A preview is still free.
    assert.equal((await invoke('preview_presentation', { deck_id: deckB.deck_id, include_images: false })).isError, undefined);
    assert.deepEqual(order, ['preview_presentation', 'preview_presentation']);
    gate.resolve();
    assert.equal((await a).isError, undefined);
  }, ['--busy-timeout-ms', '60', '--core-concurrency', '2']);
});

test('multiplex a core request that has to wait for its place says so before it waits, and no other request says it', async () => {
  for (const timeout of ['5000', '0']) await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const deckA = await call('create_presentation', { title: 'Synthetic A' });
    const deckB = await call('create_presentation', { title: 'Synthetic B' });
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    const events = [];
    const name = request => request.document.id === deckA.deck_id ? 'A' : 'B';
    // On this word the core client drops the encoded form of the request and encodes it again at its turn, so the waiting requests
    // of a busy server hold no payloads.
    fixture.queued = request => events.push(`waits ${name(request)}`);
    fixture.onRequest = async request => {
      events.push(`starts ${name(request)}`);
      if (name(request) === 'A') { started.resolve(); await gate.promise; }
      return syntheticPreview(request);
    };
    const a = invoke('preview_presentation', { deck_id: deckA.deck_id, include_images: false });
    await started.promise;
    const b = invoke('preview_presentation', { deck_id: deckB.deck_id, include_images: false });
    await settled();
    if (timeout === '0') {
      // A server that does not wait refuses the request at once: it never waited.
      assert.equal((await b).isError, true);
      assert.deepEqual(events, ['starts A']);
      gate.resolve();
      assert.equal((await a).isError, undefined);
      return;
    }
    assert.deepEqual(events, ['starts A', 'waits B']);
    gate.resolve();
    for (const result of await Promise.all([a, b])) assert.equal(result.isError, undefined, JSON.stringify(result));
    assert.deepEqual(events, ['starts A', 'waits B', 'starts B']);
  }, ['--busy-timeout-ms', timeout]);
});

test('multiplex the check of a guided input and its comparison with the plan run side by side when the core has room for both, and one after the other when it has not', async () => {
  const input = structuredClone(guidedExamples()[0]);
  const brief = { version: 1, instruction: 'Synthetic instruction', language: 'en' };
  // The stand-in core takes 30 ms for a request. Without room for both (one place, or requests above 16 MiB, which take the whole
  // lane), the second request waits in the queue for the first of its own call, and that wait does not count against the busy timeout:
  // it is longer than 10 ms, and a server that does not wait would refuse it at once. The call is not refused because of its own request.
  const settings = [[2, '30000', 'small', true], [2, '0', 'small', true], [1, '30000', 'small', false], [1, '0', 'small', false], [1, '10', 'small', false], [2, '10', 'large', false], [2, '0', 'large', false]];
  for (const [concurrency, timeout, size, overlap] of settings) await feedbackMcpFixture(async ({ call, fixture }) => {
    const order = [];
    let running = 0;
    let most = 0;
    const waited = [];
    if (size === 'large') fixture.bytes = () => 17 * 1048576;
    fixture.queued = request => waited.push(request.op);
    fixture.onRequest = async request => {
      if (request.op === 'propose_presentation') return { brief_hash: '1'.repeat(64), status: 'proposed' };
      if (request.op === 'accept_proposal') return { plan_hash: '2'.repeat(64), slides: [] };
      order.push(`start ${request.op}`);
      running += 1;
      most = Math.max(most, running);
      await new Promise(resolve => setTimeout(resolve, 30));
      running -= 1;
      order.push(`end ${request.op}`);
      if (request.op === 'proposal_alignment') return { aligned: true };
      if (request.op === 'create_guided_presentation') return { profile_id: request.input.profile_id, validation: { ready: true }, document: { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: 'Synthetic', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Synthetic', background: 'FFFFFF', elements: [], notes: '' }] } } };
      return { ready: true, issues: [], diagnostics: [] };
    };
    const { proposal_id } = await call('propose_presentation', { brief });
    const { plan_id } = await call('accept_proposal', { proposal_id, outline_id: 'synthetic', confirmed_by_user: true });
    const together = ['start validate_guided_presentation', 'start proposal_alignment', 'end validate_guided_presentation', 'end proposal_alignment'];
    const inTurn = ['start validate_guided_presentation', 'end validate_guided_presentation', 'start proposal_alignment', 'end proposal_alignment'];
    const review = await call('validate_guided_presentation', { input, plan_id });
    assert.deepEqual(review.plan_alignment, { aligned: true });
    assert.match(review.input_id, /^gi-[0-9a-f]{16}$/);
    assert.deepEqual(order, overlap ? together : inTurn, `--core-concurrency ${concurrency} --busy-timeout-ms ${timeout}, ${size} requests`);
    assert.equal(most, overlap ? 2 : 1);
    // The comparison that waited said so: the core client keeps no encoded form of it meanwhile.
    assert.deepEqual(waited, overlap ? [] : ['proposal_alignment']);
    // Without a plan there is one request and nothing to run beside it.
    order.length = 0;
    assert.equal('plan_alignment' in await call('validate_guided_presentation', { input }), false);
    assert.deepEqual(order, ['start validate_guided_presentation', 'end validate_guided_presentation']);
    // Creation and the comparison with the plan.
    order.length = 0;
    most = 0;
    const created = await call('create_guided_presentation', { input_id: review.input_id, plan_id });
    assert.deepEqual(created.plan_alignment, { aligned: true });
    assert.equal(created.slides, 1);
    assert.deepEqual(order, overlap
      ? ['start create_guided_presentation', 'start proposal_alignment', 'end create_guided_presentation', 'end proposal_alignment']
      : ['start create_guided_presentation', 'end create_guided_presentation', 'start proposal_alignment', 'end proposal_alignment']);
    assert.equal(most, overlap ? 2 : 1);
    assert.equal(waited.length, overlap ? 0 : 2);
    assert.equal((await call('get_deck_summary')).decks.length, 1);
  }, ['--tool-profile', 'full', '--core-concurrency', String(concurrency), '--busy-timeout-ms', timeout]);
});

test('multiplex the second request of a call waits for the first when other calls hold the remaining places, also on a server that does not wait', async () => {
  const input = structuredClone(guidedExamples()[0]);
  const brief = { version: 1, instruction: 'Synthetic instruction', language: 'en' };
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const deck = await call('create_presentation', { title: 'Synthetic' });
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    const order = [];
    fixture.onRequest = async request => {
      if (request.op === 'propose_presentation') return { brief_hash: '1'.repeat(64), status: 'proposed' };
      if (request.op === 'accept_proposal') return { plan_hash: '2'.repeat(64), slides: [] };
      if (request.op === 'preview_presentation') { started.resolve(); await gate.promise; return syntheticPreview(request); }
      order.push(`start ${request.op}`);
      await settled();
      order.push(`end ${request.op}`);
      return request.op === 'proposal_alignment' ? { aligned: true } : { ready: true, issues: [], diagnostics: [] };
    };
    const { proposal_id } = await call('propose_presentation', { brief });
    const { plan_id } = await call('accept_proposal', { proposal_id, outline_id: 'synthetic', confirmed_by_user: true });
    // The preview of another deck holds one of the two places, and this server does not wait (--busy-timeout-ms 0).
    const preview = invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false });
    await started.promise;
    // The check takes the place that is left. The comparison finds none and is not refused: it waits for the check, whose place it takes.
    const review = await call('validate_guided_presentation', { input, plan_id });
    assert.deepEqual(review.plan_alignment, { aligned: true });
    assert.deepEqual(order, ['start validate_guided_presentation', 'end validate_guided_presentation', 'start proposal_alignment', 'end proposal_alignment']);
    gate.resolve();
    assert.equal((await preview).isError, undefined);
  }, ['--tool-profile', 'full', '--busy-timeout-ms', '0', '--core-concurrency', '2']);
});

test('multiplex the second request of a call keeps the place in the queue that it took on arrival, so calls that arrive later do not overtake it', async () => {
  const input = structuredClone(guidedExamples()[0]);
  const brief = { version: 1, instruction: 'Synthetic instruction', language: 'en' };
  for (const tool of ['validate_guided_presentation', 'create_guided_presentation']) await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input) => {
      const entry = registrations.get(name);
      return entry.callback(entry.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const decks = [await call('create_presentation', { title: 'Synthetic A' }), await call('create_presentation', { title: 'Synthetic B' })];
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    const order = [];
    fixture.onRequest = async request => {
      if (request.op === 'propose_presentation') return { brief_hash: '1'.repeat(64), status: 'proposed' };
      if (request.op === 'accept_proposal') return { plan_hash: '2'.repeat(64), slides: [] };
      order.push(`start ${request.op}`);
      if (request.op === tool) { started.resolve(); await gate.promise; } else await settled();
      order.push(`end ${request.op}`);
      if (request.op === 'preview_presentation') return syntheticPreview(request);
      if (request.op === 'proposal_alignment') return { aligned: true };
      if (request.op === 'create_guided_presentation') return { profile_id: request.input.profile_id, validation: { ready: true }, document: { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: 'Synthetic', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Synthetic', background: 'FFFFFF', elements: [], notes: '' }] } } };
      return { ready: true, issues: [], diagnostics: [] };
    };
    const { proposal_id } = await call('propose_presentation', { brief });
    const { plan_id } = await call('accept_proposal', { proposal_id, outline_id: 'synthetic', confirmed_by_user: true });
    // The check or the creation holds the one place, and its comparison with the plan waits in the queue. The previews of two other
    // decks arrive after the comparison and wait behind it.
    const first = invoke(tool, { input, plan_id });
    await started.promise;
    await settled();
    const later = decks.map(deck => invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false }));
    await settled();
    gate.resolve();
    const reply = await first;
    assert.equal(reply.isError, undefined, JSON.stringify(reply));
    assert.deepEqual(JSON.parse(reply.content[0].text).plan_alignment, { aligned: true });
    for (const result of await Promise.all(later)) assert.equal(result.isError, undefined, JSON.stringify(result));
    // The place that the first request gives back goes to the comparison, which arrived before the previews.
    assert.deepEqual(order, [`start ${tool}`, `end ${tool}`, 'start proposal_alignment', 'end proposal_alignment',
      'start preview_presentation', 'end preview_presentation', 'start preview_presentation', 'end preview_presentation'], tool);
  }, ['--tool-profile', 'full', '--core-concurrency', '1', '--busy-timeout-ms', '5000']);
});

test('multiplex a call that sent two requests together answers a failure once both have left the core, and the request that did not fail is cancelled', async () => {
  const input = structuredClone(guidedExamples()[0]);
  const brief = { version: 1, instruction: 'Synthetic instruction', language: 'en' };
  for (const tool of ['validate_guided_presentation', 'create_guided_presentation']) for (const [places, refused, expected, coreCalls] of [
    // One place: the comparison with the plan waited for the request that the core refuses, and is not sent.
    [1, tool, [`start ${tool}`, `refused ${tool}`], 1],
    // Two places: both run, and the one that the core did not refuse is cancelled, whichever of the two it is.
    [2, tool, [`start ${tool}`, 'start proposal_alignment', `refused ${tool}`, 'cancelled proposal_alignment'], 2],
    [2, 'proposal_alignment', [`start ${tool}`, 'start proposal_alignment', 'refused proposal_alignment', `cancelled ${tool}`], 2],
  ]) await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input) => {
      const entry = registrations.get(name);
      return entry.callback(entry.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const order = [];
    let inCore = 0;
    let refuse = true;
    fixture.onRequest = async (request, options) => {
      if (request.op === 'propose_presentation') return { brief_hash: '1'.repeat(64), status: 'proposed' };
      if (request.op === 'accept_proposal') return { plan_hash: '2'.repeat(64), slides: [] };
      const refuses = refuse && request.op === refused;
      order.push(`start ${request.op}`);
      inCore += 1;
      try {
        // The request that the core refuses fails after 10 ms and the other one takes 40 ms. Like a core process, a request whose call
        // is cancelled ends with a cancellation, and a moment later rather than at once.
        await new Promise((resolve, reject) => {
          const cancel = () => { clearTimeout(timer); setImmediate(() => reject(new Error('Operation cancelled'))); };
          const timer = setTimeout(resolve, refuses ? 10 : 40);
          if (options.signal.aborted) cancel(); else options.signal.addEventListener('abort', cancel, { once: true });
        });
        if (refuses) throw new Error(`The core refused ${request.op}`);
        order.push(`end ${request.op}`);
        if (request.op === 'proposal_alignment') return { aligned: true };
        if (request.op === 'create_guided_presentation') return { profile_id: request.input.profile_id, validation: { ready: true }, document: { version: 1, id: request.id, revision: 0, hash: 'a'.repeat(64), sources: [], bindings: [], parts: [], deck: { version: 1, title: 'Synthetic', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'Synthetic', background: 'FFFFFF', elements: [], notes: '' }] } } };
        return { ready: true, issues: [], diagnostics: [] };
      } catch (error) {
        order.push(`${error.message === 'Operation cancelled' ? 'cancelled' : 'refused'} ${request.op}`);
        throw error;
      } finally { inCore -= 1; }
    };
    const { proposal_id } = await call('propose_presentation', { brief });
    const { plan_id } = await call('accept_proposal', { proposal_id, outline_id: 'synthetic', confirmed_by_user: true });
    const settings = `${tool}, the core refuses ${refused}, --core-concurrency ${places}`;
    const reply = await invoke(tool, { input, plan_id });
    // The call reports the request that the core refused and not the cancellation of the other one. By then neither is in the core.
    assert.equal(inCore, 0, `a request of the call is still in the core when the call answers: ${settings}`);
    assert.equal(reply.isError, true, settings);
    assert.equal(reply.content[0].text, `The core refused ${refused}`, settings);
    assert.deepEqual(order, expected, settings);
    assert.equal(reply._meta.aislide_timing.core_calls, coreCalls, settings);
    // The corrected call follows at once. This server does not wait (--busy-timeout-ms 0): it would refuse the call as busy if a
    // request of the failed call still held a place.
    refuse = false;
    const corrected = await call(tool, { input, plan_id });
    assert.deepEqual(corrected.plan_alignment, { aligned: true }, settings);
    assert.equal(inCore, 0, settings);
    // The failed creation kept no deck.
    assert.equal((await call('get_deck_summary')).decks.length, tool === 'create_guided_presentation' ? 1 : 0, settings);
  }, ['--tool-profile', 'full', '--core-concurrency', String(places), '--busy-timeout-ms', '0']);
});

test('multiplex a call whose first request finds the core busy reports that, and its second request is not sent afterwards', async () => {
  const input = structuredClone(guidedExamples()[0]);
  const brief = { version: 1, instruction: 'Synthetic instruction', language: 'en' };
  await feedbackMcpFixture(async ({ call, fixture, registrations }) => {
    const invoke = (name, input) => {
      const entry = registrations.get(name);
      return entry.callback(entry.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const deck = await call('create_presentation', { title: 'Synthetic' });
    const gate = Promise.withResolvers();
    const started = Promise.withResolvers();
    const sent = [];
    fixture.onRequest = async request => {
      if (request.op === 'propose_presentation') return { brief_hash: '1'.repeat(64), status: 'proposed' };
      if (request.op === 'accept_proposal') return { plan_hash: '2'.repeat(64), slides: [] };
      if (request.op === 'preview_presentation') { started.resolve(); await gate.promise; return syntheticPreview(request); }
      sent.push(request.op);
      return request.op === 'proposal_alignment' ? { aligned: true } : { ready: true, issues: [], diagnostics: [] };
    };
    const { proposal_id } = await call('propose_presentation', { brief });
    const { plan_id } = await call('accept_proposal', { proposal_id, outline_id: 'synthetic', confirmed_by_user: true });
    // The preview of another deck holds the one place for longer than a call waits (--busy-timeout-ms 50).
    const preview = invoke('preview_presentation', { deck_id: deck.deck_id, include_images: false });
    await started.promise;
    const reply = await invoke('validate_guided_presentation', { input, plan_id });
    assert.equal(reply.isError, true);
    const busy = JSON.parse(reply.content[0].text);
    assert.deepEqual([busy.code, busy.scope, busy.active_tool], ['busy', 'core:editing', 'preview_presentation']);
    assert.equal(reply._meta.aislide_timing.core_calls, 0, 'neither request of the call got a place');
    // The place becomes free. The comparison with the plan does not take it: it waited for the check and was cancelled with it.
    gate.resolve();
    assert.equal((await preview).isError, undefined);
    await new Promise(resolve => setTimeout(resolve, 80));
    assert.deepEqual(sent, []);
  }, ['--tool-profile', 'full', '--busy-timeout-ms', '50', '--core-concurrency', '1']);
});

test('multiplex the core concurrency option is a number from one to eight or auto, and the workflow guide states what the server runs at once', async () => {
  for (const value of ['0', '9', '2.5', 'many']) await assert.rejects(feedbackMcpFixture(async () => {}, ['--core-concurrency', value]), value);
  const workflow = async value => {
    let text;
    await feedbackMcpFixture(async ({ resources }) => { text = (await resources.get('aislide://authoring/workflow').callback()).contents[0].text; }, ['--core-concurrency', value]);
    return text;
  };
  assert.match(await workflow('1'), /A call does not wait for work on another deck\. The core runs one request at a time \(--core-concurrency 1\), so core requests from different decks take turns in arrival order under the same timeout\. There is no automatic retry/);
  assert.match(await workflow('3'), /A call does not wait for work on another deck\. The core runs up to 3 requests at a time \(--core-concurrency\), so independent calls can be sent together in one turn: calls for different decks, catalog and guide lookups, and validations of separate inputs\. Requests beyond that number, and requests that run alone \(a model or network call, a payload above 16 MiB\), take turns in arrival order under the same timeout\. There is no automatic retry/);
  assert.match(await workflow('auto'), /The core runs (one request at a time|up to [2-4] requests at a time)/);
});

test('a guided deck that get_document returned goes back through apply_transaction, and a description that the assistant changes becomes its own (issue 125)', { timeout: 120000 }, async () => {
  const client = new Client({ name: 'generated-accessibility-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  const marked = deck => deck.slides.flatMap(slide => Object.entries(slide.review?.accessibility ?? {}).filter(([, entry]) => entry.generated).map(([id]) => [slide.id, id]));
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_guided_presentation', { input: guidedExamples().find(input => input.profile_id === 'consulting-decision') });
    const deck = (await call('get_document', { deck_id })).deck;
    const generated = marked(deck);
    assert.ok(generated.length >= 2, JSON.stringify(generated));
    const { revision } = await call('get_deck_summary', { deck_id });
    // The deck back unchanged changes nothing, and the core's descriptions keep their mark.
    assert.equal((await call('apply_transaction', { deck_id, expected_revision: revision, operations: [{ op: 'replace', path: '/deck', value: deck }] })).revision, revision);
    assert.deepEqual(marked((await call('get_document', { deck_id })).deck), generated);
    // A description that the assistant changes is its own; the others stay the core's.
    const [[slide_id, element_id]] = generated;
    const edited = structuredClone(deck);
    const entry = edited.slides.find(slide => slide.id === slide_id).review.accessibility[element_id];
    entry.description = 'Synthetic description written by the assistant.';
    const changed = await call('apply_transaction', { deck_id, expected_revision: revision, operations: [{ op: 'replace', path: '/deck', value: edited }] });
    assert.equal(changed.revision, revision + 1);
    const after = (await call('get_document', { deck_id })).deck;
    assert.deepEqual(after.slides.find(slide => slide.id === slide_id).review.accessibility[element_id], { title: entry.title, description: entry.description });
    assert.deepEqual(marked(after), generated.slice(1));
    // set_accessibility writes the user's description, so it takes no generated.
    const metadata = { description: 'Synthetic.', generated: true };
    await assert.rejects(() => edit(call, 'set_accessibility', { deck_id, expected_revision: changed.revision, slide_id, element_id, metadata }), /Unrecognized key: .*generated/);
  } finally {
    await client.close();
  }
});

// A PNG of noise, which does not compress: its size is close to three bytes a pixel.
function noisePng(width, height) {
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
  const rows = randomBytes((width * 3 + 1) * height);
  for (let row = 0; row < height; row += 1) rows[row * (width * 3 + 1)] = 0;
  return Buffer.concat([Buffer.from('89504e470d0a1a0a', 'hex'), chunk('IHDR', header), chunk('IDAT', deflateSync(rows)), chunk('IEND', Buffer.alloc(0))]);
}

test('get_document reads a slide or an object of it, and preflight_presentation joins the reports that it is asked for', async () => {
  await feedbackMcpFixture(async ({ registrations, call, calls, fixture }) => {
    const text = { type: 'text', id: 'inner', x: 0, y: 0, width: 80, height: 40, text: 'Words', font_size: 20, color: '000000', bold: false };
    const parts = [{ slide_id: 'slide-1', element_id: 'part', spec: { preset: 'flow/open-steps' }, stale: false }, { slide_id: 'other', element_id: 'part', spec: {}, stale: true }];
    const elements = [{ type: 'group', id: 'part', x: 0, y: 0, width: 80, height: 40, children: [text] }];
    fixture.onRequest = request => {
      if (['preflight_presentation', 'measure_layout', 'check_accessibility', 'inspect_document'].includes(request.op)) return { report: request.op };
      const answer = fixture.answer(request);
      return request.op === 'create_presentation' ? { ...answer, parts, deck: { ...answer.deck, slides: [{ ...answer.deck.slides[0], elements }] } } : answer;
    };
    const { deck_id } = await call('create_presentation', { title: 'Synthetic' });
    const whole = await call('get_document', { deck_id });
    const { revision, hash, deck: { slides: [slide] } } = whole;
    assert.deepEqual(await call('get_document', { deck_id, slide_id: 'slide-1' }), { deck_id, revision, hash, slide, parts: [parts[0]] });
    assert.deepEqual(await call('get_document', { deck_id, slide_id: 'slide-1', id: 'part' }), { deck_id, revision, hash, slide_id: 'slide-1', element: elements[0], spec: parts[0].spec, stale: false });
    assert.deepEqual(await call('get_document', { deck_id, slide_id: 'slide-1', id: 'inner' }), { deck_id, revision, hash, slide_id: 'slide-1', element: text });
    assert.deepEqual((await call('get_document', { deck_id, history: true })).document, whole);

    calls.length = 0;
    const invoke = async (name, input) => { const tool = registrations.get(name); return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal }); };
    for (const [name, input, reason] of [['get_document', { deck_id, id: 'part' }, /slide_id too/], ['get_document', { deck_id, slide_id: 'none' }, /Unknown slide ID/], ['get_document', { deck_id, slide_id: 'slide-1', id: 'none' }, /get_deck_summary with slide_id lists them/],
      ['get_document', { deck_id, slide_id: 'slide-1', history: true }, /whole session/], ['get_document', { deck_id, binary: 'omit', history: true }, /whole session/], ['get_deck_summary', { slide_id: 'slide-1' }, /belong to deck_id/],
      ['preflight_presentation', { deck_id, checks: ['accessibility'], options: {} }, /options belong to the check layout/]]) {
      const { isError, content } = await invoke(name, input);
      assert.ok(isError && reason.test(content[0].text), `${name} ${JSON.stringify(input)}: ${content[0].text}`);
    }
    assert.equal(calls.length, 0);
    const { inputSchema } = registrations.get('preflight_presentation').config;
    for (const checks of [[], ['layout', 'layout'], ['unknown']]) assert.equal(inputSchema.safeParse({ deck_id, checks }).success, false);
    const sent = () => calls.splice(0).map(({ request: { op, document, deck, options } }) => [op, (document?.deck ?? deck).title, options]);
    assert.deepEqual(await call('preflight_presentation', { deck_id, options: { page_indices: [0] } }), { deck_id, revision, hash, layout: { report: 'preflight_presentation', page_scope: { total: 1, selected: 1, unselected: 0 } } });
    assert.deepEqual(sent(), [['preflight_presentation', whole.deck.title, { page_indices: [0] }]]);
    assert.deepEqual(await call('preflight_presentation', { deck_id, checks: ['personal_data', 'accessibility', 'measurements'] }), { deck_id, revision, hash,
      personal_data: { report: 'inspect_document' }, accessibility: { report: 'check_accessibility' }, measurements: { report: 'measure_layout' } });
    assert.deepEqual(sent().map(([op]) => op).sort(), ['check_accessibility', 'inspect_document', 'measure_layout']);
  });
});

test('an answer above the size of one MCP message is an error that keeps the server and its decks, and binary:"omit" reads a deck with pictures', { timeout: 240000 }, async () => {
  // The real server over stdio and the real SDK client, which ends the connection when a message is above 10 MiB.
  const outDir = await mkdtemp(join(tmpdir(), 'aislide-large-answer-'));
  const client = new Client({ name: 'large-answer-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full', '--output-dir', outDir], stderr: 'pipe', env: coreEnvironment });
  const call = async (name, args = {}) => {
    const result = await client.callTool({ name, arguments: args });
    assert.ok(!result.isError, `${name}: ${JSON.stringify(result.content).slice(0, 600)}`);
    return JSON.parse(result.content[0].text);
  };
  const at = (root, path) => path.slice(1).split('/').reduce((node, key) => node[key], root);
  try {
    await client.connect(transport);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic pictures' });
    const empty = await call('get_deck_summary', { deck_id });
    const slide_id = empty.slides[0].id;
    // Nine pictures of one mebibyte each: a document of more than 12 MiB of JSON.
    const picture = noisePng(590, 590);
    assert.ok(picture.length > 1000000 && picture.length <= 1048576, String(picture.length));
    const ids = Array.from({ length: 9 }, (_, index) => `picture-${index + 1}`);
    await call('apply_operations', { deck_id, expected_revision: empty.revision, expected_hash: empty.hash, operations: ids.map((id, index) => ({ op: 'add_picture', slide_id, id,
      base64: picture.toString('base64'), mime_type: 'image/png', alt: `Synthetic noise ${index + 1}`, frame: { x: 40 + index * 130, y: 300, width: 120, height: 120 } })) });
    const summary = await call('get_deck_summary', { deck_id });
    const name = 'get_document';
    for (const input of [{}, { slide_id }, { history: true }]) {
      const result = await client.callTool({ name, arguments: { deck_id, ...input } });
      assert.equal(result.isError, true, JSON.stringify(input));
      const message = result.content[0].text;
      const stated = new RegExp(`^${name}: the answer is \\d+\\.\\d MiB \\((\\d+) bytes\\), above the 8\\.0 MiB \\(8388608 bytes\\) that one answer may carry\\. Nothing was changed and every deck stays open\\. `).exec(message);
      assert.ok(stated, message);
      assert.ok(Number(stated[1]) > 10 * 1048576, 'the answer was above what the client reads');
      assert.match(message, input.history ? /Undo history.*export_file/ : /get_document with binary:"omit".*slide_id.*export_file/);
      assert.ok(Buffer.byteLength(JSON.stringify(result)) < 2048, 'the error is small');
    }
    // The server is still there, with the deck as it was.
    const after = await call('get_deck_summary', { deck_id });
    assert.equal(after.revision, summary.revision); assert.equal(after.hash, summary.hash);
    assert.ok((await call('get_deck_summary')).decks.some(deck => deck.deck_id === deck_id));

    // The same document without its base64 values, which omitted.binary lists.
    const light = await call('get_document', { deck_id, binary: 'omit' });
    assert.equal(light.revision, summary.revision); assert.equal(light.hash, summary.hash);
    const elements = light.deck.slides[0].elements;
    const pictures = elements.filter(element => element.type === 'picture');
    assert.deepEqual(pictures.map(element => element.id), ids);
    for (const element of pictures) { assert.equal(element.base64, ''); assert.equal(element.mime_type, 'image/png'); assert.match(element.alt, /^Synthetic noise \d$/); }
    assert.deepEqual(light.omitted, { binary: pictures.map(element => ({ path: `/deck/slides/0/elements/${elements.indexOf(element)}/base64`, bytes: picture.length })) });
    assert.deepEqual(await call('get_document', { deck_id, slide_id, binary: 'omit' }), { deck_id, revision: light.revision, hash: light.hash, slide: light.deck.slides[0], parts: [],
      omitted: { binary: light.omitted.binary.map(entry => ({ ...entry, path: entry.path.replace('/deck/slides/0', '/slide') })) } });
    // One object is small enough with its bytes.
    assert.equal((await call('get_document', { deck_id, slide_id, id: ids[4] })).element.base64, picture.toString('base64'));

    // A deck that fits comes back whole by default, as before. Leaving the binary out changes the base64 values and nothing else,
    // also for the file that the deck was opened from.
    const small = await call('create_presentation', { title: 'Synthetic small' });
    const tiny = noisePng(8, 8);
    const page = (await call('get_deck_summary', { deck_id: small.deck_id })).slides[0].id;
    await edit(call, 'add_picture', { deck_id: small.deck_id, expected_revision: 0, slide_id: page, id: 'tiny', base64: tiny.toString('base64'), mime_type: 'image/png', alt: 'Synthetic tiny' });
    // A vector picture keeps its SVG source beside the PNG that stands in for it.
    const vector = '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8"><rect width="8" height="8" fill="#087F73"/></svg>';
    await call('add_asset', { deck_id: small.deck_id, expected_revision: 1, slide_id: page, id: 'vector', size: 64, alt: 'Synthetic vector', mime_type: 'image/svg+xml', base64: Buffer.from(vector).toString('base64') });
    // The id of an element is any text, also the name of a field that carries bytes or a name that JavaScript treats in its own way. The
    // review of a slide keeps the header rule and the accessibility of an element under its id.
    const named = await call('get_deck_summary', { deck_id: small.deck_id });
    const marks = ['base64', 'svg', '__proto__'];
    await call('apply_operations', { deck_id: small.deck_id, expected_revision: named.revision, expected_hash: named.hash, operations: [
      { op: 'add_elements', slide_id: page, elements: marks.map((id, index) => ({ type: 'table', id, x: 80, y: 120 + index * 160, width: 400, height: 120, rows: [['Synthetic', 'Value'], ['Row', '1']], font_size: 20 })) },
      ...marks.map(element_id => ({ op: 'set_table_headers', slide_id: page, element_id, policy: 'first_row' })),
      ...marks.map(element_id => ({ op: 'set_accessibility', slide_id: page, element_id, metadata: { title: `Synthetic ${element_id}`, description: 'A synthetic table', decorative: false } })),
    ] });
    const read = async binary => (await client.callTool({ name: 'get_document', arguments: { deck_id: small.deck_id, binary } })).content[0].text;
    const complete = JSON.parse(await read('include'));
    for (const id of marks) {
      assert.equal(Object.getOwnPropertyDescriptor(complete.deck.slides[0].review.table_headers, id)?.value, 'first_row', id);
      assert.equal(Object.getOwnPropertyDescriptor(complete.deck.slides[0].review.accessibility, id)?.value.title, `Synthetic ${id}`, id);
    }
    const { omitted: left, ...reviewed } = JSON.parse(await read('omit'));
    assert.deepEqual(left.binary.map(entry => entry.path.replace(/\/\d+/g, '/0')).sort(), ['/deck/slides/0/elements/0/base64', '/deck/slides/0/elements/0/base64', '/deck/slides/0/elements/0/svg']);
    for (const { path } of left.binary) at(reviewed, path.slice(0, path.lastIndexOf('/')))[path.slice(path.lastIndexOf('/') + 1)] = at(complete, path);
    assert.equal(JSON.stringify(reviewed), JSON.stringify(complete), 'the texts under those names are as they were');
    const exported = await call('export_file', { deck_id: small.deck_id, filename: 'small.pptx' });
    const file = await readFile(exported.path);
    const opened = await openFile(call, file.toString('base64'));
    const full = await call('get_document', { deck_id: opened.deck_id });
    assert.deepEqual(Buffer.from(full.origin.base64, 'base64'), file);
    assert.equal(full.omitted, undefined);
    assert.deepEqual(await call('get_document', { deck_id: opened.deck_id, binary: 'include' }), full);
    const { omitted, ...restored } = await call('get_document', { deck_id: opened.deck_id, binary: 'omit' });
    assert.ok(omitted.binary.some(entry => entry.path === '/origin/base64' && entry.bytes === file.length), JSON.stringify(omitted));
    assert.ok(omitted.binary.some(entry => entry.path.startsWith('/deck/slides/0/elements/') && entry.bytes === tiny.length), JSON.stringify(omitted));
    assert.equal(omitted.binary.filter(entry => /^\/deck\/slides\/0\/elements\/\d+\/svg$/.test(entry.path)).length, 1, JSON.stringify(omitted));
    for (const { path, bytes } of omitted.binary) {
      const end = path.lastIndexOf('/');
      const holder = at(restored, path.slice(0, end));
      const key = path.slice(end + 1);
      const value = at(full, path);
      assert.equal(holder[key], ''); assert.equal(Buffer.from(value, 'base64').length, bytes, path);
      holder[key] = value;
    }
    assert.deepEqual(restored, full);
    // Recovery takes the whole document, not the one without its bytes.
    const recovered = await call('recover_presentation', { document_json: JSON.stringify(full) });
    assert.deepEqual(await call('get_document', { deck_id: recovered.deck_id }), full);
    assert.equal((await client.callTool({ name: 'recover_presentation', arguments: { document_json: JSON.stringify(restored).replace(full.origin.base64, '') } })).isError, true);
  } finally {
    await client.close();
    await rm(outDir, { recursive: true, force: true });
  }
});

test('binary:"omit" leaves out the bytes of a file and no text that an author keeps under the same name', async () => {
  await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
    const bytes = text => Buffer.from(text).toString('base64');
    const icon = alt => ({ base64: bytes(alt), mime_type: 'image/png', alt, decorative: false });
    const frame = { x: 0, y: 0, width: 80, height: 80 };
    // Every kind of object that carries bytes, and the maps by element or slide id with the names of their fields as ids. JSON.parse makes
    // "__proto__" a member like any other, as it is in what the core sends.
    const synthetic = document => ({ ...document,
      deck: { ...document.deck,
        embedded_fonts: [{ family: 'Synthetic', style: 'Regular', base64: bytes('font'), license_acknowledged: false }],
        design: { theme: { name: 'Synthetic', colors: { dk1: '000000' } }, masters: [{ id: 'master', elements: [{ type: 'picture', id: 'logo', ...frame, base64: bytes('logo'), mime_type: 'image/jpeg', alt: '' }] }], layouts: [] },
        slides: [{ ...document.deck.slides[0],
          elements: [{ type: 'group', id: 'group', ...frame, children: [{ type: 'picture', id: 'vector', ...frame, base64: bytes('raster'), svg: bytes('vector'), mime_type: 'image/png', alt: 'base64' }] }],
          review: JSON.parse(`{"table_headers":{"base64":"first_row","svg":"both","mime_type":"none","sha256":"none","__proto__":"first_column"},
            "accessibility":{"base64":{"title":"Synthetic","decorative":false},"__proto__":{"title":"Kept","decorative":false},"constructor":{"decorative":true}}}`) }] },
      references: { page_sha256: { base64: 'a'.repeat(64), sha256: 'b'.repeat(64), svg: 'c'.repeat(64) } },
      parts: [{ slide_id: 'slide-1', element_id: 'part', spec: { data: { kind: 'nodes', nodes: [{ id: 'base64', label: 'base64', icon: icon('node') }] } } }],
      origin: { base64: bytes('opened file'), sha256: 'd'.repeat(64), native: true } });
    fixture.onRequest = request => request.op === 'create_presentation' ? synthetic(fixture.answer(request)) : fixture.answer(request);
    const { deck_id } = await call('create_presentation', { title: 'Synthetic' });
    const read = async (name, binary) => {
      const tool = registrations.get(name);
      const { content, structuredContent, isError } = await tool.callback(tool.config.inputSchema.parse({ deck_id, binary }), { signal: new AbortController().signal });
      assert.ok(!isError, content[0].text);
      // The full profile gives the same answer a second time as an object.
      assert.equal(JSON.stringify(structuredContent), content[0].text);
      return content[0].text;
    };
    const fields = { get_document: [['/deck/slides/0/elements/0/children/0/base64', 'raster'], ['/deck/slides/0/elements/0/children/0/svg', 'vector'], ['/deck/embedded_fonts/0/base64', 'font'],
      ['/deck/design/masters/0/elements/0/base64', 'logo'], ['/parts/0/spec/data/nodes/0/icon/base64', 'node'], ['/origin/base64', 'opened file']] };
    for (const [name, expected] of Object.entries(fields)) {
      const whole = await read(name, 'include');
      const { omitted, ...light } = JSON.parse(await read(name, 'omit'));
      assert.deepEqual(new Map(omitted.binary.map(entry => [entry.path, entry.bytes])), new Map(expected.map(([path, text]) => [path, text.length])), name);
      for (const [path, text] of expected) {
        const keys = path.slice(1).split('/');
        const holder = keys.slice(0, -1).reduce((node, key) => node[key], light);
        assert.equal(holder[keys.at(-1)], '', path);
        holder[keys.at(-1)] = bytes(text);
      }
      assert.equal(JSON.stringify(light), whole, `${name}: everything else is as it was`);
    }
  });
});

test('an error that quotes a long part of its request is cut to its beginning, and the server keeps its decks', { timeout: 240000 }, async () => {
  // The real server over stdio and the real SDK client, which ends the connection when a message is above 10 MiB.
  const client = new Client({ name: 'large-error-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  try {
    await client.connect(transport);
    const created = await client.callTool({ name: 'create_presentation', arguments: { title: 'Synthetic' } });
    const { deck_id } = JSON.parse(created.content[0].text);
    const document = JSON.parse((await client.callTool({ name: 'get_document', arguments: { deck_id } })).content[0].text);
    // 12 MiB of a character that takes two UTF-16 units: with and without one unit before it, one of the two cuts falls in its middle.
    const long = '\u{1F600}'.repeat(3 * 1048576);
    const failed = async (name, args) => {
      const result = await client.callTool({ name, arguments: args });
      assert.equal(result.isError, true, name.slice(0, 40));
      assert.equal(result.content.length, 1);
      return result.content[0].text;
    };
    const errors = {
      // The SDK checks the arguments before a tool runs.
      'an unknown argument': [await failed('get_design', { deck_id, [long]: 1 }), /^MCP error -32602: Input validation error: Invalid arguments for tool get_design: [^\u{1F600}]*\u{1F600}{900}/u],
      'an unknown argument, one unit on': [await failed('get_design', { deck_id, [`n${long}`]: 1 }), /^MCP error -32602: Input validation error: Invalid arguments for tool get_design: [^\u{1F600}]*n\u{1F600}{900}/u],
      // The core checks the document that a tool hands on.
      'an unknown field of a document': [await failed('recover_presentation', { document_json: JSON.stringify({ ...document, [long]: 1 }) }), /^[^\u{1F600}]*unknown field [^\u{1F600}]*\u{1F600}{900}/u],
      'an unknown tool': [await failed(long, {}), /^MCP error -32602: Tool \u{1F600}{900}/u],
      // An error of the protocol, which is not the answer of a tool.
      'an unknown resource': [await client.readResource({ uri: `aislide://${'n'.repeat(11 * 1048576)}` }).then(() => assert.fail('there is no such resource'), error => {
        assert.equal(error.code, -32602);
        return error.message;
      }), /^MCP error -32602: .*Resource aislide:\/\/n{900}/],
    };
    for (const [what, [message, beginning]] of Object.entries(errors)) {
      assert.match(message, beginning, what);
      const stated = /… \(cut here: the whole error is 1[12]\.\d MiB \((\d+) bytes\), above the 8\.0 MiB \(8388608 bytes\) that one answer may carry\)$/.exec(message);
      assert.ok(stated && Number(stated[1]) > 10 * 1048576, `${what}: ${message.slice(-300)}`);
      assert.ok(message.isWellFormed() && Buffer.byteLength(message) < 8192, `${what}: ${Buffer.byteLength(message)} bytes`);
    }
    const decks = JSON.parse((await client.callTool({ name: 'get_deck_summary', arguments: {} })).content[0].text).decks;
    assert.deepEqual(decks.map(deck => deck.deck_id), [deck_id]);
  } finally {
    await client.close();
  }
});

test('a progress token and a request id come back unchanged up to 1 MiB, and longer ones cost neither the connection nor the decks', { timeout: 240000 }, async () => {
  // The real server over stdio and the real SDK client, which ends the connection when a message is above 10 MiB.
  const client = new Client({ name: 'long-identifier-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const tokens = [];
  try {
    await client.connect(transport);
    client.setNotificationHandler(ProgressNotificationSchema, ({ params }) => { tokens.push(params.progressToken); });
    const read = async (name, args, _meta) => {
      const result = await client.callTool({ name, arguments: args, ...(_meta ? { _meta } : {}) });
      assert.ok(!result.isError, result.content[0].text.slice(0, 300));
      return JSON.parse(result.content[0].text);
    };
    const titles = async () => (await read('get_deck_summary', {})).decks.map(deck => deck.title);
    const { deck_id } = await read('create_presentation', { title: 'First' });

    // The size counts as JSON, in which a control character takes six bytes.
    const longest = 't'.repeat(1048576 - 2);
    for (const [what, progressToken, notified] of [['1 MiB', longest, true], ['one byte more', `${longest}t`, false], ['escapes', '\u0001'.repeat(200000), false], ['11 MiB', 't'.repeat(11 * 1048576), false]]) {
      tokens.length = 0;
      const { pages } = await read('preview_presentation', { deck_id, options: { max_dimension: 160 } }, { progressToken });
      // A preview of more than five seconds reports more than once.
      assert.ok(pages.length === 1 && (tokens.length > 0) === notified && tokens.every(token => token === progressToken), `${what}: ${tokens.map(token => token.length)}`);
    }

    // The client numbers its requests itself. The answer to a request that is sent past it reaches it as one that it does not know.
    const answer = (id, method, params) => new Promise((done, failed) => {
      client.onerror = error => done(JSON.parse(error.message.replace(/^Received a response for an unknown message ID: /, '')));
      client.onclose = () => failed(new Error('The connection was closed'));
      transport.send({ jsonrpc: '2.0', id, method, params }).catch(failed);
    });
    const create = title => ['tools/call', { name: 'create_presentation', arguments: { title } }];
    const answered = await answer(longest, ...create('Second'));
    assert.ok(answered.id === longest && !answered.result.isError);
    for (const [what, id, method, params] of [['one byte more', `${longest}t`, ...create('Third')], ['11 MiB', 't'.repeat(11 * 1048576), ...create('Fourth')], ['no tool', 't'.repeat(11 * 1048576), 'tools/list', {}]]) {
      const { error, ...rest } = await answer(id, method, params);
      assert.deepEqual(rest, { jsonrpc: '2.0' }, what);
      assert.deepEqual(error, { code: -32600, message: `The id of the request is ${((id.length + 2) / 1048576).toFixed(1)} MiB (${id.length + 2} bytes) as JSON, above the 1.0 MiB (1048576 bytes) that an answer can repeat. The request was not carried out, and every deck stays open.` });
    }
    assert.deepEqual(await titles(), ['First', 'Second']);
  } finally {
    client.onclose = undefined;
    await client.close();
  }
});

test('the limit of an answer holds for every tool to the byte, and the error says when the call was carried out', async () => {
  await feedbackMcpFixture(async ({ registrations, call, fixture }) => {
    const invoke = (name, input) => {
      const tool = registrations.get(name);
      return tool.callback(tool.config.inputSchema.parse(input), { signal: new AbortController().signal });
    };
    const { deck_id } = await call('create_presentation', { title: 'Synthetic' });
    // A read-only tool that hands on what the core answers.
    let length = 8 * 1048576;
    fixture.onRequest = request => request.op === 'search_text' ? { matches: ['x'.repeat(length)] } : fixture.answer(request);
    const refused = await invoke('search_text', { deck_id, options: { query: 'x' } });
    assert.equal(refused.isError, true);
    const stated = /^search_text: the answer is 8\.0 MiB \((\d+) bytes\), above the 8\.0 MiB \(8388608 bytes\) that one answer may carry\. Nothing was changed and every deck stays open\. Ask for less in one call: /.exec(refused.content[0].text);
    assert.ok(stated, refused.content[0].text);
    // The size that the error states is the size that is compared: an answer of exactly the limit passes, one more byte does not.
    length -= Number(stated[1]) - 8 * 1048576;
    const passed = await invoke('search_text', { deck_id, options: { query: 'x' } });
    assert.ok(!passed.isError, passed.content[0].text.slice(0, 300));
    assert.equal(Buffer.byteLength(JSON.stringify({ content: passed.content })), 8 * 1048576);
    length += 1;
    const over = await invoke('search_text', { deck_id, options: { query: 'x' } });
    assert.equal(over.isError, true);
    assert.match(over.content[0].text, /\(8388609 bytes\), above the 8\.0 MiB \(8388608 bytes\)/);

    // A tool that changes the deck has changed it by the time its answer is measured, and the error says so.
    fixture.onRequest = request => request.op === 'set_reading_order'
      ? { document: { ...request.document, revision: request.document.revision + 1, hash: 'c'.repeat(64) }, receipt: { inverse: [] }, warnings: ['x'.repeat(8 * 1048576)] }
      : fixture.answer(request);
    const changed = await invoke('set_reading_order', { deck_id, expected_revision: 0, slide_id: 'slide-1', order: [] });
    assert.equal(changed.isError, true);
    assert.match(changed.content[0].text, /^set_reading_order: the answer is 8\.0 MiB \(\d+ bytes\), above the 8\.0 MiB \(8388608 bytes\) that one answer may carry\. The call itself was carried out and every deck stays open: read the current revision with get_deck_summary before any retry\. /);
    fixture.onRequest = undefined;
    const summary = await call('get_deck_summary', { deck_id });
    assert.equal(summary.revision, 1); assert.equal(summary.hash, 'c'.repeat(64));

    // The error of ingest_source names the handle. A caller can give the place of the source back with it: more
    // sources than the session holds go through here one after another.
    fixture.onRequest = request => request.op === 'ingest' ? { sha256: 'd'.repeat(64), tables: [], text: 'x'.repeat(8 * 1048576) } : fixture.answer(request);
    for (let index = 1; index <= 9; index += 1) {
      const ingested = await invoke('ingest_source', { name: `synthetic-${index}.txt`, format: 'text', base64: Buffer.from('Synthetic').toString('base64') });
      assert.equal(ingested.isError, true);
      const kept = /^ingest_source: the answer is 8\.0 MiB .* The source is kept as source_id ([0-9a-f-]{36})\. Release it with close_asset and ingest a file with fewer rows or columns: .* cannot be saved as PPTX, /.exec(ingested.content[0].text);
      assert.ok(kept, ingested.content[0].text);
      assert.deepEqual((await call('get_deck_summary')).sources.map(({ source_id }) => source_id), [kept[1]]);
      assert.deepEqual(await call('close_asset', { source_id: kept[1] }), { closed: kept[1] });
    }

    // Where the text alone is above the limit, leaving out the binary does not help. The advice then names a tool that answers with less.
    fixture.onRequest = request => request.op === 'create_presentation' ? { ...fixture.answer(request), sources: [{ id: 'synthetic', text: 'x'.repeat(8 * 1048576) }] } : fixture.answer(request);
    const wordy = await call('create_presentation', { title: 'Synthetic text' });
    fixture.onRequest = undefined;
    const whole = await invoke('get_document', { deck_id: wordy.deck_id });
    assert.equal(whole.isError, true);
    assert.match(whole.content[0].text, / every deck stays open\. Call get_document with binary:"omit" /);
    const text = await invoke('get_document', { deck_id: wordy.deck_id, binary: 'omit' });
    assert.equal(text.isError, true);
    assert.match(text.content[0].text, / every deck stays open\. What is left without the base64 payloads is text\. Read one slide with slide_id, /);
    assert.equal((await call('get_document', { deck_id: wordy.deck_id, slide_id: 'slide-1' })).slide.id, 'slide-1');
  });
});

test('after an edit the review page asks the core only for the slides that the edit changed, and each page shows its slide as it is', async () => {
  await feedbackMcpFixture(async ({ call, calls, fixture }) => {
    const { request } = await import('node:http');
    const slide = index => ({ id: `slide-${index + 1}`, title: `Synthetic ${index + 1}`, background: 'FFFFFF', notes: '',
      elements: [{ type: 'text', id: 'label', x: 40, y: 40, width: 400, height: 80, text: `Synthetic ${index + 1}`, font_size: 24, color: '@dk1', bold: false }] });
    // The stand-in core draws a slide as the text of what is drawn of it, so an image shows which state of its slide it was made from.
    const drawn = value => Buffer.from(JSON.stringify([value.elements, value.background]));
    const at = (root, path) => path.split('/').slice(1).reduce((node, key) => node[key], root);
    let reduce = false;
    fixture.onRequest = coreRequest => {
      if (coreRequest.op === 'create_presentation') {
        const created = fixture.answer(coreRequest);
        created.deck.slides = Array.from({ length: 6 }, (_unused, index) => slide(index));
        return created;
      }
      if (coreRequest.op === 'transaction') {
        // The JSON Patch operations of this test: replace a value, and move a slide.
        const document = structuredClone(coreRequest.document);
        for (const operation of coreRequest.transaction.operations) {
          const parent = at(document, operation.path.slice(0, operation.path.lastIndexOf('/')));
          const key = operation.path.slice(operation.path.lastIndexOf('/') + 1);
          if (operation.op === 'replace') parent[key] = operation.value;
          else parent.splice(Number(key), 0, ...parent.splice(Number(operation.from.slice(operation.from.lastIndexOf('/') + 1)), 1));
        }
        document.revision += 1;
        document.hash = createHash('sha256').update(JSON.stringify(document.deck)).digest('hex');
        return { document, receipt: { inverse: [{ op: 'replace', path: '/deck', value: coreRequest.document.deck }] } };
      }
      if (coreRequest.op === 'undo_transaction') {
        const deck = coreRequest.receipt.inverse[0].value;
        return { document: { ...coreRequest.document, deck, revision: coreRequest.document.revision + 1, hash: createHash('sha256').update(JSON.stringify(deck)).digest('hex') },
          receipt: { inverse: [{ op: 'replace', path: '/deck', value: coreRequest.document.deck }] } };
      }
      if (coreRequest.op !== 'preview_presentation') return fixture.answer(coreRequest);
      const { document, options } = coreRequest;
      return { revision: document.revision, hash: document.hash, warnings: [], office_visual_parity: false,
        requested_max_dimension: options.max_dimension, actual_max_dimension: reduce ? options.max_dimension * 3 / 4 : options.max_dimension, quality_reduced: reduce,
        images: options.page_indices.map(page => ({ base64: drawn(document.deck.slides[page]).toString('base64'), mime_type: 'image/png', width: 1, height: 1 })),
        pages: options.page_indices.map((page_index, image_index) => ({ page_index, image_index, width: 1, height: 1 })) };
    };
    const { deck_id } = await call('create_presentation', { title: 'Synthetic review' });
    const opened = await call('open_review', { deck_id });
    const url = new URL(opened.url);
    const image = (index, hash) => new Promise((done, fail) => {
      const sent = request({ host: '127.0.0.1', port: url.port, path: `/api/decks/${deck_id}/pages/${index}?hash=${hash}`, agent: false,
        headers: { Host: url.host, 'X-AISlide-Review-Token': url.hash.slice('#token='.length) } }, response => {
        const chunks = [];
        response.on('data', chunk => chunks.push(chunk));
        response.on('end', () => done({ status: response.statusCode, body: Buffer.concat(chunks) }));
      });
      sent.on('error', fail);
      sent.end();
    });
    const previews = () => calls.filter(entry => entry.request.op === 'preview_presentation').map(entry => entry.request.options.page_indices);
    // Reads every page as the page does after a change, checks each against the slide that the deck has there now, and returns the
    // pages that the core was asked for meanwhile.
    const pages = async hash => {
      const before = previews().length;
      const { deck } = await call('get_document', { deck_id });
      for (let index = 0; index < deck.slides.length; index += 1) {
        const response = await image(index, hash);
        assert.equal(response.status, 200, `page ${index}`);
        assert.equal(response.body.toString(), drawn(deck.slides[index]).toString(), `page ${index} shows its slide as it is`);
      }
      return previews().slice(before);
    };
    const edit = async operations => {
      const { revision } = await call('get_deck_summary', { deck_id });
      return (await call('apply_transaction', { deck_id, expected_revision: revision, operations })).hash;
    };
    assert.deepEqual(await pages(opened.hash), [[0, 1, 2, 3], [4, 5]], 'every slide is drawn once');
    assert.deepEqual(await pages(opened.hash), [], 'and not again for the same revision');
    // An edit of one slide: that slide alone is drawn again.
    let hash = await edit([{ op: 'replace', path: '/deck/slides/1/elements/0/text', value: 'Synthetic edit' }]);
    assert.deepEqual(await pages(hash), [[1]]);
    // An edit of what is not drawn, and slides that change places: nothing is drawn again, and each image follows its slide.
    hash = await edit([{ op: 'replace', path: '/deck/slides/2/notes', value: 'Synthetic note' }]);
    assert.deepEqual(await pages(hash), []);
    hash = await edit([{ op: 'move', from: '/deck/slides/5', path: '/deck/slides/0' }]);
    assert.deepEqual(await pages(hash), []);
    // Slides in two batches: one request for each batch, with the changed slides only.
    hash = await edit([{ op: 'replace', path: '/deck/slides/0/background', value: 'EEEEEE' }, { op: 'replace', path: '/deck/slides/3/background', value: 'DDDDDD' },
      { op: 'replace', path: '/deck/slides/4/elements/0/text', value: 'Synthetic second edit' }]);
    assert.deepEqual(await pages(hash), [[0, 3], [4]]);
    // An undo brings back a slide whose image was dropped when the revision no longer showed it: it is drawn again, alone.
    await call('undo', { deck_id });
    hash = (await call('get_deck_summary', { deck_id })).hash;
    assert.deepEqual(await pages(hash), [[0, 3], [4]]);
    // An image that the core drew smaller than asked, to fit its batch into the output limit, is of its revision alone: the next
    // revision draws the slide again, although it is as it was.
    reduce = true;
    hash = await edit([{ op: 'replace', path: '/deck/slides/2/elements/0/text', value: 'Synthetic third edit' }]);
    assert.deepEqual(await pages(hash), [[2]]);
    reduce = false;
    hash = await edit([{ op: 'replace', path: '/deck/slides/5/notes', value: 'Synthetic note' }]);
    assert.deepEqual(await pages(hash), [[2]]);
    hash = await edit([{ op: 'replace', path: '/deck/slides/5/notes', value: 'Synthetic second note' }]);
    assert.deepEqual(await pages(hash), []);
  }, ['--tool-profile', 'full', '--review-mode', 'on']);
});

test('the counts that the tool descriptions and the documents state are the counts of the core catalogs', async () => {
  // The catalogs of the real core: a count written into a description or a document goes stale when a pattern or a preset is added.
  const { patterns } = await requestCore({ op: 'layout_patterns' });
  const { presets } = await requestCore({ op: 'part_catalog' });
  const interactive = presets.filter(preset => preset.id.startsWith('interactive/')).length;
  const categories = new Set(presets.map(preset => preset.category)).size;
  const words = ['zero', 'one', 'two', 'three', 'four', 'five', 'six', 'seven', 'eight', 'nine', 'ten'];
  // The numbers that a text states where the pattern matches, as digits or as a word up to ten.
  const stated = (text, pattern, where) => {
    const match = pattern.exec(text);
    assert.ok(match, `${where}: the sentence with the count is gone; state the count where this test finds it`);
    return match.slice(1).map(value => words.includes(value) ? words.indexOf(value) : Number(value));
  };
  await feedbackMcpFixture(async ({ registrations }) => {
    const description = name => registrations.get(name).config.description;
    assert.deepEqual(stated(description('layout_patterns'), /^Search (\d+) original slide-body layout patterns/, 'layout_patterns'), [patterns.length]);
    assert.deepEqual(stated(description('part_catalog'), /^Search (\d+) original presets including (\w+) typed interactive prototypes/, 'part_catalog'), [presets.length, interactive]);
  });
  const api = (await readFile(resolve('docs/api.md'), 'utf8')).replace(/\r?\n/g, ' ');
  assert.deepEqual(stated(api, /`layout_patterns` returns (\d+) original slide-body patterns/, 'docs/api.md, layout_patterns'), [patterns.length]);
  assert.deepEqual(stated(api, /\| `part_catalog` \| None \| Version, (\d+) presets \(including (\w+) interactive prototypes/, 'docs/api.md, the table of tools'), [presets.length, interactive]);
  assert.deepEqual(stated(api, /Including the (\w+) interactive prototypes, the catalog now has (\d+) entries in (\d+) categories/, 'docs/api.md, the part catalog'), [interactive, presets.length, categories]);
  assert.deepEqual(stated(api, /(\d+) presets across (\d+) categories/, 'docs/api.md, the interactive presets'), [presets.length, categories]);
  const authoring = (await readFile(resolve('docs/authoring/README.md'), 'utf8')).replace(/\r?\n/g, ' ');
  assert.deepEqual(stated(authoring, /not one of the (\d+) presets/, 'docs/authoring/README.md'), [presets.length]);
});

test('issue163 undo, redo and every edit answer with the revision and the hash that the next edit starts from', { timeout: 120000 }, async () => {
  for (const profile of ['full', 'compact']) {
    const client = new Client({ name: 'history-state-test', version: '1.0.0' });
    const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', profile], stderr: 'pipe', env: coreEnvironment });
    const call = async (name, args = {}) => {
      const result = await client.callTool({ name, arguments: args });
      assert.ok(!result.isError, `${profile} ${name}: ${JSON.stringify(result.content)}`);
      return JSON.parse(result.content[0].text);
    };
    try {
      await client.connect(transport);
      const { deck_id } = await call('create_presentation', { title: 'Synthetic history' });
      const state = async () => { const { revision, hash } = await call('get_document', { deck_id }); return { deck_id, revision, hash }; };
      const start = await state();
      const element = { type: 'text', id: 'note', x: 64, y: 64, width: 400, height: 60, text: 'First', font_size: 20, color: '000000', bold: false };
      const added = await call('apply_operations', { deck_id, expected_revision: start.revision, expected_hash: start.hash, operations: [{ op: 'add_elements', slide_id: 'slide-1', elements: [element] }] });
      assert.equal(added.hash, (await state()).hash);
      const undone = await call('undo', { deck_id });
      assert.deepEqual(undone, { ...await state(), can_undo: false, can_redo: true }, profile);
      assert.equal(undone.hash, start.hash);
      const redone = await call('redo', { deck_id });
      assert.deepEqual(redone, { ...await state(), can_undo: true, can_redo: false }, profile);
      assert.equal(redone.hash, added.hash);
      // The answer is enough to go on: a guarded edit takes its revision and hash. An edit of an older tool names the hash as well.
      await call('apply_operations', { deck_id, expected_revision: redone.revision, expected_hash: redone.hash, operations: [{ op: 'set_text_style', slide_id: 'slide-1', ids: ['note'], style: { bold: true } }] });
      const edited = await call('update_text', { deck_id, slide_id: 'slide-1', element_id: 'note', text: 'Second' });
      assert.equal(edited.hash, (await state()).hash, profile);
    } finally { await client.close(); }
  }
});

test('issue163 half of a surrogate pair is refused with the place of the text that has it', { timeout: 120000 }, async () => {
  const client = new Client({ name: 'surrogate-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  const call = (name, args) => client.callTool({ name, arguments: args });
  try {
    await client.connect(transport);
    const { deck_id } = JSON.parse((await call('create_presentation', { title: 'Synthetic text' })).content[0].text);
    const { hash } = JSON.parse((await call('get_document', { deck_id })).content[0].text);
    const element = (id, text) => ({ type: 'text', id, x: 64, y: 64, width: 400, height: 60, text, font_size: 20, color: '000000', bold: false });
    const add = elements => call('apply_operations', { deck_id, expected_revision: 0, expected_hash: hash, operations: [{ op: 'add_elements', slide_id: 'slide-1', elements }] });
    for (const [half, code] of [['\ud83d', 'U+D83D'], ['\ude00', 'U+DE00']]) {
      const refused = await add([element('whole', '\u{1f600}'), element('half', `cut ${half}`)]);
      assert.equal(refused.isError, true);
      const message = refused.content[0].text;
      assert.ok(message.includes('operations[0].elements[1].text') && message.includes(code) && message.includes('send the whole character'), message);
    }
    // A whole pair is text like any other.
    assert.ok(!(await add([element('whole', '\u{1f600}')])).isError);
  } finally { await client.close(); }
});

test('issue158 a chart label is one line: the published schema of a chart part says it, and guided validation lists each label once with its path', { timeout: 120000 }, async () => {
  const chart = { kind: 'chart', categories: ['Q1', 'Q2\n2026', 'Q3'], series: [{ name: 'Sales\nplan', values: [1, 2, 3] }], y_axis: 'Units\nsold' };
  await feedbackMcpFixture(async ({ registrations }) => {
    const published = z.toJSONSchema(registrations.get('create_part').config.inputSchema, { io: 'input' });
    const open = schema => resolveSchemaRef(published, schema);
    const data = open(published.properties.spec.properties.data);
    const fields = (data.anyOf ?? data.oneOf).map(open).find(branch => branch.properties?.kind?.const === 'chart').properties;
    const series = open(open(fields.series).items).properties;
    for (const schema of [open(fields.categories).items, series.name, fields.x_axis, fields.y_axis]) assert.equal(open(schema).pattern, '^[^\\r\\n]*$', JSON.stringify(schema));
    // An element is not held to it by the schema: a chart of an opened presentation may have such a label and must survive get_document and apply_transaction.
    const element = { type: 'chart', id: 'chart', x: 64, y: 64, width: 600, height: 300, kind: 'column', categories: chart.categories, series: [{ ...chart.series[0], color: '1F4E8C' }] };
    const operations = [{ op: 'add_elements', slide_id: 'slide-1', elements: [element] }];
    assert.equal(registrations.get('apply_operations').config.inputSchema.safeParse({ deck_id: randomUUID(), expected_revision: 0, expected_hash: '0'.repeat(64), operations }).success, true);
  });
  const client = new Client({ name: 'chart-label-test', version: '1.0.0' });
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', 'full'], stderr: 'pipe', env: coreEnvironment });
  try {
    await client.connect(transport);
    const input = issue94Input();
    input.slides[0].part.data.panels[1].items.pop();
    input.slides[1].part = { version: 1, preset: 'vertical-bar-graph/balanced', title: '売上', data: chart };
    input.slides[1].support[0].body_paths = ['/data/categories/0'];
    const checked = await client.callTool({ name: 'validate_guided_presentation', arguments: { input } });
    assert.ok(!checked.isError, JSON.stringify(checked.content));
    const review = JSON.parse(checked.content[0].text);
    assert.equal(review.ready, false);
    assert.deepEqual(review.diagnostics.map(diagnostic => [diagnostic.slide_id, diagnostic.path, diagnostic.message]), [
      ['r2', '/data/categories/1', 'Chart category must be one line'],
      ['r2', '/data/series/0/name', 'Chart series name must be one line'],
      ['r2', '/data/y_axis', 'y_axis must be one line'],
    ], JSON.stringify(review));
    // The core refuses the first one by itself, with the same path, for a caller that does not come through this schema.
    const raw = await requestCore({ op: 'validate_guided_presentation', input });
    assert.deepEqual(raw.diagnostics.map(diagnostic => [diagnostic.slide_id, diagnostic.path]), [['r2', '/data/categories/1']], JSON.stringify(raw.diagnostics));
  } finally { await client.close(); }
});
