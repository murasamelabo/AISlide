import test from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
import sharp from 'sharp';
import { AislideClient, DocumentSession, contrastRatio, defaultThemeColors, encodeCoreRequest, encodeSizedCoreRequest, slideDesign } from '../packages/client/index.mjs';
import { requestCore } from './core-client.mjs';
import { addObject } from './testing/edits.mjs';
import { guidedExamples } from './guided-demo.mjs';
import { fixtureEnvironment, startProviderFixture } from './testing/provider-fixture.mjs';

function recipeSdkFixture() {
  const document = { version: 1, id: 'recipe-sdk', revision: 2, hash: 'a'.repeat(64), sources: [], bindings: [], deck: {
    version: 1, title: 'Synthetic recipe', width: 1280, height: 720,
    slides: [{ id: 'slide-1', title: 'Blank target', background: 'FFFFFF', elements: [], notes: '' }],
  } };
  const selection = { id: 'recipe-root', variant: 'diagram-table', input: { version: 1, title: 'Synthetic layers', source_caption: 'Synthetic source',
    takeaway: 'Each layer has one role.', notes: 'Synthetic notes\nPreserve this line.', data: { kind: 'layer_role_map', layer_heading: 'Layer', role_heading: 'Role', layers: [
      { id: 'platform', label: 'Platform', role: 'Shared services' }, { id: 'application', label: 'Application', role: 'User workflows' },
    ] } } };
  const changed = { ...document, revision: 3, hash: 'b'.repeat(64), deck: { ...document.deck, slides: [{ ...document.deck.slides[0],
    title: selection.input.title, notes: selection.input.notes, elements: [{ type: 'text', id: 'recipe-root-title', x: 64, y: 32, width: 1152, height: 56,
      text: selection.input.title, font_size: 32, color: '@dk1', bold: true }],
  }] } };
  const receipt = { document_id: document.id, after_hash: changed.hash, inverse: [{ op: 'replace', path: '/deck', value: document.deck }] };
  const preview = { recipe_id: 'layer-role-map', variant: selection.variant, base_revision: document.revision, base_hash: document.hash, candidate_hash: changed.hash,
    layout_checked: true, semantic_truth_verified: false, office_visual_parity_verified: false, preview: { revision: changed.revision, hash: changed.hash,
      requested_max_dimension: 1280, actual_max_dimension: 1280, quality_reduced: false,
      pages: [{ page_index: 0, slide_id: 'slide-1', image_index: 0, x: 0, y: 0, width: 1280, height: 720 }],
      images: [{ base64: 'c3ludGhldGlj', mime_type: 'image/png', width: 1280, height: 720, byte_length: 9, sha256: 'c'.repeat(64) }],
      warnings: [], office_visual_parity: false,
    } };
  return { document, selection, changed, receipt, preview };
}

test('a slide is drawn with the layout that it names or the first one, and with the theme of its master or of the design', () => {
  const theme = (name) => ({ name, colors: defaultThemeColors, fonts: {} });
  const plain = { id: 'plain', background: '@lt1' };
  const own = { id: 'own', background: '@dk1', theme: theme('Own') };
  const first = { id: 'first', master_id: 'plain', background: 'AABBCC' };
  const second = { id: 'second', master_id: 'own', background: null };
  const design = { theme: theme('Deck'), masters: [plain, own], layouts: [first, second] };
  const slide = { background: 'FFFFFF', inherit_background: true };
  const onFirst = { layout: first, master: plain, theme: design.theme, background: 'AABBCC' };
  assert.deepEqual(slideDesign(design, { ...slide, layout_id: 'second' }), { layout: second, master: own, theme: own.theme, background: '@dk1' });
  for (const layout_id of ['first', null, undefined, 'unknown']) assert.deepEqual(slideDesign(design, { ...slide, layout_id }), onFirst, String(layout_id));
  assert.equal(slideDesign(design, { background: 'FFFFFF', layout_id: 'second' }).background, 'FFFFFF', 'a slide with a background of its own');
  assert.equal(slideDesign({ ...design, masters: [plain, { ...own, theme: null }] }, { ...slide, layout_id: 'second' }).theme, design.theme);
  assert.deepEqual(slideDesign(design, undefined), { ...onFirst, background: undefined });
  for (const none of [null, undefined]) assert.deepEqual(slideDesign(none, slide), { layout: undefined, master: undefined, theme: undefined, background: 'FFFFFF' });
  const empty = { theme: design.theme, masters: [], layouts: [] };
  assert.deepEqual(slideDesign(empty, slide), { layout: undefined, master: undefined, theme: design.theme, background: 'FFFFFF' });
});

test('the default colors and the contrast of the SDK are those of the core', async () => {
  const { theme } = await requestCore({ op: 'design_defaults' });
  assert.deepEqual(theme.colors, defaultThemeColors);
  assert.equal(contrastRatio('000000', 'FFFFFF'), 21);
  assert.equal(contrastRatio('767676', 'FFFFFF').toFixed(2), '4.54');
  assert.equal(contrastRatio('FFFFFF', '767676'), contrastRatio('767676', 'FFFFFF'));
});

test('recipe SDK catalog forwards request options and preserves quality flags', async () => {
  const catalog = { version: 1, visual_quality_verified: false, recipes: [{ id: 'layer-role-map', use_when: 'Explain layer responsibilities.',
    avoid_when: 'Show measured performance.', required: ['layers'], limits: { min_items: 2, max_items: 5 },
    variants: [{ id: 'diagram-table', reason: 'Show the ordered layers.', fallback: 'annotated-layers', pattern: 'split/1-1', part: 'layer/balanced' }],
  }] };
  const calls = [];
  const client = new AislideClient(async (request, options) => { calls.push({ request, options }); return catalog; }, { capacityProfile: 'standard' });
  const options = { signal: new AbortController().signal, capacityProfile: 'legacy' };
  assert.equal(await client.recipeCatalog(options), catalog);
  assert.deepEqual(calls, [{ request: { op: 'recipe_catalog', capacity_profile: 'legacy' }, options }]);
  assert.equal(calls[0].options, options);
  assert.equal(catalog.visual_quality_verified, false);
});

test('recipe SDK recommendations forward all intent fields and missing inputs', async () => {
  const recommendations = { candidates: [{ recipe_id: 'source-reading', variant: 'visual-left', reason: 'Pair source and reading.', missing_inputs: ['image'], fallback: 'split-content' }] };
  const calls = [];
  const client = new AislideClient(async (request, options) => { calls.push({ request: structuredClone(request), options }); return recommendations; });
  const options = { signal: new AbortController().signal };
  const intents = [{ relationship: 'layers', item_count: 5 }, { relationship: 'evidence_reading', item_count: 2, has_source_image: false },
    { relationship: 'activity_outcome', item_count: 3, has_source_image: true, has_measurement_conditions: true },
    { relationship: 'evidence_reading', item_count: 2, reader_goal: 'trace_flow', source_dimensions: { width: 825, height: 290 }, needs_exact_positions: false },
    { relationship: 'layers', actual_relationship: 'entity_instance', item_count: 2 }];
  for (const intent of intents) assert.equal(await client.recommendRecipes(intent, options), recommendations);
  assert.deepEqual(calls.map(call => call.request), intents.map(intent => ({ op: 'recommend_recipes', intent })));
  assert.ok(calls.every(call => call.options === options));
  assert.deepEqual(recommendations.candidates[0].missing_inputs, ['image']);
});

test('recipe SDK component styles forwards shared profile without mutating the deck', async () => {
  const { document } = recipeSdkFixture();
  const before = structuredClone(document.deck);
  const result = { version: 1, profile: 'technical_briefing', roles: { title: { font_size: 40 } }, office_visual_parity: false };
  const calls = [];
  const client = new AislideClient(async (request, options) => { calls.push({ request, options }); return result; });
  const options = { signal: new AbortController().signal };
  assert.equal(await client.componentStyles(document.deck, 'technical_briefing', options), result);
  assert.deepEqual(calls, [{ request: { op: 'component_styles', deck: before, profile: 'technical_briefing' }, options }]);
  assert.deepEqual(document.deck, before);
});

test('recipe SDK preview forwards selections without changing revision history or warnings', async () => {
  const { document, selection, changed, receipt, preview } = recipeSdkFixture();
  const warning = { code: 'EFFECT_APPROXIMATION', page_index: 0, element_id: 'synthetic', message: 'Synthetic retained warning' };
  const calls = [];
  const signal = new AbortController().signal;
  const session = new DocumentSession(async (request, options) => {
    calls.push({ request: structuredClone(request), signal: options?.signal });
    return request.op === 'apply_operations' ? { document: { ...document, revision: changed.revision, hash: changed.hash }, receipt, render_warnings: [warning] }
      : { ...preview, render_warnings: [] };
  }, document, { capacityProfile: 'standard' });
  await session.applyOperations([], { signal });
  const before = session.recoveryEnvelope;
  const warnings = session.renderWarnings;
  const selections = [selection,
    { ...selection, variant: 'visual-left', input: { ...selection.input, data: { kind: 'source_reading',
      image: { base64: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII=', mime_type: 'image/png', alt: 'Synthetic source image' },
      readings: [{ label: 'Observation', detail: 'Visible evidence' }, { label: 'Reading', detail: 'Proposed interpretation' }],
    } } },
    { ...selection, variant: 'shift-rows', input: { ...selection.input, data: { kind: 'activity_outcome', from_label: 'Activity', to_label: 'Outcome',
      changes: [{ activity: 'Review', outcome: 'Clear decision', definition: 'Record the decision.' }, { activity: 'Test', outcome: 'Known result', definition: 'Record the result.' }],
      measurement_conditions: 'Synthetic conditions\nUse the same period.',
    } } },
  ];
  for (const [index, input] of selections.entries()) {
    const supplied = structuredClone(input);
    const reserved = { ...input, op: 'wrong', document: {}, slide_id: 'wrong' };
    const options = index === 0 ? { signal } : { signal, maxDimension: index === 1 ? 160 : 1600 };
    const result = await session.previewRecipe('slide-1', reserved, options);
    assert.deepEqual(result, { ...preview, render_warnings: [] });
    assert.deepEqual(calls[index + 1], { request: { ...input, op: 'preview_recipe', document: before.document, slide_id: 'slide-1', capacity_profile: 'standard',
      ...(index === 0 ? {} : { max_dimension: options.maxDimension }),
    }, signal });
    assert.deepEqual(input, supplied);
    assert.deepEqual(session.recoveryEnvelope, before);
    assert.deepEqual(session.renderWarnings, warnings);
    assert.equal(session.busy, false);
  }
  assert.equal(Object.hasOwn(calls[1].request, 'max_dimension'), false);
});

test('recipe SDK apply forwards exact anchors through one transaction and Undo', async () => {
  const { document, selection, changed, receipt, preview } = recipeSdkFixture();
  const calls = [];
  const signal = new AbortController().signal;
  const warning = { code: 'EFFECT_APPROXIMATION', page_index: 0, element_id: 'recipe-root-title', message: 'Synthetic apply warning' };
  const session = new DocumentSession(async (request, options) => {
    calls.push({ request: structuredClone(request), signal: options?.signal });
    if (request.op === 'undo_transaction') {
      assert.deepEqual(request.receipt, receipt);
      return { document: { ...document, revision: 4 }, receipt: { ...receipt, after_hash: document.hash } };
    }
    assert.equal(request.op, 'apply_recipe');
    return { document: changed, receipt, render_warnings: [warning] };
  }, document, { capacityProfile: 'standard' });
  const input = { ...selection, op: 'wrong', document: {}, slide_id: 'wrong', expected_revision: 99, expected_hash: 'wrong', candidate_hash: 'wrong' };
  const supplied = structuredClone(input);
  assert.deepEqual(await session.applyRecipe('slide-1', input, { expectedRevision: preview.base_revision, expectedHash: preview.base_hash, candidateHash: preview.candidate_hash, signal }), changed);
  assert.deepEqual(calls, [{ request: { ...selection, op: 'apply_recipe', document, expected_revision: preview.base_revision, expected_hash: preview.base_hash,
    candidate_hash: preview.candidate_hash, slide_id: 'slide-1', capacity_profile: 'standard' }, signal }]);
  assert.deepEqual(input, supplied);
  assert.equal(session.canUndo, true);
  assert.equal(session.canRedo, false);
  assert.equal(session.recoveryEnvelope.past.length, 1);
  assert.deepEqual(session.renderWarnings, { revision: changed.revision, hash: changed.hash, status: 'complete', warnings: [warning] });
  await session.undo({ signal });
  assert.equal(calls.length, 2);
  assert.equal(calls[1].request.op, 'undo_transaction');
  assert.equal(calls[1].signal, signal);
  assert.equal(session.document.hash, document.hash);
  assert.deepEqual(session.document.deck, document.deck);
  assert.equal(session.canUndo, false);
  assert.equal(session.canRedo, true);
});

test('recipe SDK apply requires every preview anchor without filling omitted values', async () => {
  const { document, selection, changed, receipt, preview } = recipeSdkFixture();
  let calls = 0;
  const session = new DocumentSession(async () => { calls += 1; return { document: changed, receipt }; }, document);
  const before = session.recoveryEnvelope;
  const anchors = { expectedRevision: preview.base_revision, expectedHash: preview.base_hash, candidateHash: preview.candidate_hash };
  const invalid = [{ candidateHash: preview.candidate_hash }, {}, undefined];
  for (const field of ['expectedRevision', 'expectedHash', 'candidateHash']) {
    const missing = { ...anchors }; delete missing[field]; invalid.push(missing);
  }
  invalid.push({ ...anchors, expectedRevision: -1 }, { ...anchors, expectedRevision: 0.5 }, { ...anchors, expectedHash: 'short' }, { ...anchors, candidateHash: 'short' });
  for (const options of invalid) await assert.rejects(() => session.applyRecipe('slide-1', selection, options), /preview.*anchor|base.*candidate/i);
  assert.equal(calls, 0);
  assert.deepEqual(session.recoveryEnvelope, before);
  assert.equal(session.canUndo, false);
});

test('recipe SDK rejected base candidate or input retains the document', async () => {
  const { document, selection, preview } = recipeSdkFixture();
  for (const mode of ['revision', 'hash', 'candidate', 'input']) {
    const calls = [];
    const session = new DocumentSession(async request => {
      calls.push(request);
      if (request.expected_hash !== preview.base_hash) throw new Error('Hash conflict');
      if (request.candidate_hash !== preview.candidate_hash) throw new Error('Candidate conflict');
      assert.notDeepEqual(request.input, selection.input);
      throw new Error('Input mismatch');
    }, document);
    const before = session.recoveryEnvelope;
    const input = mode === 'input' ? { ...selection, input: { ...selection.input, title: 'Changed input' } } : selection;
    await assert.rejects(() => session.applyRecipe('slide-1', input, { expectedRevision: mode === 'revision' ? 99 : preview.base_revision,
      expectedHash: mode === 'hash' ? 'd'.repeat(64) : preview.base_hash, candidateHash: mode === 'candidate' ? 'e'.repeat(64) : preview.candidate_hash,
    }), /conflict|mismatch/i);
    assert.equal(calls.length, mode === 'revision' ? 0 : 1);
    assert.deepEqual(session.recoveryEnvelope, before);
    assert.equal(session.canUndo, false);
    assert.equal(session.busy, false);
  }
});

test('recipe SDK early cancellation makes no transport calls or history changes', async () => {
  const { document, selection, preview } = recipeSdkFixture();
  const controller = new AbortController(); controller.abort();
  let calls = 0;
  const transport = async () => { calls += 1; throw new Error('Must not call transport'); };
  const client = new AislideClient(transport);
  const session = new DocumentSession(transport, document);
  const before = session.recoveryEnvelope;
  const options = { expectedRevision: preview.base_revision, expectedHash: preview.base_hash, candidateHash: preview.candidate_hash, signal: controller.signal };
  for (const invoke of [() => client.recipeCatalog({ signal: controller.signal }), () => client.recommendRecipes({ relationship: 'layers', item_count: 2 }, { signal: controller.signal }),
    () => session.previewRecipe('slide-1', selection, { signal: controller.signal }), () => session.applyRecipe('slide-1', selection, options),
  ]) await assert.rejects(invoke, { name: 'AbortError' });
  assert.equal(calls, 0);
  assert.deepEqual(session.recoveryEnvelope, before);
  assert.equal(session.canUndo, false);
  assert.equal(session.canRedo, false);
  assert.equal(session.renderWarnings, null);
  assert.equal(session.busy, false);
});

test('recipe SDK late cancellation discards successful replies without committing', async () => {
  const { document, selection, changed, receipt, preview } = recipeSdkFixture();
  for (const method of ['recipeCatalog', 'recommendRecipes', 'previewRecipe', 'applyRecipe']) {
    const controller = new AbortController();
    let calls = 0;
    let release;
    const transport = (_request, options) => { calls += 1; assert.equal(options.signal, controller.signal); return new Promise(resolve => { release = resolve; }); };
    const client = new AislideClient(transport);
    const session = new DocumentSession(transport, document);
    const before = session.recoveryEnvelope;
    const options = { expectedRevision: preview.base_revision, expectedHash: preview.base_hash, candidateHash: preview.candidate_hash, signal: controller.signal };
    const pending = method === 'recipeCatalog' ? client.recipeCatalog({ signal: controller.signal })
      : method === 'recommendRecipes' ? client.recommendRecipes({ relationship: 'layers', item_count: 2 }, { signal: controller.signal })
        : method === 'previewRecipe' ? session.previewRecipe('slide-1', selection, { signal: controller.signal }) : session.applyRecipe('slide-1', selection, options);
    controller.abort();
    release(method === 'applyRecipe' ? { document: changed, receipt, render_warnings: [] } : preview);
    await assert.rejects(pending, { name: 'AbortError' });
    assert.equal(calls, 1);
    assert.deepEqual(session.recoveryEnvelope, before);
    assert.equal(session.canUndo, false);
    assert.equal(session.canRedo, false);
    assert.equal(session.renderWarnings, null);
    assert.equal(session.busy, false);
  }
});

test('recipe SDK preview and apply share the existing busy guard', async () => {
  const { document, selection, changed, receipt, preview } = recipeSdkFixture();
  for (const method of ['previewRecipe', 'applyRecipe']) {
    let release;
    let calls = 0;
    const session = new DocumentSession(() => { calls += 1; return new Promise(resolve => { release = resolve; }); }, document);
    const options = { expectedRevision: preview.base_revision, expectedHash: preview.base_hash, candidateHash: preview.candidate_hash };
    const pending = method === 'previewRecipe' ? session.previewRecipe('slide-1', selection) : session.applyRecipe('slide-1', selection, options);
    assert.equal(session.busy, true);
    try {
      await assert.rejects(() => session.previewRecipe('slide-1', selection), /busy/i);
      await assert.rejects(() => session.applyRecipe('slide-1', selection, options), /busy/i);
      assert.equal(calls, 1);
      assert.deepEqual(session.document, document);
      assert.equal(session.canUndo, false);
    } finally { release(method === 'applyRecipe' ? { document: changed, receipt } : preview); await pending; }
    assert.equal(session.busy, false);
  }
});

test('recipe SDK declarations require typed inputs anchors and unverified quality flags', async () => {
  const ts = (await import('typescript')).default;
  const { fileURLToPath } = await import('node:url');
  const filename = fileURLToPath(new URL('../packages/client/recipe-sdk-types.mts', import.meta.url)).replaceAll('\\', '/');
  const { selection } = recipeSdkFixture();
  const preamble = `
    import type { AislideClient, DocumentSession, AislideDocument, RequestOptions, RecipeRelationship, RecipeIntent, RecipeInput, RecipeSelection,
      RecipeRecommendation, RecipeCatalogEntry, RecipeCatalog, RecipePreview, RecipePreviewOptions, RecipeApplyOptions, PresentationPreview } from './index.mjs';
    declare const client: AislideClient;
    declare const session: DocumentSession;
    declare const preview: RecipePreview;
    declare const catalog: RecipeCatalog;
    const layers: RecipeInput = ${JSON.stringify(selection.input)};
    const reading: RecipeInput = { ...layers, data: { kind: 'source_reading', image: { base64: 'bytes', mime_type: 'image/jpeg', alt: 'Source' },
      readings: [{ label: 'Observation', detail: 'Evidence' }, { label: 'Reading', detail: 'Interpretation' }] } };
    const outcome: RecipeInput = { ...layers, data: { kind: 'activity_outcome', from_label: 'Activity', to_label: 'Outcome',
      changes: [{ activity: 'Review', outcome: 'Decision', definition: 'Record the decision.' }, { activity: 'Test', outcome: 'Result', definition: 'Record the result.' }], measurement_conditions: 'Same period' } };
    const selection: RecipeSelection = { id: 'recipe-root', input: layers, variant: 'diagram' };
    const intent: RecipeIntent = { relationship: 'layers', item_count: 2, has_source_image: false, has_measurement_conditions: true };
    const requestOptions: RequestOptions = { signal: new AbortController().signal };
    const previewOptions: RecipePreviewOptions = { ...requestOptions, maxDimension: 1600 };
    const applyOptions: RequestOptions & RecipeApplyOptions = { ...requestOptions, expectedRevision: 2, expectedHash: 'base', candidateHash: 'candidate' };
    const catalogResult: Promise<RecipeCatalog> = client.recipeCatalog(requestOptions);
    const recommendationResult: Promise<{ candidates: RecipeRecommendation[] }> = client.recommendRecipes(intent, requestOptions);
    const previewResult: Promise<RecipePreview> = session.previewRecipe('slide-1', selection, previewOptions);
    const applyResult: Promise<AislideDocument> = session.applyRecipe('slide-1', selection, applyOptions);
    const presentation: PresentationPreview = preview.preview;
    const flags: [1, false, true, false, false, false] = [catalog.version, catalog.visual_quality_verified, preview.layout_checked,
      preview.semantic_truth_verified, preview.office_visual_parity_verified, presentation.office_visual_parity];
    const entry: RecipeCatalogEntry = { id: 'layer-role-map', use_when: 'Layers', avoid_when: 'Measurements', required: ['layers'], limits: { items: { min: 2, max: 5 } },
      variants: [{ id: 'diagram', reason: 'Ordered layers', fallback: 'table', pattern: 'stacked', part: 'diagram/custom' }, { id: 'table', reason: 'Read roles', fallback: 'diagram' }] };
    const recommendation: RecipeRecommendation = { recipe_id: entry.id, variant: 'diagram', reason: 'Ordered layers', missing_inputs: ['layers'], fallback: 'table' };
    void [reading, outcome, catalogResult, recommendationResult, previewResult, applyResult, flags, recommendation];
  `;
  const check = sourceText => {
    const compilerOptions = { noEmit: true, strict: true, skipLibCheck: false, target: ts.ScriptTarget.ES2023, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler };
    const host = ts.createCompilerHost(compilerOptions);
    const getSourceFile = host.getSourceFile.bind(host);
    host.getSourceFile = (path, languageVersion, onError, shouldCreateNewSourceFile) => path === filename
      ? ts.createSourceFile(filename, sourceText, languageVersion, true)
      : getSourceFile(path, languageVersion, onError, shouldCreateNewSourceFile);
    return ts.getPreEmitDiagnostics(ts.createProgram([filename], compilerOptions, host));
  };
  assert.deepEqual(check(preamble).map(diagnostic => ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n')), []);
  const invalid = [
    "const invalidRelationship: RecipeRelationship = 'hierarchy';",
    "const invalidIntent: RecipeIntent = { relationship: 'layers', item_count: '2' };",
    "const invalidVersion: RecipeInput = { ...layers, version: 2 };",
    "const invalidNotes: RecipeInput = { ...layers, notes: null };",
    "const invalidKind: RecipeInput['data'] = { kind: 'unknown' };",
    "const invalidLayer: RecipeInput['data'] = { kind: 'layer_role_map', layer_heading: 'Layer', role_heading: 'Role', layers: [{ id: 'a', label: 'A' }] };",
    "const invalidImage: RecipeInput['data'] = { kind: 'source_reading', image: { base64: 'bytes', mime_type: 'image/svg+xml', alt: 'Source' }, readings: [] };",
    "const missingAlt: RecipeInput['data'] = { kind: 'source_reading', image: { base64: 'bytes', mime_type: 'image/png' }, readings: [] };",
    "const assetHandle: RecipeInput['data'] = { kind: 'source_reading', image: { asset_id: 'handle', alt: 'Source' }, readings: [] };",
    "const missingConditions: RecipeInput['data'] = { kind: 'activity_outcome', from_label: 'Activity', to_label: 'Outcome', changes: [] };",
    "const missingDefinition: RecipeInput['data'] = { kind: 'activity_outcome', from_label: 'Activity', to_label: 'Outcome', changes: [{ activity: 'A', outcome: 'B' }], measurement_conditions: 'Same period' };",
    "const invalidCatalogFlag: RecipeCatalog['visual_quality_verified'] = true;",
    "const invalidLayoutFlag: RecipePreview['layout_checked'] = false;",
    "const invalidTruth: RecipePreview['semantic_truth_verified'] = true;",
    "const invalidParity: RecipePreview['office_visual_parity_verified'] = true;",
    "const invalidPresentationFlag: RecipePreview['preview']['office_visual_parity'] = true;",
    "const invalidMissingInputs: RecipeRecommendation = { ...recommendation, missing_inputs: [1] };",
    "const invalidPattern: RecipeCatalogEntry['variants'][number] = { id: 'diagram', reason: 'Layers', fallback: 'table', pattern: 42 };",
    "const invalidPart: RecipeCatalogEntry['variants'][number] = { id: 'diagram', reason: 'Layers', fallback: 'table', part: 42 };",
    "const invalidDimension: RecipePreviewOptions = { maxDimension: '1280' };",
    "const invalidSignal: RecipePreviewOptions = { signal: 'cancel' };",
    "session.applyRecipe('slide-1', selection);",
    "session.applyRecipe('slide-1', selection, { expectedHash: 'base', candidateHash: 'candidate' });",
    "session.applyRecipe('slide-1', selection, { expectedRevision: 2, candidateHash: 'candidate' });",
    "session.applyRecipe('slide-1', selection, { expectedRevision: 2, expectedHash: 'base' });",
    "session.applyRecipe('slide-1', selection, { ...applyOptions, candidateHash: 42 });",
  ];
  const diagnostics = check(preamble + invalid.join('\n'));
  let start = preamble.length;
  for (const body of invalid) {
    const end = start + body.length;
    assert.ok(diagnostics.some(diagnostic => diagnostic.file?.fileName === filename && diagnostic.start >= start && diagnostic.start < end), body);
    start = end + 1;
  }
});

test('recipe SDK source files retain exactly one UTF-8 BOM', async () => {
  for (const path of ['../packages/client/index.mjs', '../packages/client/index.d.mts', '../packages/client/types.ts', './client.test.mjs']) {
    const bytes = await readFile(new URL(path, import.meta.url));
    assert.doesNotThrow(() => new TextDecoder('utf-8', { fatal: true }).decode(bytes), path);
    assert.equal(bytes.subarray(0, 3).toString('hex'), 'efbbbf', path);
    assert.notEqual(bytes.subarray(3, 6).toString('hex'), 'efbbbf', path);
  }
});

test('issue22 SDK detaches managed metadata through one guarded mutation and Undo', async () => {
  const original = { id: 'detach-sdk', revision: 0, hash: 'a'.repeat(64), parts: [{ slide_id: 'slide-1', element_id: 'managed', stale: true }], deck: { slides: [] } };
  const calls = [];
  const signal = new AbortController().signal;
  const session = new DocumentSession(async (request, options) => {
    calls.push({ request: structuredClone(request), signal: options?.signal });
    if (request.op === 'undo_transaction') return { document: { ...original, revision: 2 }, receipt: { inverse: [] } };
    assert.equal(request.op, 'detach_part');
    return { document: { ...original, parts: [], revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] } };
  }, original);
  for (const options of [{ expectedRevision: 9 }, { expectedHash: 'c'.repeat(64) }]) {
    await assert.rejects(() => session.detachPart('slide-1', { id: 'managed' }, options), /conflict/i);
  }
  assert.equal(calls.length, 0);
  await session.detachPart('slide-1', { id: 'managed' }, { signal, expectedRevision: 0, expectedHash: original.hash });
  assert.equal(calls.length, 1);
  assert.deepEqual(calls[0].request, { op: 'detach_part', document: original, expected_revision: 0, slide_id: 'slide-1', id: 'managed' });
  assert.equal(calls[0].signal, signal);
  assert.equal(session.canUndo, true);
  assert.deepEqual(session.document.deck, original.deck);
  await session.undo();
  assert.equal(session.document.hash, original.hash);
  assert.deepEqual(session.document.parts, original.parts);
  assert.equal(session.canUndo, false);
  assert.equal(session.canRedo, true);
});

test('issue22 SDK native detach preserves manual edits through duplicate and Undo', async () => {
  const { unzipSync, zipSync } = await import('fflate');
  const client = new AislideClient(requestCore);
  const created = await client.createPresentation('detach-live', 'Synthetic detach');
  const title = 'Synthetic detach schedule';
  const spec = { version: 1, preset: 'gantt-chart/balanced', title, data: { kind: 'timeline', periods: ['First', 'Next'], tasks: [{ label: 'Synthetic task', start: 0, end: 2, progress: 0.5 }] } };
  await created.addPart('slide-1', { id: 'managed', spec });
  const exported = await created.exportPresentation();
  const entries = unzipSync(Buffer.from(exported.base64, 'base64'));
  const xml = new TextDecoder().decode(entries['ppt/slides/slide1.xml']);
  assert.ok(xml.includes(title));
  entries['ppt/slides/slide1.xml'] = new TextEncoder().encode(xml.replace(title, 'Manually changed schedule'));
  const source = Buffer.from(zipSync(entries)).toString('base64');
  const { session } = await client.openPresentation('detach-live-native', source);
  assert.equal(session.document.parts[0].stale, true);
  await assert.rejects(() => session.editSlides([{ op: 'duplicate', slide_id: 'slide-1', id: 'copy' }]), /detach_part/);
  const before = session.document;
  await session.detachPart('slide-1', { id: 'managed' }, { expectedRevision: 0, expectedHash: before.hash });
  assert.deepEqual(session.document.deck, before.deck);
  assert.deepEqual(session.document.origin, before.origin);
  assert.equal(session.document.parts?.length ?? 0, 0);
  await session.editSlides([{ op: 'duplicate', slide_id: 'slide-1', id: 'copy' }]);
  const saved = await session.exportPresentation();
  const reopened = await client.openPresentation('detached-copy-live', saved.base64);
  assert.equal(reopened.session.document.deck.slides.length, 2);
  assert.equal(reopened.session.document.parts?.length ?? 0, 0);
  for (const slide of reopened.session.document.deck.slides) assert.ok(JSON.stringify(slide.elements).includes('Manually changed schedule'));
  await session.undo();
  await session.undo();
  assert.equal(session.document.hash, before.hash);
  assert.equal((await session.exportPresentation()).base64, source);
});

test('issue16 SDK binds effect warnings to accepted revisions without persisting them', async () => {
  const original = { id: 'effects', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const warning = { code: 'EFFECT_APPROXIMATION', page_index: 0, element_id: 'soft-0', message: 'Synthetic budget warning' };
  let result = { document: { ...original, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, render_warnings: [warning] };
  const session = new DocumentSession(async () => { if (result instanceof Error) throw result; return result; }, original);
  const operations = [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }];
  assert.equal(session.renderWarnings, null);
  await session.applyOperations(operations);
  const snapshot = { revision: 1, hash: result.document.hash, status: 'complete', warnings: [warning] };
  assert.deepEqual(session.renderWarnings, snapshot);
  session.renderWarnings.warnings[0].message = 'Must not leak';
  assert.deepEqual(session.renderWarnings, snapshot);
  assert.equal(session.document.render_warnings, undefined);
  result = new Error('Rejected edit');
  await assert.rejects(session.applyOperations(operations), /Rejected edit/);
  assert.deepEqual(session.renderWarnings, snapshot);
  result = { document: { ...original, revision: 2 }, receipt: { inverse: [] } };
  await session.undo();
  assert.equal(session.renderWarnings, null);
  result = { document: { ...original, revision: 3 }, receipt: { inverse: [] }, render_warnings: 'invalid' };
  await session.applyOperations(operations);
  assert.equal(session.revision, 3);
  assert.equal(session.renderWarnings.status, 'unavailable');
  result = { document: { ...original, revision: 4 }, receipt: { inverse: [] } };
  await session.applyOperations(operations);
  assert.equal(session.renderWarnings, null);
});

test('issue36 SDK warning snapshots retain validated owner scopes', async () => {
  const original = { id: 'warning-scopes', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const warnings = ['layout:shared', 'slide'].map(scope => ({ code: 'FONT_FALLBACK', page_index: 0, element_id: 'same-id', scope, message: 'Synthetic fallback' }));
  let result = { document: { ...original, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, render_warnings: warnings };
  const session = new DocumentSession(async () => result, original);
  const operations = [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }];
  await session.applyOperations(operations);
  assert.deepEqual(session.renderWarnings.warnings, warnings);
  session.renderWarnings.warnings[0].scope = 'Must not leak';
  assert.deepEqual(session.renderWarnings.warnings, warnings);
  for (const scope of [7, 'x'.repeat(193)]) {
    result = { ...result, document: { ...result.document, revision: result.document.revision + 1 }, render_warnings: [{ ...warnings[0], scope }] };
    await session.applyOperations(operations);
    assert.equal(session.renderWarnings.status, 'unavailable');
  }
});

test('issue202 SDK keeps the first 256 warnings and counts the others', async () => {
  const original = { id: 'many-warnings', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const table = 'n'.repeat(80);
  const warnings = Array.from({ length: 300 }, (_, index) => ({ code: 'TEXT_OVERFLOW', page_index: 0, element_id: `${table}[${Math.floor(index / 8)},${index % 8}]`, scope: 'slide', message: `Synthetic overflow ${index}` }));
  let count, revision = 0;
  const session = new DocumentSession(async () => ({ document: { ...original, revision: ++revision }, receipt: { inverse: [] }, render_warnings: warnings.slice(0, count) }), original);
  for (const [length, status, omitted] of [[256, 'complete', undefined], [257, 'partial', 1], [300, 'partial', 44]]) {
    count = length;
    await session.replaceText({});
    assert.deepEqual(session.renderWarnings, { revision, hash: original.hash, status, warnings: warnings.slice(0, 256), ...(omitted ? { omitted } : {}) });
  }
});

test('SDK counts the IDs of a report in characters, as the core does', async () => {
  const original = { id: 'long-ids', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  let report, revision = 0;
  const session = new DocumentSession(async () => ({ document: { ...original, revision: ++revision }, receipt: { inverse: [] }, ...report }), original);
  const faces = count => '\u{1f600}'.repeat(count);
  const warning = element_id => ({ code: 'TEXT_OVERFLOW', page_index: 0, element_id, scope: 'slide', message: 'Synthetic overflow' });
  const removal = id => ({ slide_id: id, requested: [id], cascaded: [id] });
  const drop = id => ({ slide_id: id, part_id: id, element_id: id, kind: 'accessibility', reason: 'Synthetic reason' });
  for (const [id, status] of [['n'.repeat(80), 'complete'], [faces(41), 'complete'], [faces(80), 'complete'], ['n'.repeat(81), 'unavailable'], [faces(81), 'unavailable']]) {
    // One entry that is too long is no reason to lose the others, so a name that the core allows has to pass.
    report = { render_warnings: [warning('short'), warning(status === 'complete' ? `${id}[11,7]` : id + 'n'.repeat(16))], removed: [removal('short'), removal(id)], dropped_review: [drop('short'), drop(id)] };
    await session.applyOperations([{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }]);
    const { renderWarnings, removedElements, droppedReview } = session, kept = list => status === 'complete' ? list : [];
    assert.deepEqual([renderWarnings.status, removedElements.status, droppedReview.status], Array(3).fill(status), `${id.length} units`);
    assert.deepEqual([renderWarnings.warnings, removedElements.removed, droppedReview.dropped], [report.render_warnings, report.removed, report.dropped_review].map(kept));
  }
});

test('issue58 SDK reports cascaded removals bound to the accepted revision', async () => {
  const original = { id: 'removals', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const removal = { slide_id: 'slide-1', requested: ['rect'], cascaded: ['connector'] };
  const accepted = (revision, extra = {}) => ({ document: { ...original, revision, hash: String(revision).repeat(64) }, receipt: { inverse: [] }, ...extra });
  let result = accepted(1, { removed: [removal] });
  const session = new DocumentSession(async () => { if (result instanceof Error) throw result; return result; }, original);
  const operations = [{ op: 'remove_elements', slide_id: 'slide-1', ids: ['rect'] }];
  assert.equal(session.removedElements, null);
  await session.removeElements('slide-1', ['rect']);
  const snapshot = { revision: 1, hash: '1'.repeat(64), status: 'complete', removed: [removal] };
  assert.deepEqual(session.removedElements, snapshot);
  session.removedElements.removed[0].cascaded.push('Must not leak');
  assert.deepEqual(session.removedElements, snapshot);
  assert.equal(session.document.removed, undefined);
  result = new Error('Rejected edit');
  await assert.rejects(session.applyOperations(operations), /Rejected edit/);
  assert.deepEqual(session.removedElements, snapshot);
  result = accepted(2);
  await session.undo();
  assert.equal(session.removedElements, null);
  result = accepted(3, { removed: [removal] });
  await session.applyOperations(operations);
  assert.equal(session.removedElements.revision, 3);
  result = accepted(4);
  await session.applyOperations([{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }]);
  assert.equal(session.removedElements, null, 'only the latest accepted edit is reported');
});

test('issue58 SDK degrades malformed removal reports to unavailable without failing the edit', async () => {
  const original = { id: 'removals-invalid', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const removal = { slide_id: 'slide-1', requested: ['rect'], cascaded: ['connector'] };
  const accessor = { ...removal };
  Object.defineProperty(accessor, 'cascaded', { enumerable: true, get() { throw new Error('Accessor must not run'); } });
  const invalid = ['invalid', [{ ...removal, cascaded: 'connector' }], [{ ...removal, slide_id: 'x'.repeat(81) }], [{ ...removal, requested: [7] }],
    [{ ...removal, requested: Array.from({ length: 129 }, (_, index) => `e${index}`) }], [{ ...removal, cascaded: Array.from({ length: 257 }, (_, index) => `e${index}`) }],
    Array.from({ length: 129 }, () => removal), [accessor], [{ ...removal, cascaded: [, 'connector'] }]];
  let result;
  const session = new DocumentSession(async () => result, original);
  for (const [index, removed] of invalid.entries()) {
    result = { document: { ...original, revision: index + 1, hash: String(index + 1).repeat(64) }, receipt: { inverse: [] }, removed };
    await session.applyOperations([{ op: 'remove_elements', slide_id: 'slide-1', ids: ['rect'] }]);
    assert.equal(session.revision, index + 1);
    assert.deepEqual(session.removedElements, { revision: index + 1, hash: String(index + 1).repeat(64), status: 'unavailable', removed: [] });
  }
});

test('reference SDK forwards guarded core mutation and records undo', async () => {
  const original = { id: 'references-sdk', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const calls = [];
  const session = new DocumentSession(async (request, options) => {
    calls.push({ request, options });
    return { document: { ...original, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, publication: { supplied: 3, published: 1, excluded: 2 } };
  }, original);
  const signal = new AbortController().signal;
  const input = { placement: 'appendix', entries: [{ id: 'learn', name: 'Microsoft Learn', url: 'https://learn.microsoft.com/azure/', slide_ids: ['slide-1'], publish: true }] };
  await session.setReferences(input, { expectedRevision: 0, expectedHash: original.hash, signal });
  assert.equal(calls.length, 1);
  assert.equal(calls[0].request.op, 'set_references');
  assert.deepEqual(calls[0].request.options, input);
  assert.equal(calls[0].request.expected_hash, original.hash);
  assert.equal(calls[0].options.signal, signal);
  assert.equal(session.canUndo, true);
  assert.deepEqual(session.referencePublication, { supplied: 3, published: 1, excluded: 2 });
  session.referencePublication.excluded = 99;
  assert.equal(session.referencePublication.excluded, 2);
});

test('semantic authoring SDK forwards initial setup and retains request controls', async () => {
  const calls = [];
  const client = new AislideClient(async (request, options) => { calls.push({ request, options }); return { id: request.id, revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } }; });
  const signal = new AbortController().signal;
  const setup = { design_preset: 'minimal', font_family: 'Noto Sans CJK JP' };
  const session = await client.createPresentation('setup-sdk', 'Synthetic', { setup, signal, capacityProfile: 'standard' });
  assert.equal(session.revision, 0);
  assert.deepEqual(calls[0].request.setup, setup);
  assert.equal(calls[0].options.signal, signal);
  await client.createPresentation('legacy-sdk');
  assert.equal(Object.hasOwn(calls[1].request, 'setup'), false);
});

test('a new report comes from an outline, from cells of a source or from a model as a session with its definitions', async () => {
  const client = new AislideClient(requestCore, { copyResults: false });
  const setup = { design_preset: 'trust', theme: { ...(await client.designPresets()).find(({ id }) => id === 'pop').design.theme, name: 'Synthetic company' }, font_family: 'Yu Gothic' };
  const looks = ({ document: { deck: { design } } }) => [design.masters[0].name, design.theme.name, design.theme.colors.accent1, design.theme.fonts.minor];
  const expected = ['Trusted report', 'Synthetic company', setup.theme.colors.accent1, 'Yu Gothic'];
  const steps = ['Collect', 'Sort', 'Choose'].map((label) => ({ label, detail: 'Synthetic step' }));
  const report = { title: 'Synthetic plan', subtitle: '', period: '2026', source: 'Synthetic data', sections: [
    { title: 'Synthetic plan', layout: 'cover' },
    { title: 'The way', layout: 'diagram', part: { preset: 'vertical-flow/rail', data: { kind: 'rail_steps', steps } } },
  ] };
  const { session, issues, ...rest } = await client.createReport('outline-sdk', report, { setup, capacityProfile: 'standard' });
  assert.deepEqual([looks(session), session.document.id, session.capacityProfile, issues.map(({ code }) => code), rest], [expected, 'outline-sdk', 'standard', ['FONT_PARITY_UNVERIFIED'], {}]);
  assert.deepEqual([session.document.parts.map(({ spec, stale }) => [spec.preset, stale]), session.document.report.sections.map(({ id }) => id)], [[['vertical-flow/rail', false]], ['s1', 's2']]);
  // In an open presentation the definitions go with the deck that takes the place of its own.
  const other = await client.createPresentation('other-sdk');
  const { deck, parts } = session.document;
  assert.deepEqual((await other.replaceDeck(deck, { report: session.document.report, parts })).parts, parts);
  await other.undo();
  assert.equal(other.document.parts, undefined);
  const { document: updated } = await session.updateReport(session.document.report, { fontFamily: 'Segoe UI', theme: setup.theme });
  assert.equal(updated.deck.design.theme.fonts.minor, 'Segoe UI');
  assert.equal((await client.createReport('plain-sdk', { ...report, sections: [{ title: 'One sentence', layout: 'statement', body: ['Synthetic.'] }] })).session.document.deck.slides.length, 1);

  const source = await client.ingest({ format: 'csv', name: 'fixture.csv', base64: Buffer.from('Quarter,Value\nQ1,-2\nQ2,0\nQ3,12\n').toString('base64') });
  const mapping = { title: 'Provided values', period: 'Fixture', table_index: 0, category_column: 0, value_columns: [1], row_start: 0, row_count: 3, chart_kind: 'column' };
  const { session: data } = await client.createDataReport('data-sdk', source, mapping, { setup });
  assert.deepEqual([looks(data), data.document.sources, data.document.bindings.length, data.document.bindings.filter(({ stale }) => stale)], [expected, [source], 24, []]);

  const fixture = await startProviderFixture({ ...report, sections: [report.sections[0], { title: 'The way', layout: 'process', body: ['Collect', 'Sort', 'Choose'] }] });
  const environment = fixtureEnvironment(fixture.endpoint);
  const previous = Object.fromEntries(Object.keys(environment).map((key) => [key, process.env[key]]));
  Object.assign(process.env, environment);
  try {
    const generated = await client.generateReport('model-sdk', { prompt: 'Build a test report', slide_count: 2, ...setup });
    assert.deepEqual([looks(generated.session), generated.session.document.id, generated.provenance.verified], [expected, 'model-sdk', false]);
    assert.ok(generated.issues.some(({ code }) => code === 'AI_CONTENT_UNVERIFIED'));
    assert.equal((await fixture.nextRequest()).input.layout_budget.design_preset, 'trust');
    await assert.rejects(client.generateReport('model-sdk', { prompt: 'Build a test report', slide_count: 2, font_family: ' ' }), /font_family/);
    for (const id of ['', 'x'.repeat(81)]) await assert.rejects(client.generateReport(id, { prompt: 'Build a test report', slide_count: 2 }), /the id of a presentation is 1 to 80 characters/);
    assert.equal(fixture.receivedCount(), 1, 'a wrong setup or id is refused before the model is asked');
  } finally {
    for (const [key, value] of Object.entries(previous)) { if (value === undefined) delete process.env[key]; else process.env[key] = value; }
    await fixture.close();
  }
});

test('lightweight SDK summary is paginated, detached and excludes source and image payloads', () => {
  const slides = Array.from({ length: 40 }, (_, index) => ({ id: `slide-${index}`, title: `Synthetic ${index}`, background: 'FFFFFF', notes: 'Private notes', elements: [
    { type: 'group', id: `group-${index}`, x: 10, y: 20, width: 600, height: 400, children: [
      { type: 'text', id: `text-${index}`, x: 0, y: 0, width: 100, height: 100, text: '\u{1f600}'.repeat(200), font_size: 20, color: '000000', bold: false },
      { type: 'picture', id: `image-${index}`, x: 100, y: 0, width: 100, height: 100, base64: 'PRIVATE_IMAGE_BYTES', mime_type: 'image/png', alt: 'Image' },
    ] },
  ] }));
  const document = { id: 'summary', revision: 3, hash: 'a'.repeat(64), origin: { base64: 'PRIVATE_ORIGIN_BYTES' }, sources: [{ text: 'PRIVATE_SOURCE_TEXT' }], guided_record: { input: { evidence: 'PRIVATE_GUIDED_EVIDENCE' } }, deck: { title: 'Synthetic summary', width: 1280, height: 720, slides,
    design: { masters: [{ id: 'master', name: 'Synthetic master', elements: [{ base64: 'PRIVATE_MASTER_IMAGE_BYTES' }] }], layouts: [{ id: 'document-layout', name: 'Synthetic layout', master_id: 'master', source_id: 'ppt/slideLayouts/slideLayout2.xml', elements: [{ base64: 'PRIVATE_LAYOUT_IMAGE_BYTES' }] }] } } };
  const session = new DocumentSession(() => { throw new Error('Summary must not call core'); }, document);
  Object.defineProperty(session, 'document', { get() { throw new Error('Summary must not clone the full document'); } });
  const summary = session.getSummary();
  assert.equal(summary.slide_count, 40);
  assert.equal(summary.revision, 3);
  assert.equal(summary.hash, document.hash);
  assert.deepEqual(summary.masters, [{ id: 'master', name: 'Synthetic master' }]);
  assert.deepEqual(summary.layouts, [{ id: 'document-layout', name: 'Synthetic layout', master_id: 'master', source_id: 'ppt/slideLayouts/slideLayout2.xml' }]);
  summary.layouts[0].name = 'Changed outside session';
  assert.equal(session.getSummary().layouts[0].name, 'Synthetic layout');
  assert.equal(summary.slides.length, 16);
  assert.equal(summary.next_offset, 16);
  assert.equal(summary.slides[0].has_notes, true);
  assert.equal(summary.slides[0].element_count, 1);
  summary.slides[0].title = 'Modified outside the session';
  assert.equal(session.getSummary().slides[0].title, 'Synthetic 0');
  const finalPage = session.getSummary({ offset: 32, limit: 16 });
  assert.equal(finalPage.slides.length, 8);
  assert.equal(finalPage.next_offset, null);
  assert.deepEqual(session.getSummary({ limit: 0 }).slides, []);
  const detail = session.getSummary({ slideId: 'slide-0', offset: 1, limit: 2 });
  assert.equal(detail.element_count, 3);
  assert.equal(detail.elements[0].id, 'text-0');
  assert.equal(detail.elements[0].parent_id, 'group-0');
  assert.equal(Array.from(detail.elements[0].text_preview).length, 160);
  assert.equal(detail.elements[0].text_truncated, true);
  assert.equal(detail.elements[1].id, 'image-0');
  assert.equal(detail.next_offset, null);
  assert.doesNotMatch(JSON.stringify({ summary, finalPage, detail }), /PRIVATE_|Private notes|base64/);
  assert.ok(Buffer.byteLength(JSON.stringify(detail)) < 4096);
  for (const options of [{ limit: 33 }, { limit: -1 }, { limit: 1.5 }, { offset: -1 }, { offset: Infinity }, { slideId: 'missing' }]) assert.throws(() => session.getSummary(options));
});

test('a summary counts the open comments of each slide and pages the comments of one slide beside its elements', () => {
  const words = (...texts) => texts.map(text => ({ runs: [{ text: text.slice(0, 3) }, { text: text.slice(3) }] }));
  const review = { comments: [{ id: 'old', author: 'A', text: 'First', timestamp: '' }, { id: 'answer', parent_id: 'old', author: 'B', text: 'x'.repeat(200), resolved: false }, { id: 'done', author: 'A', text: 'Done', resolved: true }],
    modern_threads: [{ id: '{1}', author: { name: 'C' }, status: 'active', body: words('Line one', 'Line two'), replies: [{ id: '{2}', author: { name: 'D' }, status: 'active', body: [] }] }, { id: '{3}', author: { name: 'C' }, status: 'closed', body: words('Closed'), replies: [] }] };
  const slide = (id, more) => ({ id, title: id, elements: [], notes: '', ...more });
  const session = new DocumentSession(() => {}, { id: 'comments', revision: 0, hash: 'a'.repeat(64), deck: { title: '', width: 1280, height: 720, slides: [slide('s1', { review }), slide('s2'), slide('s3', { review: { modern_threads: null } })] } });
  assert.deepEqual(session.getSummary().slides.map(({ open_comments }) => open_comments), [2, 0, 0]);
  const { comments, comment_count, next_offset } = session.getSummary({ slideId: 's1' });
  assert.deepEqual([comment_count, next_offset], [6, null]);
  assert.deepEqual(comments.map(({ id, format, parent_id, author, status }) => [id, format, parent_id, author, status]), [['{1}', 'modern', null, 'C', 'active'], ['{2}', 'modern', '{1}', 'D', 'active'], ['{3}', 'modern', null, 'C', 'closed'],
    ['old', 'legacy', null, 'A', 'active'], ['answer', 'legacy', 'old', 'B', 'active'], ['done', 'legacy', null, 'A', 'resolved']]);
  assert.deepEqual([comments[0].text_preview, comments[1].text_preview, comments[4].text_preview.length, comments[4].text_truncated], ['Line one\nLine two', undefined, 160, true]);
  const page = session.getSummary({ slideId: 's1', offset: 4, limit: 1 });
  assert.deepEqual([page.comments.map(({ id }) => id), page.next_offset], [['answer'], 5]);
  assert.deepEqual([session.getSummary({ slideId: 's2' }).comments, session.getSummary({ slideId: 's2' }).next_offset], [[], null]);
});

test('graph feedback SDK diagnostics follow accepted state without extra requests', async () => {
  const document = { id: 'graph-feedback', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const finding = { code: 'GRAPH_NODE_LABEL_WRAPPED', severity: 'info', graph_id: 'graph', entity_id: 'node', element_ids: ['graph-nt-node'], bounds: [0, 0, 100, 40], message: 'Label wraps.', slide_id: 'slide-1', lines: 2, font_size: 18 };
  const diagnostics = { status: 'complete', findings: [finding] };
  let result = { document: { ...document, revision: 1, hash: 'b'.repeat(64) }, receipt: { inverse: [] }, diagnostics };
  const calls = [];
  let failure = false;
  let cancel;
  const session = new DocumentSession(async request => {
    calls.push(structuredClone(request));
    if (failure) throw new Error('Rejected graph');
    cancel?.abort();
    return result;
  }, document);
  assert.equal(session.graphDiagnostics, null);
  const spec = { version: 1, title: 'Synthetic', nodes: [{ id: 'node', label: 'Node', x: 0, y: 88, label_fit: 'shrink' }], groups: [{ id: 'group', label: 'Group', x: 0, y: 88, width: 500, height: 300, header_color: '@accent2' }] };
  for (const method of ['addGraph', 'updateGraph', 'applyGraph', 'addPart', 'updatePart', 'applyOperations']) {
    const input = method === 'applyGraph' ? { id: 'graph', operations: [{ op: 'move', ids: ['node'], dx: 0, dy: 0 }] }
      : { id: 'graph', spec: method.endsWith('Part') ? { version: 1, preset: 'diagram/custom', title: '', data: { kind: 'diagram', graph: spec } } : spec };
    const before = calls.length;
    const accepted = method === 'applyOperations' ? await session.applyOperations([{ op: 'add_graph', slide_id: 'slide-1', ...input }]) : await session[method]('slide-1', input);
    assert.deepEqual(accepted, result.document);
    assert.equal(calls.length, before + 1, method);
    assert.deepEqual(session.graphDiagnostics, { revision: 1, hash: result.document.hash, ...diagnostics });
  }
  const snapshot = session.graphDiagnostics;
  snapshot.findings[0].bounds[0] = 999;
  snapshot.findings[0].element_ids.push('changed');
  snapshot.findings[0].message = 'Changed';
  assert.deepEqual(session.graphDiagnostics.findings[0], finding);
  finding.message = 'Transport changed';
  assert.equal(session.graphDiagnostics.findings[0].message, 'Label wraps.');
  const retained = session.graphDiagnostics;
  const recovery = session.recoveryEnvelope;
  assert.equal(JSON.stringify(recovery).includes('diagnostics'), false);
  failure = true;
  await assert.rejects(() => session.applyOperations([]), /Rejected/);
  failure = false;
  cancel = new AbortController();
  await assert.rejects(() => session.applyOperations([], { signal: cancel.signal }), /cancelled/);
  cancel = undefined;
  assert.deepEqual(session.graphDiagnostics, retained);
  assert.deepEqual(session.recoveryEnvelope, recovery);
  result = { ...result, receipt: null, diagnostics: { status: 'partial', findings: [] } };
  await session.applyGraph('slide-1', { id: 'graph', operations: [] });
  assert.deepEqual(session.graphDiagnostics, { revision: 1, hash: result.document.hash, status: 'partial', findings: [] });
  await session.undo();
  assert.equal(session.graphDiagnostics, null);
  result = { ...result, receipt: { inverse: [] } };
  await session.applyOperations([]);
  await session.undo();
  await session.redo();
  assert.equal(session.graphDiagnostics, null);
  await session.applyOperations([]);
  result = { document: { ...document, revision: 2, hash: 'c'.repeat(64) }, receipt: null };
  await session.applyOperations([]);
  assert.equal(session.graphDiagnostics, null);
});

test('graph feedback SDK malformed optional diagnostics cannot lose a successful commit', async () => {
  const document = { id: 'graph-feedback-invalid', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const finding = { code: 'GRAPH_LABEL_BORDER_OVERLAP', severity: 'warning', graph_id: 'graph', entity_id: 'edge', element_ids: ['label'], bounds: [1, 2, 3, 4], message: 'Border overlap.' };
  const valid = { status: 'complete', findings: [finding] };
  const cyclic = { ...valid }; cyclic.findings = [cyclic];
  const throwing = { get status() { throw new Error('Malformed metadata'); } };
  for (const diagnostics of [null, false, 'bad', {}, cyclic, throwing, { ...valid, status: 'approved' }, { ...valid, findings: Array(65).fill(finding) },
    { ...valid, findings: [{ ...finding, bounds: [0, 0, Infinity, 1] }] }, { ...valid, findings: [{ ...finding, severity: 'fatal' }] },
    { ...valid, findings: [{ ...finding, message: '\u754c'.repeat(12000) }] }, { ...valid, findings: [{ ...finding, element_ids: Array(32769).fill('label') }] },
    { ...valid, findings: [{ ...finding, lines: 'two' }] }, { ...valid, findings: [{ ...finding, font_size: NaN }] },
  ]) {
    const changed = { ...document, revision: 1, hash: 'b'.repeat(64) };
    let calls = 0;
    const session = new DocumentSession(async () => { calls += 1; return { document: changed, receipt: { inverse: [] }, diagnostics }; }, document);
    assert.deepEqual(await session.applyOperations([]), changed);
    assert.equal(calls, 1);
    assert.equal(session.canUndo, true);
    assert.deepEqual(session.graphDiagnostics, { revision: 1, hash: changed.hash, status: 'unavailable', findings: [] });
    assert.ok(new TextEncoder().encode(JSON.stringify(session.graphDiagnostics)).length < 32768);
  }
  const result = { document: { ...document, revision: 1 }, receipt: { inverse: [] }, get diagnostics() { throw new Error('Metadata accessor'); } };
  const session = new DocumentSession(async () => result, document);
  await session.applyOperations([]);
  assert.equal(session.revision, 1);
  assert.equal(session.graphDiagnostics.status, 'unavailable');
});

test('what cannot be read beside the document of an answer does not undo an edit that the core has made', async () => {
  const first = { id: 'metadata', revision: 0, hash: 'a'.repeat(64), deck: { width: 1280, height: 720, slides: [{ id: 'slide-1', notes: '', elements: [] }] } };
  const changed = { ...first, revision: 1, hash: 'b'.repeat(64) };
  let reads = 0;
  const locked = (value, ...names) => Object.defineProperties({ ...value }, Object.fromEntries(names.map(name => [name, { enumerable: true, get() { reads += 1; throw new Error('Metadata accessor'); } }])));
  const everything = ['diagnostics', 'render_warnings', 'removed', 'dropped_review', 'text_replace', 'publication', 'warnings', 'issues', 'slides', 'overwritten', 'kept_edits'];
  const redesigns = ['update_design', 'apply_theme', 'set_master_theme', 'apply_design_preset'];
  const edits = {
    transact: [[]], applyOperations: [[]], updateNotes: ['slide-1', 'Synthetic notes'], updateDesign: [{}], applyTheme: [{}], setMasterTheme: ['master', {}], applyDesignPreset: ['trust'], setDesignField: [{}],
    addAsset: ['slide-1', {}], replaceText: [{}], setReferences: [{}], setReadingOrder: ['slide-1', []], updateReport: [{}], refreshFields: ['2027-01-15'],
  };
  for (const [method, input] of Object.entries(edits)) {
    const session = new DocumentSession(async ({ op }) => (redesigns.includes(op) ? locked({ deck: first.deck }, 'warnings') : locked({ document: changed, receipt: { inverse: [] } }, ...everything)), first);
    const answer = await session[method](...input);
    assert.deepEqual([(answer.document ?? answer).revision, session.revision, session.canUndo], [1, 1, true], method);
    assert.deepEqual([session.renderWarnings.status, session.graphDiagnostics.status, session.removedElements.status, session.droppedReview.status], Array(4).fill('unavailable'), method);
    assert.deepEqual([session.textReplace, session.referencePublication, session.fieldWarnings], [null, null, []], method);
  }
  const replaced = new DocumentSession(async () => ({ document: changed, receipt: { inverse: [] }, text_replace: locked({ replacement_count: 1 }, 'changes'), publication: locked({ supplied: 1, published: 1 }, 'excluded') }), first);
  await replaced.replaceText({});
  assert.deepEqual([replaced.revision, replaced.textReplace, replaced.referencePublication], [1, null, null]);

  // renderWarnings has what the edit says, and then what the answer about the new look says.
  const warning = message => ({ code: 'PRESET_TEXT_REDUCED', page_index: 0, element_id: 'title', message });
  reads = 0;
  for (const [look, edit, expected] of [
    [{ warnings: [warning('Smaller')] }, {}, { status: 'complete', warnings: [warning('Smaller')] }],
    [{ warnings: [warning('Smaller')] }, { render_warnings: [warning('Of the edit')] }, { status: 'complete', warnings: [warning('Of the edit'), warning('Smaller')] }],
    [{ warnings: Array(256).fill(warning('Smaller')) }, { render_warnings: [warning('Of the edit')] }, { status: 'partial', warnings: [warning('Of the edit'), ...Array(255).fill(warning('Smaller'))], omitted: 1 }],
    [{ warnings: 'invalid' }, { render_warnings: [warning('Of the edit')] }, { status: 'unavailable', warnings: [] }],
    [{ warnings: [] }, {}, null], [{}, {}, null], [{ warnings: 'invalid' }, {}, { status: 'unavailable', warnings: [] }], [locked({}, 'warnings'), {}, { status: 'unavailable', warnings: [] }],
  ]) {
    const session = new DocumentSession(async ({ op }) => (op === 'apply_theme' ? Object.defineProperties({ deck: first.deck }, Object.getOwnPropertyDescriptors(look)) : { document: changed, receipt: { inverse: [] }, ...edit }), first);
    await session.applyTheme({});
    assert.deepEqual([session.revision, session.renderWarnings], [1, expected && { revision: 1, hash: changed.hash, ...expected }]);
  }
  assert.equal(reads, 0, 'an accessor is not run');
});

test('a session made from a template keeps what the import said of the file', async () => {
  const document = { id: 'template', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const calls = [];
  const client = new AislideClient(async request => { calls.push(request); return { document, warnings: ['THEME_COLORS_APPROXIMATED: synthetic'] }; });
  const session = await client.importTemplate('template', { kind: 'thmx', base64: 'UEs=' });
  assert.deepEqual([session.document, session.importWarnings], [document, ['THEME_COLORS_APPROXIMATED: synthetic']]);
  session.importWarnings.push('Must not leak');
  assert.equal(session.importWarnings.length, 1);
  assert.deepEqual(calls.map(({ op, id, kind, include_warnings }) => [op, id, kind, include_warnings]), [['import_template', 'template', 'thmx', true]]);
  assert.deepEqual(new DocumentSession(async () => {}, document).importWarnings, []);
});

test('graph feedback SDK createGraph preserves bare default and opt-in envelope', async () => {
  const element = { type: 'group', id: 'graph', children: [] };
  const diagnostics = { status: 'complete', findings: [] };
  const calls = [];
  const client = new AislideClient(async request => { calls.push(request); return request.include_diagnostics ? { element, diagnostics } : element; });
  const input = { id: 'graph', spec: { version: 1, title: '', nodes: [] } };
  assert.equal(await client.createGraph(input), element);
  assert.equal(Object.hasOwn(calls[0], 'include_diagnostics'), false);
  assert.equal(await client.createGraph({ ...input, include_diagnostics: false }), element);
  assert.deepEqual(await client.createGraph({ ...input, include_diagnostics: true }), { element, diagnostics });
  assert.equal(calls.length, 3);
});

test('graph feedback SDK snapshots reject accessors and unsafe array payloads', async () => {
  const document = { id: 'graph-feedback-accessors', revision: 1, hash: 'b'.repeat(64), deck: { slides: [] } };
  const finding = { code: 'GRAPH_LABEL_OVERLAP', severity: 'warning', graph_id: 'graph', entity_id: 'edge', element_ids: ['label'], bounds: [1, 2, 3, 4], message: 'Overlap.' };
  let reads = 0;
  const accessor = { get status() { reads += 1; return reads === 1 ? 'complete' : () => {}; }, findings: [finding] };
  for (const diagnostics of [accessor, { status: 'complete', findings: [{ ...finding, bounds: Array(4) }] },
    { status: 'complete', findings: [{ ...finding, element_ids: [() => {}] }] },
  ]) {
    const session = new DocumentSession(async () => ({ document, receipt: null, diagnostics }), document);
    assert.deepEqual(await session.applyOperations([]), document);
    assert.deepEqual(session.graphDiagnostics, { revision: 1, hash: document.hash, status: 'unavailable', findings: [] });
  }
  assert.equal(reads, 0);
  const elementIds = ['label'];
  elementIds.map = () => { throw new Error('Do not call supplied methods'); };
  const diagnostics = { status: 'complete', findings: [{ ...finding, element_ids: elementIds }], extra: 'x'.repeat(100000) };
  const session = new DocumentSession(async () => ({ document, receipt: null, diagnostics }), document);
  await session.applyOperations([]);
  assert.deepEqual(session.graphDiagnostics, { revision: 1, hash: document.hash, status: 'complete', findings: [finding] });
});

test('feedback SDK batches use one guarded request and one history receipt', async () => {
  const document = { id: 'feedback', revision: 2, hash: 'a'.repeat(64), deck: { slides: [] } };
  const changed = { ...document, revision: 3, hash: 'b'.repeat(64) };
  const receipt = { inverse: [], after_hash: changed.hash };
  const calls = [];
  const controller = new AbortController();
  const session = new DocumentSession(async (request, options) => {
    calls.push({ request: structuredClone(request), signal: options?.signal });
    return request.op === 'undo_transaction'
      ? { document: { ...document, revision: 4 }, receipt }
      : { document: changed, receipt };
  }, document, { capacityProfile: 'standard' });
  const operations = [{ op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' }];
  assert.deepEqual(await session.applyOperations(operations, { expectedRevision: 2, signal: controller.signal }), changed);
  assert.deepEqual(calls[0], { request: { op: 'apply_operations', document, expected_revision: 2, expected_hash: document.hash, operations, capacity_profile: 'standard' }, signal: controller.signal });
  assert.equal(calls.length, 1);
  assert.equal(session.recoveryEnvelope.past.length, 1);
  await session.undo();
  assert.equal(session.canUndo, false);
  assert.equal(session.canRedo, true);
  const before = session.recoveryEnvelope;
  await assert.rejects(() => session.applyOperations(operations, { expectedRevision: 2 }), /conflict/i);
  assert.equal(calls.length, 2);
  assert.deepEqual(session.recoveryEnvelope, before);
});

test('managed batch SDK forwards all managed variants once and preserves individual routes', async () => {
  const document = { id: 'managed-sdk', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] }, sources: [], bindings: [], parts: [] };
  const layout = { x: 64, y: 120, width: 1152, height: 512, show_title: false };
  const part = { version: 1, preset: 'matrix/balanced', title: 'Synthetic', data: { kind: 'matrix', corner_label: 'Criterion', rows: ['A', 'B'], columns: ['C', 'D'], cells: [['a', 'b'], ['c', 'd']] }, layout };
  const graph = { version: 1, title: 'Synthetic', show_title: false, nodes: [{ id: 'node', label: 'Node', x: 0, y: 0 }] };
  const operations = [
    { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: part },
    { op: 'update_part', slide_id: 'slide-1', id: 'part', spec: { ...part, title: 'Updated part' } },
    { op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec: graph, layout },
    { op: 'update_graph', slide_id: 'slide-1', id: 'graph', spec: { ...graph, title: 'Updated graph' } },
  ];
  const changed = { ...document, revision: 1, hash: 'b'.repeat(64), parts: [
    { slide_id: 'slide-1', element_id: 'part', spec: operations[1].spec, render_sha256: 'c'.repeat(64), stale: false },
    { slide_id: 'slide-1', element_id: 'graph', spec: { version: 1, preset: 'diagram/custom', title: 'Updated graph', data: { kind: 'diagram', graph: operations[3].spec }, layout }, render_sha256: 'd'.repeat(64), stale: false },
  ] };
  const calls = [];
  const controller = new AbortController();
  const transport = async (request, options) => {
    calls.push({ request: structuredClone(request), signal: options?.signal });
    return { document: changed, receipt: { inverse: [], after_hash: changed.hash } };
  };
  const session = new DocumentSession(transport, document, { capacityProfile: 'standard' });
  assert.deepEqual(await session.applyOperations(operations, { expectedRevision: 0, signal: controller.signal }), changed);
  assert.deepEqual(calls, [{ request: { op: 'apply_operations', document, expected_revision: 0, expected_hash: document.hash, operations, capacity_profile: 'standard' }, signal: controller.signal }]);
  assert.equal(session.recoveryEnvelope.past.length, 1);
  for (const [method, op, spec] of [['addPart', 'insert_part', part], ['updatePart', 'update_part', part], ['addGraph', 'insert_graph', graph], ['updateGraph', 'update_graph', graph]]) {
    calls.length = 0;
    const legacy = new DocumentSession(transport, document);
    await legacy[method]('slide-1', { id: 'root', spec }, { expectedRevision: 0, signal: controller.signal });
    assert.deepEqual(calls, [{ request: { op, document, expected_revision: 0, slide_id: 'slide-1', id: 'root', spec }, signal: controller.signal }]);
    assert.equal(legacy.recoveryEnvelope.past.length, 1);
  }
});

test('feedback SDK convenience APIs forward complete operations without extra core validation', async () => {
  const document = { id: 'feedback-helpers', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const frame = { x: 10, y: 20, width: 300, height: 120 };
  const element = { type: 'text', id: 'text', ...frame, text: 'Synthetic', font_size: 24, color: '@dk1', bold: false, format: { paragraphs: [{ runs: [{ text: 'Synthetic', style: { italic: true, language: 'en-US' } }] }] } };
  const cases = [
    ['addElements', [[element]], [{ op: 'add_elements', elements: [element] }]],
    ['setFrames', [[{ id: 'text', frame }, { id: 'group', frame }]], [{ op: 'set_frame', id: 'text', frame }, { op: 'set_frame', id: 'group', frame }]],
    ['setTextStyle', [{ ids: ['text'], style: { bold: false, color: '@accent1' } }], [{ op: 'set_text_style', ids: ['text'], style: { bold: false, color: '@accent1' } }]],
    ['setSlideBackground', ['FFFFFF'], [{ op: 'set_slide_background', color: 'FFFFFF' }]],
    ['setConnector', [{ id: 'edge', connector: { color: '@dk1', stroke_width: 2, arrow: true }, frame }], [{ op: 'set_connector', id: 'edge', connector: { color: '@dk1', stroke_width: 2, arrow: true }, frame }]],
    ['setPictureCrop', [{ id: 'image', crop: { left: 0.1 } }], [{ op: 'set_picture_crop', id: 'image', crop: { left: 0.1 } }]],
    ['setHyperlink', [{ id: 'text', link: null }], [{ op: 'set_hyperlink', id: 'text', link: null }]],
    ['setShapeAdjustment', [{ id: 'shape', adjustment: { name: 'adj', value: 25000 } }], [{ op: 'set_shape_adjustment', id: 'shape', adjustment: { name: 'adj', value: 25000 } }]],
    ['addPicture', [{ id: 'image', base64: 'c3ludGhldGlj', mime_type: 'image/png', alt: 'Synthetic', frame, crop: { top: 0.1 } }], [{ op: 'add_picture', id: 'image', base64: 'c3ludGhldGlj', mime_type: 'image/png', alt: 'Synthetic', frame, crop: { top: 0.1 } }]],
  ];
  for (const [method, args, operations] of cases) {
    const calls = [];
    const session = new DocumentSession(async request => {
      calls.push(structuredClone(request));
      return { document: { ...document, revision: 1 }, receipt: { inverse: [] } };
    }, document);
    await session[method]('slide-1', ...args, { expectedRevision: 0, expectedHash: 'b'.repeat(64) });
    assert.deepEqual(calls, [{ op: 'apply_operations', document, expected_revision: 0, expected_hash: 'b'.repeat(64), operations: operations.map(operation => ({ ...operation, slide_id: 'slide-1' })) }], method);
    assert.equal(session.recoveryEnvelope.past.length, 1, method);
  }
});

test('feedback SDK slide import forwards a source snapshot with guarded history', async () => {
  const document = { id: 'target', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const source = { ...document, id: 'source', sources: [{ id: 'evidence' }], bindings: [], parts: [] };
  const original = structuredClone(source);
  const input = { source_slide_ids: ['slide-1'], prefix: 'merged', after: null };
  const calls = [];
  const session = new DocumentSession(async request => {
    calls.push(structuredClone(request));
    return { document: { ...document, revision: 1 }, receipt: { inverse: [] } };
  }, document);
  await session.importSlides(source, input, { expectedRevision: 0 });
  assert.deepEqual(calls, [{ op: 'import_slides', document, expected_revision: 0, expected_hash: document.hash, source, ...input }]);
  assert.deepEqual(source, original);
  assert.equal(session.recoveryEnvelope.past.length, 1);
});

test('feedback SDK batch and import preserve state on failure cancellation and busy', async () => {
  const document = { id: 'feedback-guards', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const operations = [
    { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: { version: 1, preset: 'list-horizontal/balanced', title: 'Synthetic', data: { kind: 'items', items: [{ label: 'First' }, { label: 'Second' }] } } },
    { op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec: { version: 1, title: 'Synthetic', nodes: [{ id: 'node', label: 'Node', x: 0, y: 88 }] } },
    { op: 'set_slide_background', slide_id: 'slide-1', color: 'FFFFFF' },
  ];
  const invoke = (session, method, options) => method === 'batch' ? session.applyOperations(operations, options)
    : session.importSlides(document, { source_slide_ids: ['slide-1'], prefix: 'copy' }, options);
  for (const method of ['batch', 'import']) {
    for (const mode of ['failure', 'late-cancel', 'early-cancel', 'revision']) {
      const controller = new AbortController();
      let calls = 0;
      const session = new DocumentSession(async (_request, options) => {
        calls += 1;
        assert.equal(options.signal, controller.signal);
        if (mode === 'failure') throw new Error('Core rejected operation');
        controller.abort();
        return { document: { ...document, revision: 1 }, receipt: { inverse: [] } };
      }, document);
      const before = session.recoveryEnvelope;
      if (mode === 'early-cancel') controller.abort();
      await assert.rejects(() => invoke(session, method, { signal: controller.signal, expectedRevision: mode === 'revision' ? 99 : 0 }), /cancelled|rejected|conflict/i);
      assert.equal(calls, ['early-cancel', 'revision'].includes(mode) ? 0 : 1);
      assert.deepEqual(session.recoveryEnvelope, before);
      assert.equal(session.busy, false);
    }
    let release;
    const session = new DocumentSession(() => new Promise(resolve => { release = resolve; }), document);
    const pending = invoke(session, method);
    assert.equal(session.busy, true);
    try {
      await assert.rejects(() => invoke(session, 'batch'), /busy/i);
      await assert.rejects(() => invoke(session, 'import'), /busy/i);
    } finally { release({ document, receipt: null }); await pending; }
    assert.equal(session.busy, false);
  }
});

test('feedback SDK types accept the new contracts and reject raw or mistyped operations', async () => {
  const ts = (await import('typescript')).default;
  const { fileURLToPath } = await import('node:url');
  const filename = fileURLToPath(new URL('../packages/client/feedback-types.mts', import.meta.url)).replaceAll('\\', '/');
  const preamble = `
    import type { AislideClient, DocumentSession, AislideDocument, Element, GraphCreation, GraphDiagnostics, GraphDiagnosticsSnapshot, GraphNode, AuthoringOptions, AuthoringOperation, Frame, Crop,
      Connection, ConnectorRouting, ConnectorSettings, VisualStyle, GraphEdge, GraphGroup, PictureInput, SlideImportInput, GraphSpec, PartSpec, PartPreset, GuidedAuthoring, GuidedRecord, PreflightFinding, PreviewOptions, PreviewImage, PresentationPreview } from './index.mjs';
    declare const session: DocumentSession;
    import type { DeliveryChecks } from './index.mjs';
    declare const client: AislideClient;
    declare const source: AislideDocument;
    const options: AuthoringOptions = { expectedRevision: 0, expectedHash: 'hash', signal: new AbortController().signal };
    const frame: Frame = { x: 0, y: 0, width: 300, height: 150 };
    const crop: Crop = { top: 0.1 };
    const connection: Connection = { element_id: 'text', site: 0 };
    const routing: ConnectorRouting = { points: [[0, 0], [1, 1]], custom: true };
    const connector: ConnectorSettings = { color: '@dk1', stroke_width: 1, arrow: true, start: connection, end: null, routing };
    const picture: PictureInput = { id: 'image', base64: 'synthetic', mime_type: 'image/png', alt: 'Synthetic', frame, crop, fit: 'contain' };
    const imported: SlideImportInput = { source_slide_ids: ['slide-1'], prefix: 'copy', after: null };
    const operations: AuthoringOperation[] = [{ op: 'set_frame', slide_id: 'slide-1', id: 'text', frame }];
  `;
  const check = body => {
    const sourceText = preamble + body;
    const compilerOptions = { noEmit: true, strict: true, skipLibCheck: false, target: ts.ScriptTarget.ES2023, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler };
    const host = ts.createCompilerHost(compilerOptions);
    const getSourceFile = host.getSourceFile.bind(host);
    host.getSourceFile = (path, languageVersion, onError, shouldCreateNewSourceFile) => path === filename
      ? ts.createSourceFile(filename, sourceText, languageVersion, true)
      : getSourceFile(path, languageVersion, onError, shouldCreateNewSourceFile);
    return ts.getPreEmitDiagnostics(ts.createProgram([filename], compilerOptions, host));
  };
  const diagnostics = check(`
    const layoutScopes: DeliveryChecks['layout_scope'][] = ['visible_slide_elements_and_used_design', 'not_measured_for_native_origin'];
    void layoutScopes;
    const results: Promise<AislideDocument>[] = [
      session.applyOperations(operations, options),
      session.addElements('slide-1', [{ type: 'text', id: 'text', ...frame, text: 'Synthetic', font_size: 24, color: '@dk1', bold: false }], options),
      session.setFrames('slide-1', [{ id: 'text', frame }], options),
      session.setTextStyle('slide-1', { ids: ['text'], style: { bold: false } }, options),
      session.setTextPadding('slide-1', { ids: ['text'], padding: { left: 24, right: 24, top: 16, bottom: 16 } }, options),
      session.setRichText('slide-1', { id: 'text', paragraphs: [{ runs: [{ text: 'Single source' }] }] }, options),
      session.composeSlide('slide-1', { id: 'content', spec: { title: 'Synthetic', style: { padding: 24 }, blocks: [{ kind: 'callout', text: 'Note' }, { kind: 'graph', input: { version: 1, title: '', nodes: [{ id: 'node', label: 'Node' }] } }] } }, options),
      session.setSlideBackground('slide-1', 'FFFFFF', options),
      session.setConnector('slide-1', { id: 'edge', connector, frame }, options),
      session.setPictureCrop('slide-1', { id: 'image', crop }, options),
      session.setHyperlink('slide-1', { id: 'text', link: null }, options),
      session.setShapeAdjustment('slide-1', { id: 'shape', adjustment: { name: 'adj', value: 25000 } }, options),
      session.addPicture('slide-1', picture, options), session.importSlides(source, imported, options),
      session.detachPart('slide-1', { id: 'managed' }, { expectedRevision: 0, expectedHash: 'hash', signal: new AbortController().signal }),
    ];
    // @ts-expect-error the detach hash guard must be a string
    session.detachPart('slide-1', { id: 'managed' }, { expectedHash: 123 });
    const graph: GraphSpec = { version: 1, title: 'Synthetic', show_title: false, nodes: [{ id: 'node', label: 'Heading', detail: 'Detail', detail_font_size: 12, text_align: 'right', heading_bold: false, x: 0, y: 0, height: 512 }] };
    const initial: Promise<DocumentSession> = client.createPresentation('setup', 'Synthetic', { setup: { design_preset: 'minimal', font_family: 'Noto Sans JP' } });
    void client.createPresentation('empty', 'Synthetic', { setup: { design_preset: 'none' } });
    const outline = { title: 'Synthetic', subtitle: '', period: '', source: 'Synthetic', sections: [] };
    void client.createReport('outline', outline, { setup: { design_preset: 'pop' } }).then(({ session: made, issues }) => [made.revision, issues.length]);
    void client.generateReport('model', { prompt: 'Synthetic', slide_count: 3, design_preset: 'pop', language: 'ja' }).then(({ provenance }) => provenance.model);
    // @ts-expect-error a report has no plain design to ask for
    void client.createReport('outline', outline, { setup: { design_preset: 'none' } });
    const positioned: Promise<GraphSpec> = client.layoutGraph({ version: 1, title: 'Synthetic', nodes: [{ id: 'node', label: 'Node' }], columns: 2 });
    const arranged: Promise<GraphSpec> = client.layoutGraph({ version: 1, title: 'Synthetic', direction: 'down', nodes: [{ id: 'node', label: 'Node', group: 'zone' }], groups: [{ id: 'zone', label: 'Zone' }] });
    const again: Promise<GraphSpec> = client.transformGraph(graph, [{ op: 'arrange', direction: 'right' }]);
    void [initial, positioned, arranged, again];
    // @ts-expect-error the frame of a group follows from its nodes
    client.layoutGraph({ version: 1, title: 'Synthetic', nodes: [{ id: 'node', label: 'Node' }], groups: [{ id: 'zone', label: 'Zone', x: 0 }] });
    // @ts-expect-error coordinate-free input must not accept explicit coordinates
    client.layoutGraph({ version: 1, title: 'Synthetic', nodes: [{ id: 'node', label: 'Node', x: 0, y: 0 }] });
    // @ts-expect-error rich content has only one source
    session.setRichText('slide-1', { id: 'text', text: 'Duplicate', paragraphs: [] });
    // @ts-expect-error block variants are explicit
    session.composeSlide('slide-1', { id: 'content', spec: { title: 'Synthetic', blocks: [{ kind: 'unknown' }] } });
    graph.nodes[0].label_fit = 'shrink';
    graph.nodes.push({ ...graph.nodes[0], label_fit: 'wrap' });
    const creation: Promise<GraphCreation> = client.createGraph({ id: 'graph', spec: graph, include_diagnostics: true });
    const bare: Promise<Element> = client.createGraph({ id: 'graph', spec: graph });
    const explicitBare: Promise<Element> = client.createGraph({ id: 'graph', spec: graph, include_diagnostics: false });
    declare const include_diagnostics: boolean;
    const dynamic: Promise<Element | GraphCreation> = client.createGraph({ id: 'graph', spec: graph, include_diagnostics });
    const snapshot: GraphDiagnosticsSnapshot | null = session.graphDiagnostics;
    const graphDiagnostics: GraphDiagnostics = { status: 'partial', findings: [{ code: 'GRAPH_NODE_LABEL_WRAPPED', severity: 'info', graph_id: 'graph', entity_id: 'node', element_ids: ['label'], bounds: [0, 0, 100, 40], message: 'Wrapped', lines: 2, font_size: 18, slide_id: 'slide-1' }] };
    void [creation, bare, explicitBare, dynamic, snapshot, graphDiagnostics];
    const edge: GraphEdge = { id: 'edge', source: 'node', target: 'other', route: 'manual', waypoints: [[400, 200]], stroke_width: 4, label_color: '@accent2', label_font_size: 20, source_offset: -0.25, target_offset: 0.25, label_placement: { position: 0.3, side: 'below', offset: 12 }, badge: { number: 7, position: 0.7, size: 28, font_size: 14, fill: '@lt1', color: '@dk1' } };
    const group: GraphGroup = { id: 'group', label: 'Group', ...frame, padding: 16, header_height: 64, header_font_size: 24, header_color: '@accent2' };
    const visual: VisualStyle = { connection_sites: [{ x: 1, y: 0.25, angle: 0 }] };
    graph.edges = [edge, { ...edge, stroke_width: null, label_color: null, label_font_size: null, source_offset: null, target_offset: null, label_placement: null, badge: null }];
    graph.groups = [group, { ...group, padding: null, header_height: null, header_font_size: null, header_color: null }];
    results.push(session.addElements('slide-1', [{ type: 'connector', id: 'edge', ...frame, ...connector, visual }]));
    results.push(session.addElements('slide-1', [{ type: 'chart', id: 'chart', ...frame, kind: 'bar', categories: ['A', 'B'], series: [{ name: 'Without a color', values: [1, 2] }], options: { style: { text_size: 18, highlight: [1], series_title: false } } }]));
    results.push(session.updateChart('slide-1', { id: 'chart', options: { style: { highlight: [] } } }, options));
    // @ts-expect-error highlighted categories are given by their position
    session.updateChart('slide-1', { id: 'chart', options: { style: { highlight: ['B'] } } });
    const part: PartSpec = { version: 1, preset: 'synthetic', title: 'Synthetic', data: { kind: 'diagram', graph }, layout: { ...frame, show_title: false } };
    const matrix: PartSpec = { ...part, data: { kind: 'matrix', corner_label: 'Criterion', rows: ['A', 'B'], columns: ['C', 'D'], cells: [['a', 'b'], ['c', 'd']] } };
    const panels: PartSpec = { version: 1, preset: 'contrast/panels', title: 'Synthetic', data: { kind: 'comparison_panels', transition: true, panels: [{ label: 'Before', body_size: 18, items: [{ text: 'Separate', icon: { base64: 'synthetic', mime_type: 'image/png' } }] }, { label: 'After', items: [{ text: 'Shared' }] }] } };
    results.push(session.addPart('slide-1', { id: 'panels', spec: panels }));
    const icon = { base64: 'synthetic', mime_type: 'image/png' as const, alt: 'Synthetic' };
    const briefing: PartSpec[] = [
      { version: 1, preset: 'list-horizontal/icon-cards', title: '', data: { kind: 'icon_cards', columns: 2, numbered: true, body_size: 16, message: { text: 'Synthetic', detail: 'Detail', fill: '@dk1', color: 'D9F0A3' }, cards: [{ label: 'A', caption: 'a', detail: 'Detail', points: ['One'], tag: 'Tag', icon, accent: '@accent2' }, { label: 'B' }] } },
      { version: 1, preset: 'list/icon-rows', title: '', data: { kind: 'icon_rows', boxed: true, rows: [{ label: 'A', detail: 'Detail', icon, accent: null }, { label: 'B' }], message: null } },
      { version: 1, preset: 'before-after/shift', title: '', data: { kind: 'shift_rows', from_label: 'Today', to_label: 'Next', accent: '@accent1', rows: [{ from: 'A', to: 'B', caption: 'b', detail: 'Detail' }, { from: 'C', to: 'D' }] } },
      { version: 1, preset: 'flow/cards', title: '', data: { kind: 'step_cards', step_label: 'STEP', steps: [{ label: 'A', detail: 'Detail', points: ['One'], outcome: 'Outcome', image: icon, icon }, { label: 'B', image: null }] } },
      { version: 1, preset: 'list/agenda', title: '', data: { kind: 'agenda', accent: '@dk1', items: [{ label: 'A', detail: 'Detail', meta: '10 min' }, { label: 'B' }] } },
    ];
    for (const spec of briefing) results.push(session.addPart('slide-1', { id: spec.preset, spec }));
    const managed: AuthoringOperation[] = [
      { op: 'set_surface', slide_id: 'slide-1', ids: ['shape'], surface: { fill: '225566', opacity: null, gradient: null } },
      { op: 'set_effects', slide_id: 'slide-1', ids: ['shape'], effects: { glow: null, soft_edge: 2 } },
      { op: 'set_text_padding', slide_id: 'slide-1', ids: ['text'], padding: null },
      { op: 'update_notes', slide_id: 'slide-1', notes: 'Synthetic notes' },
      { op: 'set_table_headers', slide_id: 'slide-1', element_id: 'table', policy: 'first_row' },
      { op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture', metadata: { description: 'Synthetic image', decorative: false } },
      { op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture', metadata: null },
      { op: 'add_part', slide_id: 'slide-1', id: 'part', spec: matrix },
      { op: 'update_part', slide_id: 'slide-1', id: 'part', spec: part },
      { op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec: graph, layout: { ...frame, show_title: false } },
      { op: 'add_graph', slide_id: 'slide-1', id: 'graph-default', spec: graph },
      { op: 'add_graph', slide_id: 'slide-1', id: 'graph-null', spec: graph, layout: null },
      { op: 'update_graph', slide_id: 'slide-1', id: 'graph', spec: graph },
    ];
    results.push(session.applyOperations(managed, options), session.addPart('slide-1', { id: 'part', spec: part }),
      session.updatePart('slide-1', { id: 'part', spec: part }), session.addGraph('slide-1', { id: 'graph', spec: graph }),
      session.updateGraph('slide-1', { id: 'graph', spec: graph }),
      session.editTable('slide-1', { id: 'table', operations: [{ op: 'replace_format', format: {} }, { op: 'update_format', format: { column_widths: null, cells: [] } }] }));
    const authoring: GuidedAuthoring = { headline_style: 'keyword', slide_limit: 128, ledger_notes: 'summary' };
    const noteModes: GuidedAuthoring['ledger_notes'][] = ['full', 'summary', 'none', null, undefined];
    const record: GuidedRecord | null | undefined = source.guided_record;
    const diagnosticLevels: PreflightFinding['severity'][] = ['info', 'warning', 'error'];
    const previewOptions: PreviewOptions = { format: 'jpeg', overflow: 'shrink', max_dimension: 1280 };
    const strictOptions: PreviewOptions = { format: 'png', overflow: 'error' };
    const jpeg: PreviewImage = { base64: '', mime_type: 'image/jpeg', width: 960, height: 540, byte_length: 0, sha256: '' };
    declare const preview: PresentationPreview;
    const quality: [number, number, boolean] = [preview.requested_max_dimension, preview.actual_max_dimension, preview.quality_reduced];
    edge.label_placement = { position: 0.5, on_overlap: 'error' };
    const recommendation: Pick<PartPreset, 'recommended' | 'use_when' | 'avoid_when'> = { recommended: true, use_when: 'Parallel concepts', avoid_when: 'Ordered stages' };
    const legacyRecommendation: typeof recommendation = {};
    void [results, part, authoring, noteModes, record, diagnosticLevels, previewOptions, strictOptions, jpeg, quality, recommendation, legacyRecommendation];
  `);
  assert.deepEqual(diagnostics.map(diagnostic => ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n')), []);
  for (const invalid of [
    "session.applyOperations([{ op: 'set_surface', slide_id: 'slide-1', ids: ['shape'], surface: { fill: null } }]);",
    "session.applyOperations([{ op: 'set_effects', slide_id: 'slide-1', ids: ['shape'], effects: { glow: 'none' } }]);",
    "const invalid: DeliveryChecks['layout_scope'] = 'all_layouts';",
    "session.applyOperations([{ op: 'update_notes', slide_id: 'slide-1', notes: null }]);",
    "session.applyOperations([{ op: 'set_table_headers', slide_id: 'slide-1', element_id: 'table', policy: 'all' }]);",
    "session.applyOperations([{ op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture' }]);",
    "session.applyOperations([{ op: 'set_accessibility', slide_id: 'slide-1', element_id: 'picture', metadata: { unknown: true } }]);",
    "const invalid: GraphNode['label_fit'] = 'truncate';",
    "const invalid: GraphNode['label_fit'] = null;",
    "const invalid: GraphGroup['header_color'] = 123;",
    "const invalid: GraphDiagnostics['status'] = 'approved';",
    "session.graphDiagnostics = null;",
    "const invalid: Promise<Element> = client.createGraph({ id: 'graph', spec: { version: 1, title: '', nodes: [] }, include_diagnostics: true });",
    "const invalid: Promise<GraphCreation> = client.createGraph({ id: 'graph', spec: { version: 1, title: '', nodes: [] } });",
    "declare const flag: boolean; const invalid: Promise<GraphCreation> = client.createGraph({ id: 'graph', spec: { version: 1, title: '', nodes: [] }, include_diagnostics: flag });",
    "const invalid: PartPreset['recommended'] = 'yes';",
    "const invalid: PartPreset['use_when'] = 7;",
    "const invalid: PreviewOptions = { format: 'pdf' };",
    "const invalid: PreviewOptions = { overflow: 'unlimited' };",
    "const invalid: GraphEdge = { id: 'edge', source: 'a', target: 'b', label_placement: { position: 0.5, on_overlap: 'ignore' } };",
    "const invalid: GraphEdge = { id: 'edge', source: 'a', target: 'b', waypoints: null };",
    "const invalid: GraphEdge = { id: 'edge', source: 'a', target: 'b', label_placement: { position: 0.5, side: 'left' } };",
    "const invalid: GraphEdge = { id: 'edge', source: 'a', target: 'b', badge: { number: '7' } };",
    "const invalid: GraphGroup = { id: 'group', label: '', ...frame, padding: '8' };",
    "const invalid: VisualStyle = { connection_sites: null };",
    "const invalid: ConnectorRouting = { points: [[0, 0], [1, 1]], custom: null };",
    "const invalid: PreflightFinding['severity'] = 'approved';",
    "session.applyOperations([{ op: 'replace', path: '/deck', value: {} }]);",
    "session.setTextStyle('slide-1', { ids: ['text'], style: { font_size: 'large' } });",
    "const invalid: GuidedAuthoring = { headline_style: 'freeform' };",
    "const invalid: GuidedAuthoring = { ledger_notes: 'private' };",
    "const invalid: GuidedAuthoring = { ledger_notes: false };",
    "session.addPicture('slide-1', { ...picture, mime_type: 'image/svg+xml' });",
    "session.addPicture('slide-1', { ...picture, fit: 'fill' });",
    "session.applyOperations([{ op: 'add_part', slide_id: 'slide-1', id: 'part', spec: {} }]);",
    "session.applyOperations([{ op: 'add_graph', slide_id: 'slide-1', id: 'graph', spec: { version: 1, title: '', nodes: [] }, layout: { ...frame, unknown: true } }]);",
    "session.applyOperations([{ op: 'update_graph', slide_id: 'slide-1', id: 'graph', spec: { version: 1, title: '', nodes: [] }, layout: frame }]);",
    "session.applyOperations([{ op: 'add_part', slide_id: 'slide-1', id: 'part', spec: { version: 1, preset: 'matrix', title: '', data: { kind: 'matrix', rows: [], columns: [], cells: [], corner_label: 1 } } }]);",
    "session.addGraph('slide-1', { id: 'graph', spec: { version: 1, title: '', nodes: [] }, layout: frame });",
  ]) assert.ok(check(invalid).length > 0, invalid);
});

test('master import SDK forwards guarded requests, capacity and one Undo', async () => {
  const document = { id: 'master-import-sdk', revision: 2, hash: 'a'.repeat(64), deck: { slides: [] } };
  const input = { kind: 'potx', base64: 'c3ludGhldGlj', source_sha256: 'b'.repeat(64), mode: 'masters', ids: ['master-1'], prefix: 'imported', name: 'Synthetic master' };
  const inspection = { kind: 'potx', source_sha256: input.source_sha256, width: 1280, height: 720, masters: [], slides: [], warnings: [], office_visual_parity: false };
  const preview = { base_revision: 2, base_hash: document.hash, source_sha256: input.source_sha256, candidate_hash: 'c'.repeat(64), design: {}, master_ids: ['imported-master-1'], layout_ids: [], preview_slides: [], warnings: [], office_visual_parity: false };
  const changed = { ...document, revision: 3, hash: preview.candidate_hash };
  const receipt = { inverse: [], after_hash: changed.hash };
  const calls = [];
  const controller = new AbortController();
  const transport = async (request, options) => {
    calls.push({ request: structuredClone(request), signal: options?.signal });
    if (request.op === 'inspect_master_source') return inspection;
    if (request.expected_revision !== (request.op === 'undo_transaction' ? 3 : 2)) throw new Error('Revision conflict');
    if (request.op !== 'undo_transaction' && request.expected_hash !== document.hash) throw new Error('Hash conflict');
    if (request.op === 'preview_master_import') return preview;
    if (request.op === 'import_masters') return { document: changed, receipt };
    assert.equal(request.op, 'undo_transaction');
    assert.deepEqual(request.receipt, receipt);
    return { document: { ...document, revision: 4 }, receipt: { inverse: [], after_hash: document.hash } };
  };
  const client = new AislideClient(transport, { capacityProfile: 'standard' });
  assert.equal(await client.inspectMasterSource({ kind: input.kind, base64: input.base64 }, { signal: controller.signal }), inspection);
  assert.deepEqual(calls[0].request, { op: 'inspect_master_source', kind: input.kind, base64: input.base64, capacity_profile: 'standard' });
  const session = new DocumentSession(transport, document, { capacityProfile: 'legacy' });
  const before = session.recoveryEnvelope;
  assert.equal(await session.previewMasterImport(input, { signal: controller.signal }), preview);
  assert.deepEqual(session.recoveryEnvelope, before);
  assert.deepEqual(calls[1].request, { op: 'preview_master_import', document, expected_revision: 2, expected_hash: document.hash, input, capacity_profile: 'legacy' });
  assert.deepEqual(await session.importMasters(input, preview.candidate_hash, { signal: controller.signal }), changed);
  assert.deepEqual(calls[2].request, { op: 'import_masters', document, expected_revision: 2, expected_hash: document.hash, input, expected_candidate_hash: preview.candidate_hash, capacity_profile: 'legacy' });
  assert.ok(calls.every(call => call.signal === controller.signal));
  assert.equal(session.recoveryEnvelope.past.length, 1);
  await session.undo();
  assert.equal(session.document.hash, document.hash);
  assert.equal(session.canUndo, false);
  assert.equal(session.canRedo, true);
  const guarded = new DocumentSession(transport, document);
  for (const options of [{ expectedRevision: 1 }, { expectedHash: 'd'.repeat(64) }]) {
    await assert.rejects(() => guarded.previewMasterImport(input, options), /conflict/i);
    await assert.rejects(() => guarded.importMasters(input, preview.candidate_hash, options), /conflict/i);
    assert.deepEqual(guarded.recoveryEnvelope.document, document);
    assert.equal(guarded.canUndo, false);
  }
});

test('master import SDK cancellation and busy guards retain document and history', async () => {
  const document = { id: 'master-import-cancel', revision: 0, hash: 'a'.repeat(64), deck: { slides: [] } };
  const input = { kind: 'pptx', base64: 'c3ludGhldGlj', source_sha256: 'b'.repeat(64), mode: 'slides', ids: ['slide-1'], prefix: 'imported', name: 'Synthetic slide' };
  for (const method of ['inspect', 'preview', 'import']) {
    const controller = new AbortController();
    let calls = 0;
    const transport = async (_request, options) => {
      calls += 1;
      assert.equal(options.signal, controller.signal);
      controller.abort();
      return { document: { ...document, revision: 1, hash: 'c'.repeat(64) }, receipt: { inverse: [] } };
    };
    const client = new AislideClient(transport);
    const session = new DocumentSession(transport, document);
    const before = session.recoveryEnvelope;
    const invoke = () => method === 'inspect' ? client.inspectMasterSource({ kind: input.kind, base64: input.base64 }, { signal: controller.signal })
      : method === 'preview' ? session.previewMasterImport(input, { signal: controller.signal })
        : session.importMasters(input, 'c'.repeat(64), { signal: controller.signal });
    await assert.rejects(invoke, { name: 'AbortError' });
    await assert.rejects(invoke, { name: 'AbortError' });
    assert.equal(calls, 1);
    assert.equal(session.busy, false);
    assert.deepEqual(session.recoveryEnvelope, before);
  }
  let release;
  const pending = new Promise(resolve => { release = resolve; });
  const session = new DocumentSession(() => pending, document);
  const before = session.recoveryEnvelope;
  const reading = session.previewMasterImport(input);
  assert.equal(session.busy, true);
  try {
    await assert.rejects(() => session.previewMasterImport(input), /busy/i);
    await assert.rejects(() => session.importMasters(input, 'c'.repeat(64)), /busy/i);
  } finally { release({ candidate_hash: 'c'.repeat(64) }); await reading; }
  assert.equal(session.busy, false);
  assert.deepEqual(session.recoveryEnvelope, before);
});

test('P1 delivery preparation forwards one guarded snapshot and discards cancelled results', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('delivery-sdk', 'Synthetic delivery');
  const before = session.recoveryEnvelope;
  const input = { preview: 'none', preflight: false, notes: true };
  const prepared = await session.prepareDelivery(input, { expectedRevision: session.revision, expectedHash: session.document.hash });
  assert.deepEqual(prepared.files.map(file => file.kind), ['pptx', 'notes']);
  assert.equal(prepared.manifest.document.hash, before.document.hash);
  assert.deepEqual(session.recoveryEnvelope, before);
  await assert.rejects(() => session.prepareDelivery(input, { expectedRevision: 999 }), /revision|hash/i);
  let calls = 0;
  const cancelled = new AbortController();
  const reader = new DocumentSession(async request => {
    calls += 1;
    assert.equal(request.op, 'prepare_delivery');
    assert.deepEqual(request.options, input);
    assert.equal(request.expected_hash, before.document.hash);
    cancelled.abort();
    return prepared;
  }, before.document);
  await assert.rejects(() => reader.prepareDelivery(input, { signal: cancelled.signal }), { name: 'AbortError' });
  await assert.rejects(() => reader.prepareDelivery(input, { signal: cancelled.signal }), { name: 'AbortError' });
  assert.equal(calls, 1);
  assert.deepEqual(reader.recoveryEnvelope, before);
});

test('P0 SDK preview, diagnostics and revision calls retain state on early and late cancellation', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('cancel-authoring', 'Synthetic cancellation');
  const original = session.recoveryEnvelope;
  const transportCalls = [];
  const controller = new AbortController();
  let late = false;
  const checked = new DocumentSession(async request => {
    transportCalls.push(request);
    if (late) controller.abort();
    return request.op === 'apply_slide_revision' ? { document: { ...session.document, revision: 1 }, receipt: { inverse: [], after_hash: 'candidate' } } : { revision: 0, hash: session.document.hash };
  }, session.document);
  const input = { page_indices: [0], max_dimension: 320 };
  await checked.previewPresentation(input);
  await checked.preflightPresentation({ page_indices: [0] });
  const edits = [{ op: 'replace_text', id: 'sample', text: 'candidate' }];
  await checked.previewSlideRevision('slide-1', edits, { maxDimension: 320, expectedRevision: 0, expectedHash: session.document.hash });
  assert.deepEqual(transportCalls.map(request => request.op), ['preview_presentation', 'preflight_presentation', 'preview_slide_revision']);
  assert.deepEqual(transportCalls[0].options, input);
  assert.equal(transportCalls[2].expected_hash, session.document.hash);
  assert.deepEqual(checked.recoveryEnvelope, original);
  late = true;
  await assert.rejects(() => checked.applySlideRevision('slide-1', edits, { expectedRevision: 0, expectedHash: session.document.hash, candidateHash: 'candidate', signal: controller.signal }), { name: 'AbortError' });
  assert.deepEqual(checked.recoveryEnvelope, original);
  const count = transportCalls.length;
  for (const operation of [
    () => checked.previewPresentation(input, { signal: controller.signal }),
    () => checked.preflightPresentation({}, { signal: controller.signal }),
    () => checked.previewSlideRevision('slide-1', edits, { signal: controller.signal }),
    () => checked.applySlideRevision('slide-1', edits, { expectedRevision: 0, expectedHash: session.document.hash, candidateHash: 'candidate', signal: controller.signal }),
  ]) await assert.rejects(operation, { name: 'AbortError' });
  assert.equal(transportCalls.length, count);
  for (const method of ['previewPresentation', 'preflightPresentation', 'previewSlideRevision']) {
    const cancelled = new AbortController();
    const reader = new DocumentSession(async () => { cancelled.abort(); return {}; }, session.document);
    await assert.rejects(() => method === 'previewSlideRevision' ? reader[method]('slide-1', edits, { signal: cancelled.signal }) : reader[method]({}, { signal: cancelled.signal }), { name: 'AbortError' });
    assert.deepEqual(reader.recoveryEnvelope, original);
  }
});

test('P0 native revision preserves opaque slide XML, shared media and exact Undo', async () => {
  const { unzipSync, zipSync } = await import('fflate');
  const client = new AislideClient(requestCore);
  const authored = await client.createPresentation('opaque-revision-author', 'Synthetic preservation');
  const picture = await client.createAsset({ id: 'shared-picture', mime_type: 'image/svg+xml', size: 64, alt: 'Synthetic rectangle', base64: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="red"/></svg>').toString('base64') });
  await authored.transact([
    { op: 'add', path: '/deck/slides/0/elements/-', value: { type: 'text', id: 'native-label', x: 30, y: 30, width: 500, height: 90, text: 'Before', font_size: 24, color: '000000', bold: false } },
    { op: 'add', path: '/deck/slides/0/elements/-', value: { ...picture, x: 30, y: 160 } },
  ]);
  await authored.editSlides([{ op: 'duplicate', slide_id: 'slide-1', id: 'untouched' }]);
  const parts = unzipSync(Buffer.from((await authored.exportPresentation()).base64, 'base64'));
  const marker = '<p:extLst><p:ext uri="urn:aislide:test:opaque"><check:state xmlns:check="urn:aislide:test:opaque">retain-unknown-xml</check:state></p:ext></p:extLst>';
  parts['ppt/slides/slide1.xml'] = Buffer.from(Buffer.from(parts['ppt/slides/slide1.xml']).toString('utf8').replace('</p:sld>', `${marker}</p:sld>`));
  const original = Buffer.from(zipSync(parts));
  const { session } = await client.openPresentation('opaque-revision', original.toString('base64'));
  const before = session.recoveryEnvelope;
  const slide = session.document.deck.slides[0];
  const text = slide.elements.find(element => element.type === 'text');
  const edits = [{ op: 'replace_text', id: text.id, text: 'After' }];
  const candidate = await session.previewSlideRevision(slide.id, edits, { maxDimension: 320 });
  assert.deepEqual(session.recoveryEnvelope, before);
  await session.applySlideRevision(slide.id, edits, { expectedRevision: candidate.base_revision, expectedHash: candidate.base_hash, candidateHash: candidate.candidate_hash });
  const changed = unzipSync(Buffer.from((await session.exportPresentation()).base64, 'base64'));
  assert.match(Buffer.from(changed['ppt/slides/slide1.xml']).toString('utf8'), /retain-unknown-xml/);
  const preserved = Object.keys(parts).filter(path => path.startsWith('ppt/media/') || path === 'ppt/slides/slide2.xml' || path === 'ppt/slides/_rels/slide2.xml.rels');
  assert.ok(preserved.some(path => path.startsWith('ppt/media/')));
  for (const path of preserved) assert.deepEqual(changed[path], parts[path], path);
  assert.deepEqual(session.document.origin, before.document.origin);
  await session.undo();
  assert.deepEqual(Buffer.from((await session.exportPresentation()).base64, 'base64'), original);
});

test('architecture icon SDK preserves explicit IDs, options, response and cancellation', async () => {
  const requests = [];
  const catalog = { version: 1, release: '2026-09-20', configured: false, message: 'Synthetic not-installed fixture', providers: [], icons: [] };
  const assets = { icons: [{ id: 'aws/test/service', base64: 'synthetic', mime_type: 'image/png', alt: 'Full synthetic service name', width: 512, height: 128 }] };
  const client = new AislideClient(async (request, options) => {
    requests.push({ request, options });
    return request.op === 'architecture_icons' ? catalog : assets;
  });
  const controller = new AbortController();
  const options = { signal: controller.signal };
  assert.equal(await client.architectureIcons(options), catalog);
  const ids = ['aws/test/service', 'azure/test/service'];
  assert.equal(await client.architectureIconAssets(ids, options), assets);
  assert.deepEqual(requests.map(({ request }) => request), [{ op: 'architecture_icons' }, { op: 'architecture_icon_assets', ids }]);
  assert.ok(requests.every(request => request.options === options));
  controller.abort();
  await assert.rejects(() => client.architectureIcons(options), { name: 'AbortError' });
  await assert.rejects(() => client.architectureIconAssets(ids, options), { name: 'AbortError' });
  assert.equal(requests.length, 2);
  const late = new AbortController();
  const lateClient = new AislideClient(async () => { late.abort(); return assets; });
  await assert.rejects(() => lateClient.architectureIconAssets(ids, { signal: late.signal }), { name: 'AbortError' });
});

test('phase6 SDK modern native workflow, exact Undo and masked inspection', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('phase6-sdk', 'Synthetic review');
  const draft = { author_name: 'Offline reviewer', created: '2026-09-19T10:00:00Z', body: [{ runs: [{ text: 'sentinel@example.invalid +1 (202) 555-0147' }] }] };
  await session.modernComment('slide-1', { type: 'create', draft, anchor: { kind: 'unknown' } });
  const source = await session.exportPresentation();
  const { session: opened } = await client.openPresentation('phase6-native', source.base64);
  const thread = opened.document.deck.slides[0].review.modern_threads[0];
  await opened.modernComment('slide-1', { type: 'reply', thread_id: thread.id, draft });
  await opened.modernComment('slide-1', { type: 'set_status', comment_id: thread.id, status: 'closed' });
  await opened.modernComment('slide-1', { type: 'update_body', comment_id: thread.id, body: [{ runs: [{ text: 'Updated synthetic rich body', style: { bold: true } }] }] });
  const { session: reopened } = await client.openPresentation('phase6-reopened', (await opened.exportPresentation()).base64);
  assert.equal(reopened.document.deck.slides[0].review.modern_threads[0].status, 'closed');
  assert.equal(reopened.document.deck.slides[0].review.modern_threads[0].replies.length, 1);
  assert.equal(reopened.document.deck.slides[0].review.modern_threads[0].body[0].runs[0].text, 'Updated synthetic rich body');
  const inspection = await reopened.inspectDocument();
  assert.ok(inspection.candidates.some(candidate => candidate.rule === 'email_candidate'));
  assert.equal(JSON.stringify(inspection).includes('example.invalid'), false);
  assert.equal(JSON.stringify(inspection).includes('555-0147'), false);
  await assert.rejects(() => reopened.exportCleanCopy({ new_document_id: 'no-pii-delete', categories: ['email_candidate'], confirmed: true }));
  await opened.undo(); await opened.undo(); await opened.undo();
  assert.equal((await opened.exportPresentation()).base64, source.base64);
  await opened.transact([{ op: 'add', path: '/deck/slides/0/elements/-', value: { type: 'table', id: 'headers', x: 40, y: 40, width: 700, height: 200, rows: [['', 'Column'], ['Row', 'Value']], font_size: 20 } }]);
  await opened.setTableHeaders('slide-1', 'headers', 'both');
  assert.ok((await opened.checkAccessibility()).issues.some(issue => issue.code === 'table_declared_header_empty' && issue.repair_target === 'table_headers'));
  const { session: headers } = await client.openPresentation('phase6-headers', (await opened.exportPresentation()).base64);
  assert.equal(headers.document.deck.slides[0].review.table_headers.headers, 'both');
});

test('phase6 SDK omitted modern fields preserve unsaved current model rather than stale origin', async () => {
  const client = new AislideClient(requestCore);
  let session = await client.createPresentation('phase6-omission', 'Synthetic omission');
  const draft = { author_name: 'Offline', created: '2026-09-19T10:00:00Z', body: [{ runs: [{ text: 'Initial' }] }] };
  await session.modernComment('slide-1', { type: 'create', draft, anchor: { kind: 'unknown' } });
  for (const native of [false, true]) {
    if (native) ({ session } = await client.openPresentation('phase6-omission-native', (await session.exportPresentation()).base64));
    const id = session.document.deck.slides[0].review.modern_threads[0].id;
    await session.modernComment('slide-1', { type: 'reply', thread_id: id, draft: { ...draft, body: [{ runs: [{ text: 'Unsaved reply' }] }] } });
    await session.modernComment('slide-1', { type: 'set_status', comment_id: id, status: 'closed' });
    const before = session.document;
    const olderClient = session.document.deck;
    delete olderClient.slides[0].review.modern_threads;
    olderClient.title = 'Older client unrelated edit';
    await session.replaceDeck(olderClient);
    assert.deepEqual(session.document.deck.slides[0].review.modern_threads, before.deck.slides[0].review.modern_threads);
    await session.undo();
    assert.equal(session.document.hash, before.hash);
    const explicit = session.document.deck;
    explicit.slides[0].review.modern_threads = [];
    await session.replaceDeck(explicit);
    assert.deepEqual(session.document.deck.slides[0].review.modern_threads, []);
    const { session: removed } = await client.openPresentation('phase6-explicit-empty', (await session.exportPresentation()).base64);
    assert.equal(removed.document.deck.slides[0].review?.modern_threads?.length ?? 0, 0);
    await session.undo();
    assert.equal(session.document.hash, before.hash);
  }
});

test('phase6 SDK authored modern metadata cannot be forged by raw transactions', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('phase6-metadata', 'Synthetic metadata');
  await session.modernComment('slide-1', { type: 'create', anchor: { kind: 'unknown' }, draft: { author_name: 'Offline original', created: '2026-09-19T10:00:00Z', body: [{ runs: [{ text: 'Original' }] }] } });
  const original = session.document;
  for (const [path, value] of [['/author/name', 'Forged'], ['/created', '2026-09-19T11:00:00Z'], ['/anchor', { kind: 'preserved' }]]) {
    await assert.rejects(() => session.transact([{ op: 'replace', path: '/deck/slides/0/review/modern_threads/0' + path, value }]));
    assert.equal(session.document.hash, original.hash);
  }
});

test('SDK charts may leave out colors and get the look, while plain charts stay plain', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('chart-look-sdk', 'Synthetic look', { setup: { design_preset: 'none' } });
  const chart = { type: 'chart', x: 60, y: 60, width: 640, height: 448, kind: 'column', categories: ['North', 'East'], series: [{ name: 'Sales (units)', values: [3, 5] }] };
  const find = (from, id) => from.document.deck.slides[0].elements.find(element => element.id === id);
  await session.addElements('slide-1', [{ ...chart, id: 'new' }]);
  await session.transact([{ op: 'add', path: '/deck/slides/0/elements/-', value: { ...chart, id: 'plain' } }]);
  assert.deepEqual(['new', 'plain'].map(id => [find(session, id).series[0].color, find(session, id).options?.style]), [['@accent1', { text_size: 16 }], ['@accent1', undefined]]);
  const before = session.document;
  await session.updateChart('slide-1', { id: 'new', options: { style: { highlight: [1] } } });
  await session.updateChart('slide-1', { id: 'plain', categories: ['West', 'South'] });
  const { session: reopened } = await client.openPresentation('chart-look-reopened', (await session.exportPresentation()).base64);
  assert.deepEqual([find(reopened, 'new').options.style, find(reopened, 'plain').options?.style, find(reopened, 'plain').categories], [{ text_size: 16, highlight: [1] }, undefined, ['West', 'South']]);
  const preview = await client.renderElementPreview(find(reopened, 'new'));
  assert.ok(preview.svg.includes('Sales (units)') && preview.svg.includes('North'));
  await session.undo(); await session.undo();
  assert.equal(session.document.hash, before.hash);
});

test('phase3 SDK projection and WordArt previews preserve native state and exact Undo', async () => {
  const client = new AislideClient(requestCore);
  const authored = await client.createPresentation('phase3-sdk', 'Synthetic statistics');
  const element = { type: 'chart', id: 'statistics', x: 30, y: 30, width: 800, height: 450, kind: 'line', categories: ['1','2','3'], series: [{ name: 'Measured', values: [3,5,7], color: '087F73', trendline: { kind: 'linear', forward: 1 }, error_bars: { kind: 'fixed_value', value: 1 } }] };
  await authored.transact([{ op: 'add', path: '/deck/slides/0/elements/-', value: element }]);
  const source = await authored.exportPresentation();
  const { session } = await client.openPresentation('phase3-opened', source.base64);
  const before = session.document;
  const { kind, categories, series, options } = element;
  const projection = await client.computeChartPresentation({ kind, categories, series, options });
  assert.ok(Math.abs(projection.series[0].trend.points.at(-1).y - 9) < 1e-10);
  const preview = await client.renderElementPreview(element);
  assert.ok(preview.svg.includes('stroke-dasharray'));
  assert.deepEqual(session.document, before);
  assert.equal(session.canUndo, false);
  assert.equal((await session.exportPresentation()).base64, source.base64);
  await session.transact([{ op: 'replace', path: '/deck/slides/0/elements/0/series/0/trendline/kind', value: 'exponential' }]);
  const copied = await session.copyFormat('slide-1', { id: 'statistics' });
  assert.ok(copied);
  const { session: reopened } = await client.openPresentation('phase3-edited', (await session.exportPresentation()).base64);
  assert.deepEqual(reopened.document.deck.slides[0].elements[0].series[0].values, [3,5,7]);
  await session.undo();
  assert.equal((await session.exportPresentation()).base64, source.base64);
  const wordart = { type: 'text', id: 'wordart', x: 30, y: 30, width: 500, height: 200, text: 'office affinity', font_size: 40, color: '087F73', bold: false, visual: { text_warp: 'arch_down' } };
  assert.ok((await client.renderElementPreview(wordart)).warnings.some(warning => warning.code === 'WORDART_APPROXIMATION'));
  const cancelled = new AbortController(); cancelled.abort();
  await assert.rejects(client.renderElementPreview(wordart, undefined, { signal: cancelled.signal }), /cancel/i);
});

test('G25 G27 SDK rich notes and auxiliary masters survive native reopen and exact Undo', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('native-notes-sdk', 'Synthetic notes');
  const original = await session.exportPresentation();
  const { session: opened } = await client.openPresentation('native-notes-opened', original.base64);
  await opened.updateRichNotes('slide-1', [{ runs: [{ text: 'Rich ', style: { bold: true } }, { text: 'notes', style: { italic: true } }] }], { expectedRevision: 0 });
  assert.equal(opened.document.deck.slides[0].notes, 'Rich notes');
  await assert.rejects(() => opened.updateRichNotes('slide-1', [], { expectedRevision: 0 }), /revision/i);
  const { session: reopened } = await client.openPresentation('native-notes-reopened', (await opened.exportPresentation()).base64);
  assert.equal(reopened.document.deck.slides[0].notes_paragraphs[0].runs[0].style.bold, true);
  await opened.undo();
  assert.equal((await opened.exportPresentation()).base64, original.base64);
  const auxiliary = opened.document.deck.auxiliary_design;
  auxiliary.handout_master = { name: 'Handout', background: '@lt1', theme: (await requestCore({ op: 'design_defaults' })).theme, elements: [] };
  await opened.updateAuxiliaryDesign(auxiliary);
  const { session: master } = await client.openPresentation('native-master-reopened', (await opened.exportPresentation()).base64);
  assert.equal(master.document.deck.auxiliary_design.handout_master.name, 'Handout');
  await opened.undo();
  assert.equal((await opened.exportPresentation()).base64, original.base64);
  await opened.updateRichNotes('slide-1', [{ runs: [{ text: 'retained', field: { id: '00112233-4455-6677-8899-aabbccddeeff', kind: 'datetime13' } }] }]);
  const { session: timed } = await client.openPresentation('native-time', (await opened.exportPresentation()).base64);
  await timed.refreshFields('2026-09-18');
  assert.ok(timed.fieldWarnings.some(warning => warning.includes('reference time required')));
  await timed.refreshFields('2026-09-18', { referenceTime: '16:28:34', locale: 'en-US' });
  assert.equal(timed.document.deck.slides[0].notes, '4:28:34 PM');
  assert.deepEqual(timed.fieldWarnings, []);
});

test('G23 G25 SDK master themes and fields are native undoable and reject stale revisions', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('design-field-sdk', 'Synthetic design field', { setup: { design_preset: 'none' } });
  const original = await session.exportPresentation();
  const { session: opened } = await client.openPresentation('opened-design-field', original.base64);
  await opened.setDesignField({ master_id: 'master-1', kind: 'slide_number', reference_date: '2026-09-18' }, { expectedRevision: 0 });
  assert.ok(opened.document.deck.slides[0].elements.some(element => element.text === '1' && element.format?.placeholder?.kind === 'slide_number'));
  await assert.rejects(() => opened.setMasterTheme('master-1', null, { expectedRevision: 0 }), /revision/i);
  await opened.undo();
  assert.equal((await opened.exportPresentation()).base64, original.base64);
  const theme = (await requestCore({ op: 'design_defaults' })).theme;
  theme.fonts.minor = 'Courier New';
  await opened.setMasterTheme('master-1', theme);
  const { session: reopened } = await client.openPresentation('reopened-design-field', (await opened.exportPresentation()).base64);
  assert.equal(reopened.document.deck.design.theme.fonts.minor, 'Courier New');
  await opened.undo();
  assert.equal((await opened.exportPresentation()).base64, original.base64);
});

test('G23 G25 SDK typed transforms preserve the session on early and late cancellation', async () => {
  for (const [method, args] of [['setMasterTheme', ['master', null]], ['setDesignField', [{ master_id: 'master', kind: 'date', reference_date: '2026-09-18' }]]]) {
    const before = { id: 'cancel-design', revision: 0, hash: 'before', deck: { slides: [] } };
    let calls = 0; let finish;
    const session = new DocumentSession(async () => { calls += 1; return new Promise(resolve => { finish = resolve; }); }, before);
    const early = new AbortController(); early.abort();
    await assert.rejects(() => session[method](...args, { signal: early.signal }), /cancelled/i);
    assert.equal(calls, 0);
    const late = new AbortController(); const pending = session[method](...args, { signal: late.signal });
    const rejected = assert.rejects(pending, /cancelled/i); late.abort(); finish(before.deck); await rejected;
    assert.equal(calls, 1); assert.deepEqual(session.document, before); assert.equal(session.canUndo, false);
  }
});

test('a stateless SDK helper forwards complete typed input and respects early and late cancellation', async () => {
  const input = { element: { type: 'polygon', visual: { opacity: 0.5 } }, path: { commands: [{ op: 'close' }] } };
  let calls = 0; let finish;
  const client = new AislideClient(async request => { calls += 1; assert.deepEqual(request, { ...input, op: 'edit_vector' }); return new Promise(resolveReply => { finish = resolveReply; }); });
  const early = new AbortController(); early.abort();
  await assert.rejects(() => client.editVector(input, { signal: early.signal }), /cancelled/i);
  assert.equal(calls, 0);
  const late = new AbortController(); const pending = client.editVector(input, { signal: late.signal });
  const rejected = assert.rejects(pending, /cancelled/i); late.abort(); finish(input.element); await rejected;
  assert.equal(calls, 1);
  const normal = client.editVector(input); finish(input.element);
  assert.deepEqual(await normal, input.element);
});

test('cell-path layout option forwards preserveFreeform only when explicitly supplied', async () => {
  for (const preserveFreeform of [undefined, false, true]) {
    const calls = [];
    const before = { id: 'layout-test', revision: 0, hash: 'before', deck: { slides: [] } };
    const session = new DocumentSession(async request => { calls.push(request); return request.op === 'assign_layout' ? before.deck : { document: before, receipt: null }; }, before);
    await session.assignLayout('slide', 'layout', { expectedRevision: 0, preserveFreeform });
    assert.deepEqual(calls[0], { op: 'assign_layout', deck: before.deck, slide_id: 'slide', layout_id: 'layout', ...(preserveFreeform === undefined ? {} : { preserve_freeform: preserveFreeform }) });
  }
});

test('static export and verified recovery SDK preserve source and start empty history', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('output-recovery-sdk', 'Output recovery');
  await addObject(session, 'slide-1', { id: 'text', kind: 'text' });
  const before = session.document;
  for (const format of ['pdf', 'png', 'jpeg']) {
    const result = await session.exportStatic({ format, scale: 0.5 });
    assert.equal(result.files.length, 1);
    assert.ok(Buffer.from(result.files[0].base64, 'base64').length > 10);
    assert.equal(result.pdf_text_outlined, format === 'pdf');
    assert.equal(result.pdf_searchable_text, format === 'pdf');
    assert.equal(result.pdf_selectable_text, format === 'pdf');
    assert.equal(result.pdf_tagged, format === 'pdf');
    assert.equal(result.pdf_semantic_overlay, format === 'pdf');
    assert.equal(result.pdf_editable_text, false);
    assert.equal(result.pdf_ua_certified, false);
    assert.equal(result.office_parity_verified, false);
  }
  assert.deepEqual(session.document, before);
  assert.equal(session.canUndo, true);
  const verified = await client.verifyRecovery(before);
  assert.deepEqual(verified, before);
  assert.ok(Object.isFrozen(verified));
  assert.ok(Object.isFrozen(verified.deck.slides[0].elements[0]));
  const recovered = await client.recoverPresentation(before);
  assert.equal(recovered.canUndo, false);
  assert.equal(recovered.canRedo, false);
  assert.equal(recovered.document.hash, before.hash);
  await assert.rejects(() => client.verifyRecovery({ ...before, hash: '0'.repeat(64) }), /transaction|hash/i);
  for (const method of ['exportStatic', 'verifyRecovery']) {
    let calls = 0; let finish;
    const transport = async () => { calls += 1; return new Promise(resolveReply => { finish = resolveReply; }); };
    const target = method === 'exportStatic' ? new DocumentSession(transport, before) : new AislideClient(transport);
    const input = method === 'exportStatic' ? {} : before;
    const early = new AbortController(); early.abort();
    await assert.rejects(() => target[method](input, { signal: early.signal }), /cancelled/i);
    assert.equal(calls, 0);
    const late = new AbortController(); const pending = target[method](input, { signal: late.signal });
    const rejected = assert.rejects(pending, /cancelled/i); late.abort(); finish(before); await rejected;
    assert.equal(calls, 1);
  }
});

test('expanded authoring SDK routes all operations without hidden calls and rejects early/late aborts', async () => {
  const document = { id: 'synthetic', revision: 0, hash: 'original', deck: { slides: [] } };
  const invocations = [
    ['replaceText', [{ search: { query: 'alpha' }, replacement: 'beta', replace_all: true }], 'replace_text'],
    ['replaceFont', ['Old', 'New'], 'replace_font'],
    ['formatText', ['slide', { id: 'text', start: 0, end: 1, style: { bold: true } }], 'format_text'],
    ['replaceTextContent', ['slide', { id: 'text', text: 'beta' }], 'replace_text_content'],
    ['updateParagraphs', ['slide', { id: 'text', paragraphs: [] }], 'update_paragraphs'],
    ['editTable', ['slide', { id: 'table', operations: [{ op: 'split', row: 0, column: 0 }] }], 'edit_table'],
    ['resizeCanvas', [{ width: 1600, height: 900, mode: 'scale' }], 'resize_canvas'],
    ['applyImageEdit', ['slide', { id: 'image', image: { base64: '', mime_type: 'image/png', width: 1, height: 1 } }], 'apply_image_edit'],
    ['editSelection', ['slide', { op: 'translate', ids: ['text'], dx: 1, dy: 0 }], 'edit_selection'],
  ];
  for (const [method, args, op] of invocations) {
    let calls = 0;
    let finish;
    const session = new DocumentSession(async (request) => {
      calls += 1;
      assert.equal(request.op, op);
      assert.equal(request.expected_revision, 0);
      assert.equal(request.document.hash, 'original');
      return new Promise((resolveReply) => { finish = resolveReply; });
    }, document);
    const early = new AbortController(); early.abort();
    await assert.rejects(() => session[method](...args, { signal: early.signal }), /cancelled/i);
    assert.equal(calls, 0);
    await assert.rejects(() => session[method](...args, { expectedRevision: 7 }), /Revision conflict/);
    assert.equal(calls, 0);
    const late = new AbortController();
    const pending = session[method](...args, { signal: late.signal });
    const rejected = assert.rejects(pending, /cancelled/i);
    late.abort();
    const transaction = { document: { ...document, revision: 1, hash: 'candidate' }, receipt: { inverse: [] } };
    finish(op === 'edit_selection' ? { transaction, clipboard: null, effects: {} } : transaction);
    await rejected;
    assert.equal(calls, 1);
    assert.deepEqual(session.document, document);
    assert.equal(session.canUndo, false);
    assert.equal(session.busy, false);
  }
  for (const [method, args] of [['authoringCapabilities', []], ['searchText', [{}, { query: 'x' }]], ['editImage', [{ base64: '', mime_type: 'image/png', params: {} }]], ['importTemplate', ['new', { kind: 'thmx', base64: '' }]]]) {
    let calls = 0; let finish;
    const client = new AislideClient(async () => { calls += 1; return new Promise((resolveReply) => { finish = resolveReply; }); });
    const early = new AbortController(); early.abort();
    await assert.rejects(() => client[method](...args, { signal: early.signal }), /cancelled/i);
    assert.equal(calls, 0);
    const late = new AbortController(); const pending = client[method](...args, { signal: late.signal });
    const rejected = assert.rejects(pending, /cancelled/i); late.abort(); finish(document);
    await rejected; assert.equal(calls, 1);
  }
});

test('expanded authoring SDK integrates rich, notes, selection, table, images, canvas and templates', async () => {
  const client = new AislideClient(requestCore);
  const capabilities = await client.authoringCapabilities();
  assert.equal(capabilities.limits.request_bytes, 96 * 1024 * 1024);
  assert.equal(capabilities.capacity_profiles.legacy.request_bytes, 4 * 1024 * 1024);
  assert.equal(capabilities.limits.canvas_max, 4096);
  const session = await client.createPresentation('expanded-sdk', 'Synthetic authoring');
  await addObject(session, 'slide-1', { id: 'text', kind: 'text' });
  await session.replaceTextContent('slide-1', { id: 'text', text: 'Alpha Beta' });
  await session.transact([{ op: 'replace', path: '/deck/slides/0/notes', value: 'Needle' }]);
  const found = await session.searchText({ query: 'Needle', include_notes: true });
  assert.equal(found.matches.length, 1);
  assert.equal(found.truncated, false);
  await session.replaceText({ search: { query: 'Needle', include_notes: true }, replacement: 'Replaced', replace_all: true });
  assert.equal(session.document.deck.slides[0].notes, 'Replaced');
  await session.formatText('slide-1', { id: 'text', start: 0, end: 5, style: { bold: true } });
  await session.replaceTextContent('slide-1', { id: 'text', text: 'Alpha Gamma' });
  assert.equal(session.document.deck.slides[0].elements[0].format.paragraphs[0].runs[0].style.bold, true);
  await session.updateParagraphs('slide-1', { id: 'text', paragraphs: [{ runs: [{ text: 'Hello', style: { italic: true } }] }] });
  const beforeCopy = session.document;
  const copied = await session.editSelection('slide-1', { op: 'copy', ids: ['text'], format: 'keep_source_formatting' });
  assert.deepEqual(session.document, beforeCopy);
  await session.editSelection('slide-1', { op: 'paste', id_prefix: 'copy', dx: 0, dy: 0 }, { clipboard: copied.clipboard });
  assert.equal(session.document.deck.slides[0].elements.length, 2);
  await session.undo(); assert.equal(session.document.hash, beforeCopy.hash);
  await addObject(session, 'slide-1', { id: 'table', kind: 'table', rows: 2, columns: 2 });
  await session.editTable('slide-1', { id: 'table', operations: [{ op: 'insert_row', index: 1, values: ['', ''] }, { op: 'merge', region: { row: 1, column: 0, row_span: 1, col_span: 2 } }] });
  const beforeInvalid = session.document;
  await assert.rejects(() => session.editTable('slide-1', { id: 'table', operations: [{ op: 'remove_column', index: 1 }] }), /merge/i);
  assert.deepEqual(session.document, beforeInvalid);
  await session.undo();
  await session.resizeCanvas({ width: 1600, height: 900, mode: 'keep' });
  assert.equal(session.document.deck.width, 1600);
  for (const kind of ['potx', 'thmx']) {
    const exported = await session.exportTemplate(kind);
    assert.equal(exported.filename, `template.${kind}`);
    const opened = await client.importTemplate(`template-${kind}`, { kind, base64: exported.base64 });
    assert.equal(opened.revision, 0);
    // A theme that names every color by its value is shown as it is; a presentation says how it was opened.
    assert.deepEqual(opened.importWarnings.map((warning) => warning.split('.')[0]), kind === 'thmx' ? [] : ['Opened from standard PPTX XML']);
    const beforeTemplate = session.document;
    if (kind === 'potx') {
      const inspection = await client.inspectTemplate({ kind, base64: exported.base64 }, { capacityProfile: 'standard' });
      assert.equal(inspection.sample_slide_count, 1);
      assert.equal(inspection.office_visual_parity, false);
      const options = { include_sample_slides: false, layout_ids: [inspection.layouts[0].id], source_sha256: inspection.source_sha256, strip_sections: true };
      const selected = await client.importTemplate('selected-template', { kind, base64: exported.base64, options });
      assert.equal(selected.revision, 0);
      assert.equal(selected.document.deck.slides.length, 1);
      assert.equal(selected.document.deck.slides[0].elements.length, 0);
      assert.equal(selected.document.deck.design.layouts.length, 1);
      await assert.rejects(client.importTemplate('stale-template', { kind, base64: exported.base64, options: { ...options, source_sha256: '0'.repeat(64) } }), /source|hash|SHA/i);
    } else {
      await assert.rejects(client.importTemplate('invalid-selection', { kind, base64: exported.base64, options: { include_sample_slides: false } }), /only to POTX/);
    }
    assert.deepEqual(session.document, beforeTemplate);
  }
  await session.addAsset('slide-1', { id: 'image', base64: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="2" height="2"><rect width="2" height="2" fill="red"/></svg>').toString('base64'), mime_type: 'image/svg+xml', alt: 'Synthetic image', size: 32 });
  const beforeImage = session.document;
  const picture = beforeImage.deck.slides[0].elements.find((element) => element.id === 'image');
  const image = await client.editImage({ base64: picture.base64, mime_type: picture.mime_type, params: { grayscale: true, resize_longest_side: 8, format: { kind: 'jpeg', quality: 80, matte: [255, 255, 255] } } });
  assert.equal(image.mime_type, 'image/jpeg');
  assert.deepEqual(session.document, beforeImage);
  await session.applyImageEdit('slide-1', { id: 'image', image });
  assert.equal(session.document.deck.slides[0].elements.find((element) => element.id === 'image').width, picture.width);
  await session.undo(); assert.equal(session.document.hash, beforeImage.hash);
});

test('issue71 SDK searchText lists a prefix with truncated while replaceText keeps replace_all strict', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('truncated-search', 'Synthetic search');
  await addObject(session, 'slide-1', { id: 'text', kind: 'text' });
  await session.replaceTextContent('slide-1', { id: 'text', text: 'page 1 / 5\npage 2 / 5\npage 3 / 5\npage 4 / 5\npage 5 / 5' });
  const prefix = await session.searchText({ query: ' / 5', max_matches: 3 });
  assert.equal(prefix.truncated, true);
  assert.equal(prefix.matches.length, 3);
  const complete = await session.searchText({ query: ' / 5', max_matches: 5 });
  assert.equal(complete.truncated, false);
  assert.deepEqual(complete.matches.slice(0, 3), prefix.matches);
  const before = session.document.hash;
  await assert.rejects(() => session.replaceText({ search: { query: ' / 5', max_matches: 3 }, replacement: ' / 6', replace_all: true }), /more than 3 text matches; raise max_matches \(up to 1024\) or narrow the query/);
  assert.equal(session.document.hash, before);
  await session.replaceText({ search: { query: ' / 5', max_matches: 3 }, replacement: ' / 6', selected: prefix.matches });
  assert.equal(session.document.deck.slides[0].elements[0].text, 'page 1 / 6\npage 2 / 6\npage 3 / 6\npage 4 / 5\npage 5 / 5');
});

test('guided SDK profiles create editable documents and reject early or late cancellation', async () => {
  const client = new AislideClient(requestCore);
  assert.equal((await client.bestPracticeProfiles()).profiles.length, 4);
  for (const input of guidedExamples()) {
    assert.equal((await client.bestPracticeGuide(input.profile_id)).language, 'en');
    const result = await client.createGuidedPresentation(`guided-${input.profile_id}`, input);
    assert.equal(result.validation.ready, true);
    assert.equal(result.validation.semantic_truth_verified, false);
    assert.equal(result.session.document.deck.slides.length, input.slides.length);
    const snapshot = result.session.document; snapshot.deck.title = 'Changed copy';
    assert.equal(result.session.document.deck.title, input.title);
    assert.equal(result.session.canUndo, false);
    const saved = await result.session.exportPresentation();
    const opened = await client.openPresentation(`reopen-${input.profile_id}`, saved.base64);
    assert.ok(opened.session.document.parts.every((part) => !part.stale));
  }
  let calls = 0;
  let finish;
  const response = new Promise((resolveReply) => { finish = resolveReply; });
  const delayed = new AislideClient(async () => { calls += 1; return response; });
  const early = new AbortController(); early.abort();
  await assert.rejects(() => delayed.createGuidedPresentation('early', guidedExamples()[0], { signal: early.signal }), /cancelled/i);
  assert.equal(calls, 0);
  const late = new AbortController();
  const pending = delayed.createGuidedPresentation('late', guidedExamples()[0], { signal: late.signal });
  const rejected = assert.rejects(pending, /cancelled/i);
  late.abort(); finish({ document: { version: 1, id: 'late', revision: 0, hash: 'unused' }, validation: { ready: true } });
  await rejected;
  assert.equal(calls, 1);
});

test('proposal SDK forwards the brief, the choice and the guided input, and the core answers without a model', async () => {
  const brief = { version: 1, instruction: '処理境界と異常時の動きを3枚で説明する', language: 'ja', goal: 'explanation', slide_count: 3, keep_order: true, points: [
    { id: 'boundary', label: '検証の順序', relation: 'sequence', items: 3 },
    { id: 'ownership', label: '責任の親子関係', relation: 'hierarchy', items: 4 },
    { id: 'failure', label: '失敗の種類と対応', relation: 'comparison', items: 3 },
  ] };
  const example = structuredClone(guidedExamples().find(input => input.profile_id === 'technical-explainer'));
  const input = { ...example, slides: example.slides.map((slide, index) => ({ ...slide, id: `s${index + 1}` })) };
  const selection = { outline_id: 'overview-first', visuals: Object.fromEntries(input.slides.map(slide => [slide.id, slide.part.preset])), confirmed_by_user: true };

  // Each method is one request that carries its arguments unchanged, with the caller's options.
  const sent = [];
  const recording = new AislideClient(async (request, options) => { sent.push({ request, options }); return { op: request.op }; });
  const options = { signal: new AbortController().signal };
  assert.deepEqual(await recording.proposalGuide(options), { op: 'proposal_guide' });
  await recording.proposePresentation(brief, options);
  await recording.acceptProposal(brief, selection, options);
  await recording.proposalAlignment(brief, selection, input, options);
  assert.deepEqual(sent.map(entry => entry.request), [
    { op: 'proposal_guide' },
    { op: 'propose_presentation', brief },
    { op: 'accept_proposal', brief, selection },
    { op: 'proposal_alignment', brief, selection, input },
  ]);
  assert.ok(sent.every(entry => entry.options === options));
  const cancelled = new AbortController(); cancelled.abort();
  await assert.rejects(() => recording.proposePresentation(brief, { signal: cancelled.signal }), /cancelled/i);
  assert.equal(sent.length, 4, 'a request cancelled before it starts is not sent');

  const client = new AislideClient(requestCore);
  const guide = await client.proposalGuide();
  assert.deepEqual([guide.version, guide.goals.length, guide.relations.length, guide.model_inference, guide.classification_verified, guide.facts_verified], [1, 5, 20, false, false, false]);
  assert.ok(guide.goals.find(goal => goal.id === 'explanation').outlines.some(outline => outline.id === selection.outline_id));
  const proposal = await client.proposePresentation(brief);
  assert.deepEqual([proposal.status, proposal.profile.id, proposal.model_inference, proposal.classification_verified, proposal.facts_verified], ['ready_for_choice', 'technical-explainer', false, false, false]);
  assert.deepEqual(proposal.points.map(point => point.id), ['boundary', 'ownership', 'failure']);
  assert.equal((await client.proposePresentation(brief)).brief_hash, proposal.brief_hash, 'the proposal of a brief is deterministic');
  const plan = await client.acceptProposal(brief, selection);
  assert.deepEqual(plan.slides.map(slide => [slide.id, slide.visual.preset]), input.slides.map(slide => [slide.id, slide.part.preset]));
  assert.deepEqual([plan.brief_hash, plan.confirmed_by_user, plan.facts_verified], [proposal.brief_hash, true, false]);
  await assert.rejects(() => client.acceptProposal(brief, { ...selection, confirmed_by_user: false }), /confirmed_by_user must be true/);
  const alignment = await client.proposalAlignment(brief, selection, input);
  assert.deepEqual([alignment.aligned, alignment.plan_hash, alignment.planned_slides, alignment.supplied_slides], [true, plan.plan_hash, 3, 3]);
  assert.deepEqual([alignment.model_inference, alignment.classification_verified, alignment.facts_verified], [false, false, false]);
  const reordered = await client.proposalAlignment(brief, selection, { ...input, slides: [input.slides[1], input.slides[0], input.slides[2]] });
  assert.deepEqual([reordered.aligned, reordered.order_changed], [false, true]);
  // The plan is what guided creation can build: the input that follows it is ready.
  assert.equal((await client.validateGuidedPresentation(input)).ready, true);
});

test('proposal SDK declarations type the brief, the choice and the flags that stay false', async () => {
  const ts = (await import('typescript')).default;
  const { fileURLToPath } = await import('node:url');
  const filename = fileURLToPath(new URL('../packages/client/proposal-sdk-types.mts', import.meta.url)).replaceAll('\\', '/');
  const preamble = `
    import type { AislideClient, RequestOptions, GuidedInput, ProposalBrief, ProposalSelection, ProposalGuide, PresentationProposal, PresentationPlan, ProposalAlignment,
      ProposalRelation, ProposalGoal } from './index.mjs';
    declare const client: AislideClient;
    declare const guided: GuidedInput;
    declare const proposed: PresentationProposal;
    declare const planned: PresentationPlan;
    declare const aligned: ProposalAlignment;
    const minimal: ProposalBrief = { version: 1, instruction: 'Explain sign-in', language: 'ja' };
    const brief: ProposalBrief = { ...minimal, language: 'en', goal: 'explanation', audience: 'New staff', delivery: 'live', minutes: 20, keep_order: true, exclusions: { charts: true },
      points: [{ id: 'flow', label: 'The sequence', relation: 'sequence', items: 5, evidence: 'source', quantities: false, image: false }, { id: 'open', label: 'Unclassified' }] };
    const selection: ProposalSelection = { outline_id: 'overview-first', visuals: { s1: 'text', s2: 'list/rows' }, omit: ['s3'], confirmed_by_user: true };
    const options: RequestOptions = { signal: new AbortController().signal };
    const guide: Promise<ProposalGuide> = client.proposalGuide(options);
    const proposal: Promise<PresentationProposal> = client.proposePresentation(brief, options);
    const plan: Promise<PresentationPlan> = client.acceptProposal(brief, selection, options);
    const alignment: Promise<ProposalAlignment> = client.proposalAlignment(brief, selection, guided, options);
    declare const guidance: ProposalGuide;
    const flags: [false, false, false, false, false, false, true, false, false, false, false, false, false] = [proposed.model_inference, proposed.classification_verified, proposed.facts_verified,
      planned.model_inference, planned.classification_verified, planned.facts_verified, planned.confirmed_by_user,
      aligned.model_inference, aligned.classification_verified, aligned.facts_verified, guidance.model_inference, guidance.classification_verified, guidance.facts_verified];
    const preset: string | undefined = proposed.points[0].visual?.primary.preset;
    const relation: ProposalRelation | undefined = proposed.points[0].relation;
    const goal: ProposalGoal = planned.goal;
    const overlap: string | undefined = proposed.outlines[0].slides[0].overlaps_point;
    const split: number | undefined = proposed.points[0].visual?.split;
    const heldBack: string | undefined = proposed.points[0].visual?.withheld?.[0].reason;
    const later: string[] | undefined = aligned.added_after_creation;
    const repeated: string[] | undefined = aligned.duplicated;
    void [guide, proposal, plan, alignment, flags, preset, relation, goal, planned.inputs['list/rows'], overlap, split, heldBack, later, repeated];
  `;
  const check = sourceText => {
    const compilerOptions = { noEmit: true, strict: true, skipLibCheck: false, target: ts.ScriptTarget.ES2023, module: ts.ModuleKind.ESNext, moduleResolution: ts.ModuleResolutionKind.Bundler };
    const host = ts.createCompilerHost(compilerOptions);
    const getSourceFile = host.getSourceFile.bind(host);
    host.getSourceFile = (path, languageVersion, onError, shouldCreateNewSourceFile) => path === filename
      ? ts.createSourceFile(filename, sourceText, languageVersion, true)
      : getSourceFile(path, languageVersion, onError, shouldCreateNewSourceFile);
    return ts.getPreEmitDiagnostics(ts.createProgram([filename], compilerOptions, host));
  };
  assert.deepEqual(check(preamble).map(diagnostic => ts.flattenDiagnosticMessageText(diagnostic.messageText, '\n')), []);
  const invalid = [
    "const invalidGoal: ProposalGoal = 'pitch';",
    "const invalidRelation: ProposalRelation = 'list';",
    "const invalidVersion: ProposalBrief = { ...minimal, version: 2 };",
    "const invalidLanguage: ProposalBrief = { ...minimal, language: 'fr' };",
    "const missingInstruction: ProposalBrief = { version: 1, language: 'en' };",
    "const invalidEvidence: ProposalBrief = { ...minimal, points: [{ id: 'a', label: 'A', evidence: 'verified' }] };",
    "const invalidExclusion: ProposalBrief = { ...minimal, exclusions: { tables: true } };",
    "const unconfirmed: ProposalSelection = { outline_id: 'overview-first' };",
    "const invalidVisual: ProposalSelection = { outline_id: 'overview-first', visuals: { s1: 1 }, confirmed_by_user: true };",
    "const inferred: PresentationProposal['model_inference'] = true;",
    "const classified: PresentationProposal['classification_verified'] = true;",
    "const verified: PresentationPlan['facts_verified'] = true;",
    "const alignedVerified: ProposalAlignment['facts_verified'] = true;",
    "const guideClassified: ProposalGuide['classification_verified'] = true;",
    "const unconfirmedPlan: PresentationPlan['confirmed_by_user'] = false;",
    "client.proposePresentation('Explain sign-in');",
    "client.acceptProposal(brief);",
    "client.proposalAlignment(brief, selection);",
  ];
  const diagnostics = check(preamble + invalid.join('\n'));
  let start = preamble.length;
  for (const body of invalid) {
    const end = start + body.length;
    assert.ok(diagnostics.some(diagnostic => diagnostic.file?.fileName === filename && diagnostic.start >= start && diagnostic.start < end), body);
    start = end + 1;
  }
});

test('design tokens and pattern composition share one preset scale through the SDK', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('tokens', 'Synthetic tokens', { setup: { design_preset: 'trust' } });
  const tokens = await client.designTokens(session.document.deck);
  assert.equal(tokens.source, 'preset:trust');
  assert.equal(tokens.scripts.east_asian.language, 'ja-JP');
  await session.composeSlide('slide-1', { id: 'pillars', spec: { title: '\u4e09\u3064\u306e\u67f1', footer: 'Synthetic example', pattern: { id: 'columns/3' }, slots: {
    'column-1': { kind: 'cards', items: [{ label: '\u660e\u78ba\u3055', detail: '1\u679a\u306b1\u30e1\u30c3\u30bb\u30fc\u30b8\u3002' }] },
    'column-2': { kind: 'metric', value: '42%', label: 'Synthetic share' },
    'column-3': { kind: 'text', paragraphs: [{ runs: [{ text: 'Start with the conclusion.' }] }] },
  } } });
  const slide = session.document.deck.slides[0];
  assert.equal(slide.layout_id, 'preset-title-only');
  const title = slide.elements.find((element) => element.id === 'pillars-title');
  assert.equal(title.font_size, tokens.type_scale.title);
  assert.deepEqual([title.format.placeholder.kind, title.format.inherit_layout], ['title', true]);
  assert.ok(tokens.type_scale.display > tokens.type_scale.title);
  assert.equal(tokens.template_version, 2);
  const number = slide.elements.find((element) => element.id === 'pillars-page');
  assert.deepEqual([number.text, number.format.placeholder.kind, number.format.paragraphs[0].runs[0].field.kind], ['1', 'slide_number', 'slidenum']);
  assert.equal(title.format.paragraphs, undefined, 'a text that states no language is Japanese in the file');
  assert.equal(slide.elements.find((element) => element.id === 'pillars-column-3').format.paragraphs[0].runs[0].style.language, 'en-US');
  await assert.rejects(() => session.composeSlide('slide-1', { id: 'again', spec: { title: 'Again', pattern: { id: 'focus/statement' }, slots: { statement: { kind: 'statement', text: 'Synthetic' } } } }), /composed on an empty slide/);
  await session.undo();
  assert.equal(session.document.deck.slides[0].elements.length, 0);
});

test('guided SDK ledger notes expose detached creation records after native reopening', async () => {
  const client = new AislideClient(requestCore);
  for (const mode of ['summary', 'none']) {
    const input = structuredClone(guidedExamples().find(input => input.profile_id === 'technical-explainer'));
    input.authoring = { ledger_notes: mode };
    input.slides[0].speaker_notes = 'Synthetic SDK speaker text comes first.';
    const { session } = await client.createGuidedPresentation(`sdk-notes-${mode}`, input);
    const original = session.document;
    assert.ok(original.deck.slides[0].notes.startsWith(input.slides[0].speaker_notes));
    assert.equal(original.guided_record.version, 1);
    assert.deepEqual(original.guided_record.input.evidence, input.evidence);
    assert.equal(Object.hasOwn(original.guided_record.input.slides[0], 'speaker_notes'), false);
    const detached = session.document;
    detached.guided_record.input.evidence[0].statement = 'Changed outside the session';
    assert.deepEqual(session.document.guided_record, original.guided_record);
    const exported = await session.exportPresentation();
    const reopened = (await client.openPresentation(`sdk-notes-${mode}-reopened`, exported.base64)).session.document;
    assert.deepEqual(reopened.guided_record, original.guided_record);
    assert.equal(reopened.deck.slides[0].notes, original.deck.slides[0].notes);
    assert.ok(reopened.parts.every(part => !part.stale));
    const delivery = await requestCore({ op: 'prepare_delivery', document: original, expected_revision: original.revision, expected_hash: original.hash, options: { preview: 'none', preflight: false, source_report: true } });
    assert.equal(delivery.manifest.privacy.pptx_includes_guided_record, true);
    const sourceFile = delivery.files.find(file => file.kind === 'source_report');
    const sourceReport = JSON.parse(Buffer.from(sourceFile.base64, 'base64').toString('utf8'));
    assert.ok(sourceReport.limitations.some(limitation => limitation.includes('creation record')));
    assert.equal(Object.hasOwn(sourceReport, 'guided_record'), false);
  }
});

test('design preset SDK shares native layouts, preservation, revision guards and undo', async () => {
  const client = new AislideClient(requestCore);
  const presets = await client.designPresets();
  assert.equal(presets.length, 7);
  for (const preset of presets) {
    const session = await client.createPresentation(`preset-${preset.id}`, 'Preset example', { setup: { design_preset: 'none' } });
    const original = session.document;
    await session.applyDesignPreset(preset.id, { expectedRevision: 0 });
    assert.deepEqual(session.document.deck.design.masters.map((master) => master.id), ['preset-master'], 'the unused master of a new deck goes');
    await assert.rejects(() => session.applyDesignPreset(preset.id, { expectedRevision: 0 }), /Revision conflict/);
    await session.undo();
    assert.equal(session.document.hash, original.hash);
    await session.redo();
    await session.assignLayout('slide-1', 'preset-cover');
    await session.editSlides(preset.design.layouts.filter((layout) => layout.id !== 'preset-cover').map((layout) => ({ op: 'insert', id: layout.id, title: layout.name, layout_id: layout.id })));
    const exported = await session.exportPresentation();
    const opened = (await client.openPresentation(`reopen-${preset.id}`, exported.base64)).session;
    assert.equal(opened.document.deck.design.theme.colors.accent1, preset.design.theme.colors.accent1);
    assert.equal(opened.document.deck.slides[0].layout_id, 'preset-cover');
    assert.equal(opened.document.deck.design.layouts.length, 21);
    assert.equal(opened.document.deck.slides.length, 21);
    await opened.applyDesignPreset('minimal');
    assert.equal(opened.document.deck.slides[0].elements.find((entry) => entry.id === 'title').text, 'Presentation title');
  }
});

test('a design preset names the texts for which it has too little room', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('preset-room', 'Room', { setup: { design_preset: 'trust' } });
  await session.applyOperations([{ op: 'compose_slide', slide_id: 'slide-1', id: 'c', spec: { title: '全社の問い合わせ対応を一つの窓口にまとめ、回答までの時間を半分に減らすための三年間の刷新計画と、来年度に必要な体制と費用についてのご説明とお願い', pattern: { id: 'structure/cover' }, slots: { subtitle: { kind: 'text', paragraphs: [{ runs: [{ text: '承認のお願い' }] }] } } } }]);
  const composed = session.document;
  await session.applyDesignPreset('minimal');
  assert.equal(session.renderWarnings, null, 'nothing to say about a preset that has the room');
  await session.undo();
  await session.applyDesignPreset('dynamic');
  const { status, revision, warnings } = session.renderWarnings;
  assert.deepEqual([status, revision, warnings.map(({ code, page_index, element_id }) => [code, page_index, element_id])], ['complete', session.revision, [['PRESET_TEXT_REDUCED', 0, 'c-title']]]);
  await session.undo();
  assert.deepEqual([session.document.hash, session.renderWarnings], [composed.hash, null], 'one step back');
});

test('other fonts name the texts for which they have too little room, however they come into the design', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('theme-room', 'Room', { setup: { design_preset: 'trust' } });
  const metric = (value, label) => ({ kind: 'metric', value, label, detail: '' });
  await session.applyOperations([{ op: 'compose_slide', slide_id: 'slide-1', id: 'c', spec: { title: '数字で見る', pattern: { id: 'columns/3' }, slots: { 'column-1': metric('1,200万円', '節約した額'), 'column-2': metric('94%', '見つかった割合'), 'column-3': metric('45,900 時間', '減った時間') } } }]);
  const { hash, document: { deck: { design } } } = session;
  const wide = { ...design.theme, fonts: { ...design.theme.fonts, major: 'Verdana', minor: 'Verdana' } };
  for (const change of [() => session.applyTheme(wide), () => session.setMasterTheme('preset-master', wide), () => session.updateDesign({ ...design, theme: wide })]) {
    await change();
    const { status, revision, warnings } = session.renderWarnings;
    assert.deepEqual([status, revision], ['complete', session.revision]);
    assert.deepEqual(warnings.map(({ code, page_index, element_id }) => [code, page_index, element_id]), [1, 2, 3].map(at => ['PRESET_TEXT_REDUCED', 0, `c-column-${at}-value`]));
    await session.undo();
    assert.deepEqual([session.hash, session.renderWarnings], [hash, null], 'one step back');
  }
  await session.applyTheme({ ...design.theme, colors: { ...design.theme.colors, accent1: 'AA5500' } });
  assert.equal(session.renderWarnings, null, 'nothing to say about other colors');
});

test('a design preset is told of the diagrams, which are drawn again where the new typeface needs more room', async () => {
  const sent = [];
  const client = new AislideClient((request, options) => { sent.push(request); return requestCore(request, options); });
  const { theme } = (await client.designPresets()).find(({ id }) => id === 'trust').design;
  const session = await client.createPresentation('preset-parts', 'Parts', { setup: { design_preset: 'trust', theme: { ...theme, name: 'Narrow', fonts: { ...theme.fonts, major: 'Times New Roman', minor: 'Times New Roman' } } } });
  const { example } = (await client.partCatalog()).presets.find(({ id }) => id === 'list-horizontal/labeled');
  await session.addPart('slide-1', { id: 'columns', spec: { ...example, layout: { x: 72, y: 80, width: 1136, height: 505, show_title: false, fit: 'contain' } } });
  const overflows = async deck => (await requestCore({ op: 'measure_layout', deck })).issues.filter(({ code }) => code === 'TEXT_OVERFLOW').length;
  assert.equal(await overflows(session.document.deck), 0);

  await session.applyDesignPreset('public');
  const change = sent.findLast(({ op }) => op === 'apply_design_preset');
  assert.deepEqual(change.parts.map(({ element_id }) => element_id), ['columns']);
  const { deck } = await requestCore(change);
  assert.ok(await overflows(deck) > 0, 'the words of this diagram have no room in the typeface of the preset');
  assert.equal(session.renderWarnings, null, 'nothing to say about a diagram that is drawn again');
  assert.equal(await overflows(session.document.deck), 0);
  assert.equal(session.document.parts[0].stale ?? false, false);
  assert.deepEqual((await requestCore({ ...change, parts: undefined })).warnings.map(({ code, element_id }) => [code, element_id]), [['PRESET_TEXT_OVERFLOW', 'columns']]);
});

test('a change of the whole design takes the file of an opened presentation along', async () => {
  const sent = [];
  const client = new AislideClient((request, options) => { sent.push(request); return requestCore(request, options); });
  const made = await client.createPresentation('design-file', 'File', { setup: { design_preset: 'trust' } });
  await made.applyDesignPreset('pop');
  const { session } = await client.openPresentation('opened', (await made.exportPresentation()).base64);
  const { design } = session.document.deck;
  const theme = { ...design.theme, colors: { ...design.theme.colors, accent1: 'FFD54F' } };
  await session.applyTheme(theme);
  await session.setMasterTheme('preset-master', { ...theme, colors: { ...theme.colors, accent2: 'AA5500' } });
  await session.updateDesign({ ...session.document.deck.design, theme: { ...theme, name: 'Brand' } });
  await session.applyDesignPreset('trust');
  const files = ['apply_theme', 'set_master_theme', 'update_design', 'apply_design_preset'].map(op => sent.filter(request => request.op === op).map(({ origin }) => origin?.sha256));
  const { sha256 } = session.document.origin;
  assert.deepEqual(files, [[sha256], [sha256], [sha256], [undefined, sha256]]);
});

test('new slides use the applied preset blank layout without adding sample text', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('preset-new-slide');
  await session.applyDesignPreset('public');
  await session.editSlides([{ op: 'insert', id: 'next', after: 'slide-1', title: 'Next slide' }]);
  assert.equal(session.document.deck.slides[1].layout_id, 'preset-blank');
  assert.deepEqual(session.document.deck.slides[1].elements, []);
});

test('design preset visual regions place new parts without moving body text', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('preset-part-layout', 'Visual layout');
  await session.applyDesignPreset('minimal');
  await session.assignLayout('slide-1', 'preset-visual-content');
  const body = session.document.deck.slides[0].elements.find((entry) => entry.id === 'body');
  const region = session.document.deck.design.layouts.find((entry) => entry.id === 'preset-visual-content').elements.find((entry) => entry.id === 'preset-visual-region');
  const catalog = await client.partCatalog();
  const spec = catalog.presets.find((entry) => entry.id === 'flow/balanced').example;
  await session.addPart('slide-1', { id: 'visual-part', spec });
  const part = session.document.deck.slides[0].elements.find((entry) => entry.id === 'visual-part');
  assert.ok(part.x >= region.x && part.y >= region.y);
  assert.ok(part.x + part.width <= region.x + region.width + 0.01);
  assert.ok(part.y + part.height <= region.y + region.height + 0.01);
  assert.equal(part.view_width, part.width);
  assert.equal(part.view_height, part.height);
  const labels = part.children.filter((entry) => entry.type === 'text');
  assert.ok(labels[0].y + labels[0].font_size * 1.35 < labels[1].y);
  assert.deepEqual(session.document.deck.slides[0].elements.find((entry) => entry.id === 'body'), body);
  const exported = await session.exportPresentation();
  const opened = (await client.openPresentation('visual-part-reopened', exported.base64)).session;
  assert.equal(opened.document.parts[0].stale, false);
  await opened.updatePart('slide-1', { id: 'visual-part', spec: { ...spec, title: 'Edited visual' } });
  const updated = opened.document.deck.slides[0].elements.find((entry) => entry.id === 'visual-part');
  assert.equal(updated.x, part.x);
  assert.ok(Math.abs(updated.view_width - updated.width) < 0.001);
  assert.ok(Math.abs(updated.children[0].font_size - labels[0].font_size) < 0.01);
});

test('editor SDK creates blank files, edits native slides and inserts SVG assets with undo', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('editor-sdk', 'New presentation');
  assert.equal(session.document.deck.slides.length, 1);
  assert.deepEqual(session.document.deck.slides[0].elements, []);
  await session.editSlides([{ op: 'insert', id: 'asset-slide', after: 'slide-1', title: 'Icons' }]);
  const svg = '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4h16v16H4z" fill="#0017c1"/></svg>';
  await session.addAsset('asset-slide', { id: 'figma-icon', base64: Buffer.from(svg).toString('base64'), mime_type: 'image/svg+xml', alt: 'Provided icon', size: 96 });
  const saved = await session.exportPresentation();
  const reopened = (await client.openPresentation('editor-reopen', saved.base64)).session;
  assert.equal(reopened.document.deck.slides[1].id, 'asset-slide');
  assert.equal(reopened.document.deck.slides[1].elements[0].mime_type, 'image/png');
  await reopened.editSlides([{ op: 'duplicate', slide_id: 'asset-slide', id: 'copied-slide' }, { op: 'move', slide_id: 'copied-slide', index: 0 }]);
  assert.equal(reopened.document.deck.slides[0].id, 'copied-slide');
  await assert.rejects(() => reopened.editSlides([{ op: 'remove', slide_id: 'asset-slide' }], { expectedRevision: 0 }), /Revision conflict/);
  await reopened.undo();
  assert.equal((await reopened.exportPresentation()).base64, saved.base64);
});

test('a session makes a new picture for its own page and acts on its own document, whatever the input names', async () => {
  const sent = [];
  const client = new AislideClient(async (request, options) => { sent.push(request); return requestCore(request, options); });
  const slides = [{ id: 'one', title: 'One', background: '@lt1', notes: '', elements: [] }];
  const session = await client.createDocument({ id: 'large-page', deck: { version: 1, title: 'Large', width: 1920, height: 1080, slides } });
  const svg = Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path d="M4 4h16v16H4z" fill="#0017c1"/></svg>').toString('base64');
  const other = { page: { width: 960, height: 540 }, op: 'create_part', capacity_profile: 'legacy' };
  const asset = { base64: svg, mime_type: 'image/svg+xml', alt: 'Icon', size: 96 };
  for (const more of [{}, other]) {
    const name = more.page ? 'given' : 'own';
    await session.addAsset('one', { id: `${name}-asset`, ...asset, ...more });
  }
  const [own, given] = session.document.deck.slides[0].elements.map(({ x, y, width, height }) => ({ x, y, width, height }));
  assert.deepEqual(given, own);
  assert.deepEqual(sent.filter(({ op }) => op.startsWith('create_')).map(({ page }) => page), Array(2).fill({ width: 1920, height: 1080 }));
  await session.addPart('one', { id: 'part', spec: (await client.partCatalog()).presets[0].example, capacity_profile: 'legacy' });
  assert.ok(sent.every(({ capacity_profile = 'large' }) => capacity_profile === 'large'), 'a session keeps its capacity profile');
  await assert.rejects(session.exportCopilotInteractive({ acknowledged_experimental: false, document: null, op: 'compile' }), /acknowledged_experimental=true/);
  assert.equal(sent.at(-1).document.id, 'large-page');
});

test('graph SDK creates, edits and reopens native graph metadata with undo', async () => {
  const client = new AislideClient(requestCore);
  const catalog = await client.graphCatalog();
  const spec = structuredClone(catalog.examples[0].spec);
  const picture = await client.createGraphIcon({ mime_type: 'image/svg+xml', base64: Buffer.from('<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24"><circle cx="12" cy="12" r="10" fill="#0017c1"/></svg>').toString('base64'), alt: 'API icon' });
  spec.nodes[1].icon = { base64: picture.base64, mime_type: picture.mime_type, alt: picture.alt };
  const session = await client.createDocument({ id: 'graph-sdk', deck: { version: 1, title: 'Graph', width: 1280, height: 720, slides: [{ id: 'slide', title: 'Graph', background: '@lt1', notes: '', elements: [] }] } });
  await session.addGraph('slide', { id: 'graph', spec });
  const original = session.document;
  await session.applyGraph('slide', { id: 'graph', operations: [{ op: 'move', ids: ['api'], dx: 0, dy: 64 }] }, { expectedRevision: 1 });
  assert.equal(session.document.parts[0].spec.data.graph.nodes[1].y, 284);
  await session.undo(); assert.equal(session.document.hash, original.hash);
  await session.redo();
  const exported = await session.exportPresentation();
  const reopened = await client.openPresentation('graph-sdk-open', exported.base64);
  assert.equal(reopened.session.document.parts[0].stale, false);
  assert.deepEqual(reopened.session.document.parts[0].spec.data.graph.nodes[1].icon, spec.nodes[1].icon);
  assert.equal(reopened.session.document.deck.slides[0].elements[0].children.filter((element) => element.type === 'picture').length, 1);
  await reopened.session.updateGraph('slide', { id: 'graph', spec });
  await assert.rejects(() => reopened.session.applyGraph('slide', { id: 'graph', operations: [{ op: 'remove', ids: ['user'] }] }, { expectedRevision: 0 }), /Revision conflict/);
  await reopened.session.applyGraph('slide', { id: 'graph', operations: [{ op: 'put_node', node: { ...spec.nodes[1], icon: null } }] });
  assert.equal(reopened.session.document.deck.slides[0].elements[0].children.filter((element) => element.type === 'picture').length, 0);
  await reopened.session.undo();
  assert.deepEqual(reopened.session.document.parts[0].spec.data.graph.nodes[1].icon, spec.nodes[1].icon);
});

test('graph authoring SDK retains routes annotations sites and group layout through native editing', async () => {
  const client = new AislideClient(requestCore);
  const spec = { version: 1, title: 'Synthetic graph authoring', nodes: [
    { id: 'source', label: 'Source', x: 80, y: 176, width: 160, height: 120, group: 'region' },
    { id: 'target', label: 'Target', kind: 'ellipse', x: 848, y: 176, width: 160, height: 120, group: 'region' },
  ], edges: [
    { id: 'manual', source: 'source', target: 'target', source_port: 'right', target_port: 'left', route: 'manual', waypoints: [[500, 320], [380, 180], [660, 340]], stroke_width: 4, label: 'Request', label_color: 'AA2244', label_font_size: 20, source_offset: -0.25, target_offset: 0.25, label_placement: { position: 0.35, side: 'above', offset: 12 }, badge: { number: 7, position: 0.65, size: 28, font_size: 14, fill: 'FFFFFF', color: '112233' } },
    { id: 'center', source: 'source', target: 'target', source_port: 'right', target_port: 'left', badge: { number: 2 } },
  ], groups: [{ id: 'region', label: 'Region', x: 24, y: 96, width: 1104, height: 400, padding: 24, header_height: 64, header_font_size: 24 }] };
  const rendered = await client.createGraph({ id: 'graph', spec });
  const connector = rendered.children.find(element => element.id.endsWith('-e-manual'));
  assert.equal(connector.stroke_width, 4);
  assert.equal(connector.routing.custom, true);
  assert.equal(connector.routing.points.length, 5);
  const source = rendered.children.find(element => element.id.endsWith('-n-source'));
  assert.equal(source.visual.connection_sites.length, 2);
  for (const edgeId of ['manual', 'center']) {
    const edge = rendered.children.find(element => element.id.endsWith(`-e-${edgeId}`));
    assert.equal(edge.start.element_id, source.id);
    assert.ok(source.visual.connection_sites[edge.start.site]);
  }
  const label = rendered.children.find(element => element.id.endsWith('-et-manual'));
  assert.equal(label.color, 'AA2244'); assert.equal(label.font_size, 20);
  assert.equal(rendered.children.find(element => element.id.endsWith('-eb-center')).text, '2');
  const header = rendered.children.find(element => element.id.endsWith('-g-region'));
  assert.equal(header.x + header.format.padding.left, 52); assert.equal(header.height - header.format.padding.top - header.format.padding.bottom, 52); assert.equal(header.font_size, 24);
  assert.equal(header.text, spec.groups[0].label);
  assert.ok(rendered.children.every(element => !element.id.includes('-gt-') && !element.id.includes('-nt-')));
  for (const ids of [['source'], ['source', 'target'], ['manual'], ['region']]) {
    const moved = await client.transformGraph(spec, [{ op: 'move', ids, dx: 8, dy: 8 }]);
    assert.deepEqual(moved.edges[0].waypoints, ids.length === 1 && ids[0] === 'source' ? spec.edges[0].waypoints : spec.edges[0].waypoints.map(([horizontal, vertical]) => [horizontal + 8, vertical + 8]));
  }
  for (const kind of ['cloud', 'cylinder']) {
    const drawn = await client.createGraph({ id: 'graph', spec: { ...spec, nodes: [{ ...spec.nodes[0], kind }, spec.nodes[1]] } });
    assert.ok(drawn.children.some(element => element.preset === (kind === 'cloud' ? 'cloud' : 'can') && element.visual?.connection_sites?.length));
  }
  for (const patch of [{ waypoints: [] }, { route: 'elbow' }, { waypoints: [[400, 200], [400, 200]] }, { label: '' }, { label_placement: { position: 0, offset: 128 } }, { badge: { number: 99, size: 16, font_size: 32 } }]) {
    await assert.rejects(() => client.createGraph({ id: 'graph', spec: { ...spec, edges: [{ ...spec.edges[0], ...patch }] } }));
  }
  const session = await client.createDocument({ id: 'graph-authoring-sdk', deck: { version: 1, title: 'Synthetic graph', width: 1280, height: 720, slides: [{ id: 'slide', title: 'Graph', background: '@lt1', notes: '', elements: [] }] } });
  await session.addGraph('slide', { id: 'graph', spec });
  const original = session.document;
  await session.applyGraph('slide', { id: 'graph', operations: [{ op: 'put_edge', edge: { ...spec.edges[0], stroke_width: 6 } }, { op: 'put_group', group: { ...spec.groups[0], padding: 32 } }] });
  assert.equal(session.document.parts[0].spec.data.graph.edges[0].stroke_width, 6);
  await session.undo(); assert.equal(session.document.hash, original.hash);
  await session.redo();
  const authored = session.document.parts[0].spec.data.graph;
  const exported = await session.exportPresentation();
  const reopened = await client.openPresentation('graph-authoring-reopened', exported.base64);
  assert.equal(reopened.session.document.parts[0].stale, false);
  assert.deepEqual(reopened.session.document.parts[0].spec.data.graph, authored);
  const children = reopened.session.document.deck.slides[0].elements[0].children;
  assert.equal(children.find(element => element.id.endsWith('-e-manual')).routing.custom, true);
  assert.equal(children.find(element => element.id.endsWith('-n-source')).visual.connection_sites.length, 2);
  await reopened.session.applyGraph('slide', { id: 'graph', operations: [{ op: 'move', ids: ['manual'], dx: 8, dy: 0 }] });
  assert.deepEqual(reopened.session.document.parts[0].spec.data.graph.edges[0].waypoints, authored.edges[0].waypoints.map(([horizontal, vertical]) => [horizontal + 8, vertical]));
  await reopened.session.undo();
  assert.deepEqual(reopened.session.document.parts[0].spec.data.graph, authored);
});

test('showcase selection hotspots persist typed appearance and remain transient', async () => {
  const client = new AislideClient(requestCore);
  const catalog = await client.partCatalog();
  const spec = structuredClone(catalog.presets.find(preset => preset.id === 'interactive/summary').example);
  spec.data.spec.appearance = 'showcase';
  spec.layout = { x: 0, y: 0, width: 1280, height: 720, show_title: true };
  const compiled = await client.compileInteractive({ id: 'showcase', spec });
  assert.ok(compiled.views.every(view => view.hotspots.length >= 1 && view.hotspots.length <= 8));
  const session = await client.createPresentation('showcase-sdk', 'Synthetic rich selection');
  await session.addPart('slide-1', { id: 'showcase', spec });
  const source = await session.exportPresentation();
  const { session: reopened } = await client.openPresentation('showcase-reopened', source.base64);
  assert.equal(reopened.document.parts[0].spec.data.spec.appearance, 'showcase');
  const next = structuredClone(reopened.document.parts[0].spec);
  next.data.spec.initial_state.selected_id = 'resource';
  await reopened.updatePart('slide-1', { id: 'showcase', spec: next });
  assert.equal(reopened.document.parts[0].spec.data.spec.initial_state.selected_id, 'resource');
  await reopened.undo();
  assert.equal((await reopened.exportPresentation()).base64, source.base64);
});

test('PowerPoint SDK export is opt-in, compiles real states and retains the editable source', async () => {
  const client = new AislideClient(requestCore);
  const catalog = await client.partCatalog();
  const spec = catalog.presets.find(preset => preset.id === 'interactive/dashboard').example;
  const session = await client.createPresentation('office-sdk', 'Synthetic Office component');
  await session.addPart('slide-1', { id: 'office', spec });
  const before = structuredClone(session.document);
  const payload = await client.compileInteractive({ id: 'office', spec });
  assert.ok(payload.views.length > 1);
  const options = { runtime_url: 'https://localhost:4198/office.html', catalog: { kind: 'file_system', location: '\\\\localhost\\AISlideAddins' } };
  const result = await session.exportPowerpointInteractive(options);
  assert.equal(result.components, 1);
  assert.equal(result.powerpoint_playback_verified, false);
  assert.equal(result.requires_addin_installation, true);
  assert.ok(result.warnings.every(item => item.warning.code && item.warning.message));
  assert.deepEqual(session.document, before);
  const manifest = await client.powerpointAddinManifest(options.runtime_url);
  assert.equal(manifest.manifest, result.manifest);
  await assert.rejects(() => session.exportCopilotInteractive({ acknowledged_experimental: false }), /acknowledged_experimental=true/);
  const experiment = await session.exportCopilotInteractive({ acknowledged_experimental: true });
  assert.equal(experiment.catalog_id, 'fa000000210');
  assert.equal(experiment.experimental, true);
  assert.equal(experiment.public_authoring_api_verified, false);
  assert.equal(experiment.powerpoint_playback_verified, false);
  assert.equal(experiment.manifest, undefined);
  assert.deepEqual(session.document, before);
  const lab = await session.exportCopilotInteractive({ acknowledged_experimental: true, javascript_labs: [{ slide_id: 'slide-1', element_id: 'office', kind: 'simulator' }] });
  assert.equal(lab.javascript_lab_components, 1);
  assert.equal(lab.powerpoint_playback_verified, false);
  assert.deepEqual(session.document, before);
  const reopened = await client.openPresentation('office-sdk-reopen', result.base64);
  assert.ok(reopened.warnings.some(message => message.includes('HTML was not executed')));
  assert.equal((await reopened.session.exportPresentation()).base64, result.base64);
  await assert.rejects(() => session.exportPowerpointInteractive({ ...options, catalog: { kind: 'developer' } }), /unknown variant/);
});

test('interactive SDK preview is transient and persists only explicitly saved defaults', async () => {
  const client = new AislideClient(requestCore);
  const catalog = await client.partCatalog();
  const spec = catalog.presets.find(preset => preset.id === 'interactive/dashboard').example;
  const session = await client.createPresentation('interactive-sdk', 'Synthetic interactive example');
  await session.addPart('slide-1', { id: 'interactive', spec });
  const before = structuredClone(session.document);
  const preview = await client.previewInteractive({ id: 'interactive', spec, state: { selected_id: 'resource', group_id: 'after', scale: 'logarithmic' } });
  assert.equal(preview.powerpoint_interactive, false);
  assert.equal(preview.executes_imported_html, false);
  assert.equal(preview.state.selected_id, 'resource');
  assert.deepEqual(session.document, before);
  const next = structuredClone(spec);
  next.data.spec.initial_state = preview.state;
  await session.updatePart('slide-1', { id: 'interactive', spec: next });
  const exported = await session.exportPresentation();
  const reopened = await client.openPresentation('interactive-reopen', exported.base64);
  assert.deepEqual(reopened.session.document.parts[0].spec.data.spec.initial_state, preview.state);
  await session.undo();
  assert.deepEqual(session.document.deck, before.deck);
});

test('metadata parts share catalog, revisioned updates, undo and single PPTX persistence', async () => {
  const client = new AislideClient(requestCore);
  const catalog = await client.partCatalog();
  assert.equal(catalog.presets.length, 145);
  const spec = catalog.presets.find((preset) => preset.id === 'vertical-bar-graph/balanced').example;
  const deck = { version: 1, title: 'Parts', width: 1280, height: 720, slides: [{ id: 'slide', title: 'Parts', background: 'FFFFFF', notes: 'Synthetic fixture', elements: [] }] };
  const session = await client.createDocument({ id: 'parts-sdk', deck });
  await session.addPart('slide', { id: 'part', spec });
  const inserted = session.document;
  const updated = structuredClone(spec); updated.title = 'Edited part';
  await session.updatePart('slide', { id: 'part', spec: updated }, { expectedRevision: 1 });
  assert.equal(session.document.parts[0].spec.title, 'Edited part');
  await assert.rejects(() => session.updatePart('slide', { id: 'part', spec }, { expectedRevision: 0 }), /Revision conflict/);
  await session.undo(); assert.deepEqual(session.document.deck, inserted.deck);
  await session.redo();
  const exported = await session.exportPresentation();
  const reopened = await client.openPresentation('reopened-parts', exported.base64);
  assert.equal(reopened.session.document.parts[0].stale, false);
  await reopened.session.updatePart('slide', { id: 'part', spec });
  assert.equal(reopened.session.document.parts[0].spec.title, spec.title);
});

test('fractional part geometry remains stable through JSON transport', async () => {
  const client = new AislideClient(requestCore);
  const catalog = await client.partCatalog();
  const preset = catalog.presets.find((preset) => preset.id === 'water-fall/balanced');
  const session = await client.createDocument({ id: 'parts-fractions', deck: { version: 1, title: 'Fractions', width: 1280, height: 720, slides: [{ id: 'slide', title: 'Fractions', background: '@lt1', notes: 'Synthetic fixture', elements: [] }] } });
  await session.addPart('slide', { id: 'part', spec: preset.example });
  await session.updatePart('slide', { id: 'part', spec: { ...preset.example, title: 'Updated fractions' } });
  assert.equal(session.document.parts[0].stale, false);
  const exported = await session.exportPresentation();
  const reopened = await client.openPresentation('fraction-reopen', exported.base64);
  assert.equal(reopened.session.document.parts[0].stale, false);
  assert.equal((await reopened.session.exportPresentation()).base64, exported.base64);
});

test('a deck from an outline keeps its report, and a changed report makes the slides of its changed sections anew in the design of the deck', async () => {
  const client = new AislideClient(requestCore);
  const pixels = Buffer.from('iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNkYPhfDwAChwGA60e6kgAAAABJRU5ErkJggg==', 'base64').toString('base64');
  const report = { title: 'Synthetic plan', subtitle: '', period: 'January 2027', source: 'Synthetic example', sections: [
    { title: 'Synthetic plan', layout: 'cover' },
    { title: 'Three dates', layout: 'timeline', highlight: 1, items: [{ label: 'Set up', date: '2027-02' }, { label: 'Trial', date: '2027-04' }, { label: 'Go live', date: '2027-09' }] },
    { title: 'The new form', layout: 'image', image: { base64: pixels, mime_type: 'image/png', alt: 'One pixel' }, body: ['It has four fields.'] },
  ] };
  const { deck, issues, parts, report: compiled } = await client.request({ op: 'compile', report, options: { design_preset: 'trust' } });
  assert.deepEqual(issues.map(({ code }) => code), ['FONT_PARITY_UNVERIFIED']);
  const session = await client.createDocument({ id: 'outline', deck, report: compiled, parts });
  // The report that compile answers with is the one that the document keeps.
  assert.deepEqual([session.document.report, compiled.sections.map(({ id, items }) => [id, items?.map((item) => item.id)])], [compiled, [['s1', undefined], ['s2', ['i3', 'i4', 'i5']], ['s6', undefined]]]);
  assert.deepEqual(session.document.parts.map(({ spec, stale }) => [spec.preset, stale]), [['flow/milestones', false]]);
  // The document holds the picture once, and its report names it by its content.
  assert.match(session.document.report.sections[2].image.base64, /^aislide-media:sha256:[0-9a-f]{64}$/);

  const theme = structuredClone(session.document.deck.design.theme);
  theme.colors.accent1 = '7A2E8C';
  await session.applyTheme(theme, { expectedRevision: 0 });
  const before = session.document;
  const changed = structuredClone(before.report);
  changed.sections[1].items.push({ label: 'Review', date: '2027-12' });
  changed.sections.push({ title: 'Next steps', layout: 'closing', items: [{ label: 'Approve the trial', date: 'by 31 Jan' }, { label: 'Name two teams' }] });
  await assert.rejects(() => session.updateReport(changed, { expectedRevision: 0 }), /Revision conflict/);
  const updated = await session.updateReport(changed, { expectedRevision: 1 });
  assert.deepEqual([session.revision, updated.document.hash, updated.issues.map(({ code }) => code)], [2, session.document.hash, ['FONT_PARITY_UNVERIFIED']]);
  assert.deepEqual([updated.slides, updated.overwritten], [{ kept: ['s1', 's6'], remade: ['s2'], added: ['s8'], removed: [], own: [] }, []]);
  assert.deepEqual([session.document.deck.slides.length, session.document.deck.design.theme.colors.accent1], [4, '7A2E8C']);
  assert.deepEqual(session.document.parts.map(({ spec, stale }) => [spec.data.events.length, stale]), [[4, false]]);
  assert.ok(session.document.deck.slides[2].elements.some((element) => element.type === 'picture' && element.base64 === pixels));
  await session.undo();
  assert.deepEqual([session.document.deck, session.document.report, session.document.parts], [before.deck, before.report, before.parts]);
  // The saved file has the report, and a copy to give away does not.
  const saved = await session.exportPresentation();
  assert.deepEqual(saved.warnings.map((warning) => warning.split(':')[0]), ['REPORT_IN_FILE']);
  const { session: opened } = await client.openPresentation('outline-opened', saved.base64);
  assert.deepEqual(opened.document.report, before.report);
  // The same report leaves an opened file as it is, and another one changes the slide of its section alone.
  const same = await opened.updateReport(opened.document.report);
  assert.deepEqual([same.slides.kept, same.document.hash, opened.revision], [['s1', 's2', 's6'], opened.document.hash, 0]);
  const cover = opened.document.deck.slides[0].elements.find(({ type, text }) => type === 'text' && text === 'Synthetic plan');
  await opened.replaceTextContent('s1', { id: cover.id, text: 'A plan by hand' });
  const later = structuredClone(opened.document.report);
  later.sections[0].title = 'Synthetic plan, second edition';
  const others = opened.document.deck.slides.slice(1);
  // Where the report says the same as before, the edit stays, and the answer names it.
  const noted = structuredClone(opened.document.report);
  noted.period = 'February 2027';
  const stays = await opened.updateReport(noted);
  assert.deepEqual([stays.slides.remade, stays.overwritten, stays.keptEdits], [['s1'], [], [{ slide_id: 's1', element_id: cover.id, what: 'text', was: 'A plan by hand' }]]);
  assert.ok(stays.issues.some(({ code, severity }) => code === 'SLIDE_EDITS_KEPT' && severity === 'info'));
  await opened.undo();
  const edited = await opened.updateReport(later);
  assert.deepEqual([edited.slides.remade, edited.overwritten, edited.keptEdits], [['s1'], [{ slide_id: 's1', element_id: cover.id, what: 'text', was: 'A plan by hand' }], []]);
  assert.ok(edited.issues.some(({ code, message }) => code === 'SLIDE_EDITS_REPLACED' && message.includes('slide 1 "Synthetic plan" (text "A plan by hand")')));
  assert.deepEqual(edited.document.deck.slides.slice(1), others);
  await opened.undo();
  await opened.undo();
  assert.deepEqual((await opened.inspectDocument()).findings.filter(({ preselected }) => preselected).map(({ category, report_sections }) => [category, report_sections]), [['definition', 3]]);
  const copy = await opened.exportCleanCopy({ new_document_id: 'outline-copy', confirmed: true });
  assert.equal(copy.document.report, undefined);
  // What the report has no more is named, else nothing changes.
  const shorter = structuredClone(changed);
  shorter.sections[1].items.shift();
  await assert.rejects(() => session.updateReport(shorter), /IDS_MISSING: .*i3 "Set up"/);
  await session.updateReport(shorter, { designPreset: 'luxury', remove: ['i3'] });
  assert.deepEqual([session.document.deck.slides.length, session.document.deck.design.masters[0].name], [4, 'Quiet prestige']);
  // The numbers i7 to i10 were given in the update that was undone, and no other entry gets them.
  assert.deepEqual(session.document.report.sections[1].items.map(({ id, label }) => [id, label]), [['i4', 'Trial'], ['i5', 'Go live'], ['i11', 'Review']]);

  // The outline itself has no IDs. What is surely the same in it gets those of before, and the picture is the one that the report names.
  const { session: again } = await client.openPresentation('outline-again', saved.base64);
  const unchanged = await again.updateReport(report);
  assert.deepEqual([unchanged.document.hash, unchanged.adopted], [again.document.hash, ['s1', 's2', 'i3', 'i4', 'i5', 's6']]);
  const revised = structuredClone(report);
  revised.sections[1].items[1].date = '2027-05';
  revised.sections[1].items.push({ label: 'Review', date: '2027-12' });
  revised.sections[2].title = 'The form for everybody';
  const taken = await again.updateReport(revised);
  assert.deepEqual([taken.slides.remade, taken.adopted, taken.document.report.sections[1].items.map(({ id }) => id)], [['s2', 's6'], unchanged.adopted, ['i3', 'i4', 'i5', 'i11']]);
  assert.deepEqual((await again.updateReport(again.document.report)).adopted, []);

  const plain = await client.createDocument({ id: 'plain', deck: (await client.request({ op: 'compile', report: await client.request({ op: 'sample' }) })).deck });
  await assert.rejects(() => plain.updateReport(report), /was not made from a report/);

  // An earlier version made this one without a design.
  const { session: old } = await client.openPresentation('old', (await readFile('crates/aislide-core/tests/fixtures/report-without-design.pptx')).toString('base64'));
  const { hash, report: first } = old.document;
  assert.equal((await old.updateReport(first)).document.hash, hash);
  await assert.rejects(() => old.updateReport({ ...first, title: 'Another' }), /REPORT_WITHOUT_DESIGN/);
  assert.deepEqual([old.document.hash, old.revision], [hash, 0]);
});

test('a report with many photos can be changed and undone', async () => {
  const client = new AislideClient(requestCore);
  // Four photos of 1.2 MiB each. A history has room for 4 MiB, and all slides change.
  const photos = await Promise.all([90, 110, 130, 150].map(async (mean) => (await sharp({ create: { width: 600, height: 540, channels: 3, background: '#808080',
    noise: { type: 'gaussian', mean, sigma: 60 } } }).png().toBuffer()).toString('base64')));
  assert.ok(photos.join('').length > 4 * 1024 * 1024);
  const report = { title: 'Synthetic photos', subtitle: '', period: 'January 2027', source: 'Synthetic example',
    sections: photos.map((base64, index) => ({ title: `Photo ${index + 1}`, layout: 'image', image: { base64, mime_type: 'image/png', alt: 'Synthetic noise' }, body: ['A synthetic example.'] })) };
  const { deck, parts } = await client.request({ op: 'compile', report, options: { design_preset: 'trust' } });
  const session = await client.createDocument({ id: 'photos', deck, report, parts });
  const hashes = [session.document.hash];
  hashes.push((await session.updateReport({ ...session.document.report, sections: [{ title: 'Four photos', layout: 'section' }, ...session.document.report.sections] })).document.hash);
  hashes.push((await session.updateReport(session.document.report, { designPreset: 'luxury' })).document.hash);
  assert.deepEqual([session.document.deck.slides.length, session.historyBoundary], [5, null]);
  for (const hash of [hashes[1], hashes[0]]) { await session.undo(); assert.equal(session.document.hash, hash); }
  assert.deepEqual([session.canUndo, session.document.deck.slides.length], [false, 4]);
  for (const hash of [hashes[1], hashes[2]]) { await session.redo(); assert.equal(session.document.hash, hash); }
  assert.deepEqual([session.canRedo, session.historyBoundary], [false, null]);
});

test('one PPTX opens, edits and saves', async () => {
  const client = new AislideClient(requestCore);
  const { session } = await client.createReport('single-pptx-client', await client.request({ op: 'sample' }));
  const exported = await session.exportPresentation();
  const opened = await client.openPresentation('single-pptx-reopened', exported.base64);
  assert.equal(opened.session.document.deck.slides.length, 12);
  assert.equal(opened.session.document.origin.native, true);
  const title = opened.session.document.deck.slides[0].elements.findIndex((element) => element.id === 's1-title');
  const original = opened.session.document;
  await opened.session.replaceTextContent('s1', { id: 's1-title', text: 'One editable PPTX\nNo sidecar' });
  const updated = await opened.session.exportPresentation();
  const verified = await client.openPresentation('edited-single-pptx', updated.base64);
  assert.equal(verified.session.document.deck.slides[0].elements[title].text, 'One editable PPTX\nNo sidecar');
  await opened.session.undo();
  assert.equal(opened.session.document.hash, original.hash);
  await assert.rejects(() => client.openPresentation('protected', Buffer.from([0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1]).toString('base64')), /encrypted.*legacy/);
});

test('authoring APIs share revision guards, theme inheritance and undo', async () => {
  const client = new AislideClient(requestCore);
  const design = await requestCore({ op: 'design_defaults' });
  const catalog = await client.objectCatalog();
  assert.equal(catalog.shapes.length, 40);
  const deck = { version: 1, title: 'API authoring', width: 1280, height: 720, slides: [{ id: 'slide-1', title: 'API', background: 'FFFFFF', notes: 'Synthetic API fixture', elements: [] }] };
  const session = await client.createDocument({ id: 'authoring-api', deck });
  await session.updateDesign(design, { expectedRevision: 0 });
  await session.assignLayout('slide-1', 'title-content', { expectedRevision: 1 });
  await addObject(session, 'slide-1', { id: 'native-ellipse', kind: 'shape', preset: 'ellipse' }, { expectedRevision: 2 });
  assert.equal(session.document.deck.slides[0].elements.at(-1).preset, 'ellipse');
  const theme = structuredClone(design.theme); theme.colors.accent1 = 'B53055';
  await session.applyTheme(theme, { expectedRevision: 3 });
  assert.equal(session.document.deck.design.theme.colors.accent1, 'B53055');
  await assert.rejects(() => session.assignLayout('slide-1', 'blank', { expectedRevision: 0 }), /Revision conflict/);
  assert.equal(session.revision, 4);
  await session.undo();
  assert.equal(session.document.deck.design.theme.colors.accent1, design.theme.colors.accent1);
  assert.equal((await client.recoverSession(session.recoveryEnvelope)).document.hash, session.document.hash);
  const exported = await session.exportPresentation();
  const reopened = (await client.openPresentation('authoring-api-reopened', exported.base64)).session.document.deck;
  assert.equal(reopened.design.theme.colors.accent1, design.theme.colors.accent1);
  assert.equal(reopened.slides[0].elements.at(-1).preset, 'ellipse');
});

test('portable client ingests, edits, undoes and restores a source-bound presentation without a GUI', async () => {
  const client = new AislideClient(requestCore);
  const source = await client.ingest({ format: 'csv', name: 'fixture.csv', base64: Buffer.from('Quarter,Value\nQ1,-2\nQ2,0\nQ3,12\n').toString('base64') });
  const { session } = await client.createDataReport('client-fixture', source, { title: 'Provided values', period: 'Fixture', table_index: 0, category_column: 0, value_columns: [1], row_start: 0, row_count: 3, chart_kind: 'column' });
  const snapshot = session.document;
  snapshot.deck.title = 'External mutation';
  assert.equal(session.document.deck.title, 'Provided values');
  const index = session.document.deck.slides[3].elements.findIndex((element) => element.type === 'chart');
  const { x } = session.document.deck.slides[3].elements[index];
  await session.transact([{ op: 'replace', path: `/deck/slides/3/elements/${index}/x`, value: 80 }]);
  assert.equal(session.revision, 1);
  await assert.rejects(() => session.transact([{ op: 'replace', path: '/deck/title', value: 'Stale' }], { expectedRevision: 0 }));
  assert.equal(session.revision, 1);
  await session.undo();
  assert.equal(session.document.deck.slides[3].elements[index].x, x);
  await session.redo();
  assert.equal(session.document.deck.slides[3].elements[index].x, 80);
  assert.deepEqual((await client.recoverSession(session.recoveryEnvelope)).document, session.document);
  const exported = await session.exportPresentation();
  assert.equal(Buffer.from(exported.base64, 'base64').subarray(0, 2).toString(), 'PK');
  const reopened = (await client.openPresentation('client-fixture-reopened', exported.base64)).session.document;
  for (const field of ['sources', 'bindings', 'report']) assert.deepEqual(reopened[field], session.document[field], field);
  assert.equal(reopened.sources[0].sha256, source.sha256);
  const controller = new AbortController(); controller.abort();
  const before = session.document;
  await assert.rejects(() => session.transact([{ op: 'replace', path: '/deck/title', value: 'Cancelled' }], { signal: controller.signal }));
  assert.deepEqual(session.document, before);
});

test('a late transport success after cancellation never commits session state', async () => {
  const initial = { version: 1, id: 'cancellation-fixture', revision: 0, hash: 'before', deck: { title: 'Before' }, sources: [], bindings: [] };
  let finish;
  const pendingReply = new Promise((resolveReply) => { finish = resolveReply; });
  const session = new DocumentSession(async () => pendingReply, initial);
  const controller = new AbortController();
  const pending = session.transact([{ op: 'replace', path: '/deck/title', value: 'After' }], { signal: controller.signal });
  const rejected = assert.rejects(pending, /cancelled/i);
  controller.abort();
  finish({ document: { ...initial, revision: 1, hash: 'after', deck: { title: 'After' } }, receipt: { document_id: initial.id, after_hash: 'after', inverse: [] } });
  await rejected;
  assert.deepEqual(session.document, initial);
  assert.equal(session.canUndo, false);
  assert.equal(session.busy, false);
});

test('review SDK preserves immutable helpers, local comments, field caches, notes and clean-copy isolation', async () => {
  const client = new AislideClient(requestCore);
  const session = await client.createPresentation('review-sdk', 'Synthetic review SDK');
  await addObject(session, 'slide-1', { id: 'text', kind: 'text' });
  await session.replaceTextContent('slide-1', { id: 'text', text: 'Alpha Beta' });
  const beforeHelper = session.document;
  const formatted = await client.formatTextElement({ element: beforeHelper.deck.slides[0].elements[0], start: 0, end: 5, style: { bold: true } });
  const replaced = await client.request({ op: 'replace_element_text', element: formatted, text: 'Alpha Gamma' });
  assert.equal(replaced.format.paragraphs[0].runs[0].style.bold, true);
  assert.equal(replaced.document, undefined);
  assert.deepEqual(session.document, beforeHelper);
  const revision = session.revision;
  await session.updateNotes('slide-1', 'PRIVATE_SYNTHETIC_NOTES', { expectedRevision: revision });
  await assert.rejects(() => session.updateNotes('slide-1', 'stale draft', { expectedRevision: revision }), /Revision conflict/);
  assert.equal(session.document.deck.slides[0].notes, 'PRIVATE_SYNTHETIC_NOTES');
  const comment = { id: 'first', author: 'PRIVATE_SYNTHETIC_AUTHOR', initials: 'SA', timestamp: '2026-09-17T10:00:00Z', text: 'PRIVATE_SYNTHETIC_COMMENT' };
  await session.addComment('slide-1', comment);
  await session.replyComment('slide-1', 'first', { ...comment, id: 'reply' });
  await session.resolveComment('slide-1', 'first', true);
  await session.setAccessibility('slide-1', 'text', { title: 'Synthetic text' });
  const order = await session.setReadingOrder('slide-1', ['text']);
  assert.match(order.warnings.join(' '), /z-order/);
  assert.equal((await session.checkAccessibility()).wcag_certified, false);
  const inspection = await session.inspectDocument();
  assert.equal(inspection.complete_personal_data_detection, false);
  assert.equal(JSON.stringify(inspection).includes('PRIVATE_SYNTHETIC'), false);
  const field = { id: '{00112233-4455-6677-8899-aabbccddeeff}', kind: 'slidenum' };
  const date = { id: '00112233-4455-6677-8899-aabbccddee00', kind: 'datetime1' };
  await session.updateParagraphs('slide-1', { id: 'text', paragraphs: [{ runs: [{ text: 'Page ' }, { text: '9', field }, { text: ' ' }, { text: '1/1/2000', field: date }] }] });
  const beforeRefresh = session.document;
  await session.refreshFields('2024-02-29');
  assert.equal(session.document.deck.slides[0].elements[0].text, 'Page 1 2/29/2024');
  assert.deepEqual(session.document.deck.slides[0].elements[0].format.paragraphs[0].runs[1].field, field);
  await session.undo(); assert.equal(session.document.hash, beforeRefresh.hash);
  await session.redo();
  const beforeInvalid = session.document;
  await assert.rejects(() => session.refreshFields('2023-02-29'), /reference date/);
  await assert.rejects(() => session.updateParagraphs('slide-1', { id: 'text', paragraphs: [{ runs: [{ text: '1', field: { ...field, id: 'not-a-uuid' } }] }] }), /UUID/);
  assert.deepEqual(session.document, beforeInvalid);
  const exported = await session.exportPresentation();
  const { session: reopened } = await client.openPresentation('review-sdk-opened', exported.base64);
  assert.equal(reopened.document.deck.slides[0].review.comments[1].parent_id, 'first');
  assert.equal(reopened.document.deck.slides[0].review.comments[0].resolved, true);
  const beforeReopen = reopened.document;
  await reopened.resolveComment('slide-1', 'first', false);
  assert.equal(reopened.document.deck.slides[0].review.comments[0].resolved, false);
  await reopened.undo(); assert.equal(reopened.document.hash, beforeReopen.hash);
  const beforeClean = reopened.document;
  const options = { new_document_id: 'clean-review-sdk', categories: ['notes'], confirmed: true };
  await assert.rejects(() => reopened.exportCleanCopy({ ...options, confirmed: false }), /confirmation/);
  await assert.rejects(() => reopened.exportCleanCopy({ ...options, new_document_id: reopened.document.id }), /new document ID/);
  const clean = await reopened.exportCleanCopy(options);
  assert.equal(clean.document.id, options.new_document_id);
  assert.equal(clean.document.revision, 0);
  assert.equal(clean.document.deck.slides[0].notes, '');
  assert.equal(clean.document.deck.slides[0].review.comments.length, 2);
  assert.deepEqual(reopened.document, beforeClean);
  await reopened.removeComment('slide-1', 'first');
  assert.equal(reopened.document.deck.slides[0].review.comments, undefined);
  await reopened.undo(); assert.equal(reopened.document.hash, beforeReopen.hash);
});

test('review SDK late cancellation and notes revision guards leave state and history untouched', async () => {
  const initial = { id: 'cancel-review', revision: 2, hash: 'before', deck: { slides: [{ id: 'slide', notes: 'before' }] } };
  for (const [method, args] of [
    ['addComment', ['slide', {}]], ['replyComment', ['slide', 'parent', {}]],
    ['resolveComment', ['slide', 'parent', false]], ['removeComment', ['slide', 'parent']],
    ['modernComment', ['slide', { type: 'remove', comment_id: 'parent' }]], ['setTableHeaders', ['slide', 'table', 'both']],
    ['setAccessibility', ['slide', 'element', null]], ['setReadingOrder', ['slide', ['element']]],
    ['refreshFields', ['2026-09-17']], ['updateNotes', ['slide', 'after']],
  ]) {
    let finish; let calls = 0;
    const session = new DocumentSession(async (request) => {
      calls += 1;
      assert.equal(request.op === 'transaction' ? request.transaction.expected_revision : request.expected_revision, 2);
      return new Promise((resolveReply) => { finish = resolveReply; });
    }, initial);
    await assert.rejects(() => session[method](...args, { expectedRevision: 1 }), /Revision conflict/);
    assert.equal(calls, 0);
    const controller = new AbortController(); controller.abort();
    await assert.rejects(() => session[method](...args, { signal: controller.signal }), /cancelled/i);
    assert.equal(calls, 0);
    const late = new AbortController();
    const pending = session[method](...args, { expectedRevision: 2, signal: late.signal });
    const rejected = assert.rejects(pending, /cancelled/i);
    await assert.rejects(() => session.updateNotes('slide', 'overlap'), /busy/);
    late.abort(); finish({ document: { ...initial, revision: 3, hash: 'candidate' }, receipt: { inverse: [] }, warnings: ['z-order'] });
    await rejected;
    assert.deepEqual(session.document, initial);
    assert.equal(session.canUndo, false); assert.equal(session.busy, false);
  }
});

test('review API source files retain exactly one UTF-8 BOM', async () => {
  const files = ['crates/aislide-core/src/protocol.rs', 'crates/aislide-core/src/authoring_ops.rs', 'crates/aislide-core/src/comments.rs', 'crates/aislide-core/src/modern_comments.rs', 'crates/aislide-core/src/review.rs', 'crates/aislide-core/tests/review_api.rs', 'crates/aislide-core/tests/review_features.rs', 'apps/studio/src/ReviewPanel.tsx', 'tests/e2e/editing-workflows.spec.ts', 'packages/client/index.mjs', 'packages/client/index.d.mts', 'packages/client/types.ts', 'tools/mcp.mjs', 'tools/client.test.mjs', 'tools/mcp-poc.test.mjs'];
  for (const path of files) {
    const bytes = await readFile(new URL(`../${path}`, import.meta.url));
    assert.equal(bytes.subarray(0, 3).toString('hex'), 'efbbbf', `${path}: missing BOM`);
    assert.notEqual(bytes.subarray(3, 6).toString('hex'), 'efbbbf', `${path}: duplicate BOM`);
    assert.doesNotThrow(() => new TextDecoder('utf-8', { fatal: true }).decode(bytes), `${path}: invalid UTF-8`);
  }
});

// A session over a transport that answers every change with one more slide, a new hash and a receipt.
function countingSession(options) {
  const slide = { id: 'slide-1', title: 'One', background: 'FFFFFF', elements: [], notes: '' };
  const initial = { version: 1, id: 'getters', revision: 0, hash: 'hash-0', sources: [], bindings: [],
    deck: { version: 1, title: 'Getters', width: 1280, height: 720, slides: [slide] } };
  let calls = 0;
  const transport = async () => {
    calls += 1;
    const slides = [slide, ...Array.from({ length: calls }, (_, index) => ({ ...slide, id: `added-${index + 1}` }))];
    return { document: { ...initial, revision: calls, hash: `hash-${calls}`, deck: { ...initial.deck, slides } },
      receipt: { document_id: initial.id, after_hash: `hash-${calls}`, inverse: [] } };
  };
  return { initial, transport, session: new DocumentSession(transport, initial, options) };
}

test('a session reads its revision, hash and slide count without copying the document, and its view is its own document', async () => {
  const { initial, session } = countingSession();
  assert.equal(session.revision, 0); assert.equal(session.hash, 'hash-0'); assert.equal(session.slideCount, 1);
  const view = session.view;
  assert.equal(session.view, view, 'the view is the same object at every read');
  assert.notEqual(view, initial, 'the session keeps a document of its own, not the one it was made from');
  assert.deepEqual(view, initial);
  // document stays the copying getter: a caller may change what it returns.
  const copy = session.document;
  assert.notEqual(copy, view); assert.notEqual(session.document, copy); assert.deepEqual(copy, view);
  copy.deck.title = 'Changed by the caller'; copy.deck.slides.push({ id: 'extra' });
  assert.equal(session.view.deck.title, 'Getters'); assert.equal(session.slideCount, 1);
  // A change answers with a copy, and replaces the document of the session: the view read before stays as it was.
  const changed = await session.transact([]);
  assert.notEqual(changed, session.view); assert.deepEqual(changed, session.view);
  assert.equal(session.revision, 1); assert.equal(session.hash, 'hash-1'); assert.equal(session.slideCount, 2);
  assert.equal(session.hash, session.document.hash); assert.equal(session.slideCount, session.document.deck.slides.length);
  assert.equal(view.revision, 0); assert.equal(view.hash, 'hash-0'); assert.equal(view.deck.slides.length, 1);
  const undone = await session.undo();
  assert.notEqual(undone, session.view); assert.deepEqual(undone, session.view);
});

test('copyResults: false answers a change with the document of the session instead of a copy', async () => {
  const { initial, transport, session } = countingSession({ copyResults: false });
  assert.equal(await session.transact([]), session.view);
  assert.equal(await session.undo(), session.view);
  assert.equal(await session.redo(), session.view);
  assert.equal(await session.setCapacityProfile('standard'), session.view);
  // The copying getter and the recovery envelope still hand out copies.
  assert.notEqual(session.document, session.view);
  assert.notEqual(session.recoveryEnvelope.document, session.view);
  // A client made with the option passes it to the sessions it makes, and without it they copy.
  const direct = await new AislideClient(async request => request.op === 'verify_recovery' ? initial : transport(), { copyResults: false }).recoverPresentation(initial);
  assert.equal(await direct.transact([]), direct.view);
  const copying = await new AislideClient(async request => request.op === 'verify_recovery' ? initial : transport()).recoverPresentation(initial);
  assert.notEqual(await copying.transact([]), copying.view);
});

test('the Undo history keeps the receipts that fit 30 entries and 4 MiB of UTF-8 JSON, as an encoding of the whole history does', async () => {
  const LIMIT = 4 * 1024 * 1024;
  const bytes = history => new TextEncoder().encode(JSON.stringify(history)).length;
  const receipt = (index, value) => ({ document_id: 'history', after_hash: `hash-${index}`, inverse: [{ op: 'replace', path: '/deck/title', value }] });
  const run = async values => {
    const initial = { id: 'history', revision: 0, hash: 'initial', deck: { slides: [] } };
    let calls = 0;
    const session = new DocumentSession(async () => {
      calls += 1;
      return { document: { ...initial, revision: calls, hash: `hash-${calls}` }, receipt: receipt(calls, values[calls - 1]) };
    }, initial);
    // What the session did before it added up the sizes: encode the whole history after every change.
    const expected = [];
    let limited = false;
    for (let index = 0; index < values.length; index += 1) {
      await session.transact([]);
      expected.push(receipt(index + 1, values[index]));
      while (expected.length > 30 || bytes(expected) > LIMIT) { expected.shift(); limited = true; }
      assert.deepEqual(session.recoveryEnvelope.past, expected, `after change ${index + 1}`);
      assert.equal(session.historyBoundary, limited ? 'history_limit' : null, `after change ${index + 1}`);
      assert.equal(session.canUndo, expected.length > 0);
    }
    return session;
  };
  // Characters of one to four UTF-8 bytes, a lone surrogate (six bytes once JSON escapes it), quotes and control characters (escaped),
  // receipts that fill the size alone, and more than 30 small ones.
  const values = [
    'plain', 'é'.repeat(700_000), '界'.repeat(500_000), '😀'.repeat(300_000), '\ud800'.repeat(200_000), '"\n\u0001'.repeat(100_000),
    'a'.repeat(LIMIT), 'b', 'c'.repeat(LIMIT - 200), 'd', 'e', '界'.repeat(1_400_000), 'f',
    ...Array.from({ length: 36 }, (_, index) => `small ${index}`), 'g'.repeat(2_000_000), 'h'.repeat(2_000_000), 'i'.repeat(2_000_000),
  ];
  await run(values);
  // The limit to the byte: two receipts whose history is exactly 4 MiB both stay, and one more byte drops the older one.
  const frame = bytes([receipt(1, ''), receipt(2, '')]);
  const half = Math.floor((LIMIT - frame) / 2);
  const exact = await run(['x'.repeat(half), 'y'.repeat(LIMIT - frame - half)]);
  assert.equal(bytes(exact.recoveryEnvelope.past), LIMIT); assert.equal(exact.recoveryEnvelope.past.length, 2);
  const over = await run(['x'.repeat(half), 'y'.repeat(LIMIT - frame - half + 1)]);
  assert.equal(over.recoveryEnvelope.past.length, 1); assert.equal(over.historyBoundary, 'history_limit');
  // Redo receipts are kept by the same rule.
  const session = await run(['one', 'two', 'three']);
  await session.undo(); await session.undo();
  assert.equal(session.recoveryEnvelope.past.length, 1); assert.equal(session.recoveryEnvelope.future.length, 2);
});

test('a request is measured in UTF-8 bytes, the same with Buffer and without it', async () => {
  // One to four bytes a character, and a lone surrogate, which JSON escapes.
  const text = 'aé界😀\ud800';
  const request = { op: 'sample', text };
  const { payload, bytes } = encodeSizedCoreRequest(request);
  assert.equal(payload, encodeCoreRequest(request));
  assert.equal(bytes, new TextEncoder().encode(payload).length); assert.equal(bytes, Buffer.byteLength(payload, 'utf8'));
  assert.ok(bytes > payload.length, 'bytes, not characters');
  // The limit of the legacy profile, 4 MiB, to the byte.
  const limit = 4 * 1024 * 1024;
  const frame = encodeSizedCoreRequest({ op: 'sample', capacity_profile: 'legacy', extra: '' }).bytes;
  const fits = '界'.repeat(Math.floor((limit - frame) / 3)) + 'a'.repeat((limit - frame) % 3);
  assert.equal(encodeSizedCoreRequest({ op: 'sample', capacity_profile: 'legacy', extra: fits }).bytes, limit);
  assert.throws(() => encodeCoreRequest({ op: 'sample', capacity_profile: 'legacy', extra: `${fits}a` }), /capacity byte limit/);
  // A browser has no Buffer: the package then encodes the text to count it, with the same result.
  const script = [
    'delete globalThis.Buffer;',
    'const { encodeSizedCoreRequest, DocumentSession } = await import(process.argv[1]);',
    'const limit = 4 * 1024 * 1024;',
    'const frame = encodeSizedCoreRequest({ op: "sample", capacity_profile: "legacy", extra: "" }).bytes;',
    'const fits = "界".repeat(Math.floor((limit - frame) / 3)) + "a".repeat((limit - frame) % 3);',
    'let refused = false;',
    'try { encodeSizedCoreRequest({ op: "sample", capacity_profile: "legacy", extra: fits + "a" }); } catch { refused = true; }',
    'let calls = 0;',
    'const initial = { id: "history", revision: 0, hash: "initial", deck: { slides: [] } };',
    'const session = new DocumentSession(async () => { calls += 1; return { document: { ...initial, revision: calls, hash: "hash-" + calls },',
    '  receipt: { document_id: "history", after_hash: "hash-" + calls, inverse: [{ op: "replace", path: "/deck/title", value: calls === 2 ? "界".repeat(1400000) : "before" }] } }; }, initial);',
    'await session.transact([]); await session.transact([]);',
    'process.stdout.write(JSON.stringify({ buffer: typeof globalThis.Buffer, bytes: encodeSizedCoreRequest({ op: "sample", text: process.argv[2] }).bytes,',
    '  exact: encodeSizedCoreRequest({ op: "sample", capacity_profile: "legacy", extra: fits }).bytes, refused, boundary: session.historyBoundary, undo: session.canUndo }));',
  ].join('\n');
  const { stdout } = await promisify(execFile)(process.execPath, ['--input-type=module', '-e', script, new URL('../packages/client/index.mjs', import.meta.url).href, 'aé界😀']);
  assert.deepEqual(JSON.parse(stdout), { buffer: 'undefined', bytes: encodeSizedCoreRequest({ op: 'sample', text: 'aé界😀' }).bytes, exact: limit, refused: true, boundary: 'history_limit', undo: false });
});

test('issue163 the SDK names the place of half of a surrogate pair, and undo and redo give the document with its hash', async () => {
  const session = await new AislideClient(requestCore).createPresentation('surrogate', 'Synthetic');
  const element = (id, text) => ({ type: 'text', id, x: 64, y: 64, width: 400, height: 60, text, font_size: 20, color: '000000', bold: false });
  const add = elements => session.applyOperations([{ op: 'add_elements', slide_id: 'slide-1', elements }]);
  await assert.rejects(() => add([element('half', 'cut \ud83d')]), /operations\[0\]\.elements\[0\]\.text has half of a surrogate pair \(U\+D83D\).*send the whole character/);
  const before = session.document.hash;
  await add([element('whole', '\u{1f600}')]);
  const after = session.document.hash;
  assert.equal((await session.undo()).hash, before);
  assert.equal((await session.redo()).hash, after);
});

/** A saved deck as PowerPoint leaves it with an equation, which it keeps in two forms, or with one among the words of the first text. */
async function byPowerPoint(base64, addition, name = 'Formula') {
  const { unzipSync, zipSync } = await import('fflate');
  const entries = unzipSync(Buffer.from(base64, 'base64')), slide = 'ppt/slides/slide1.xml';
  const box = body => `<p:sp><p:nvSpPr><p:cNvPr id="90" name="${name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm><a:off x="6667500" y="3810000"/><a:ext cx="2857500" cy="1143000"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></p:spPr><p:txBody><a:bodyPr/><a:lstStyle/><a:p>${body}</a:p></p:txBody></p:sp>`;
  const space = 'xmlns:a14="http://schemas.microsoft.com/office/drawing/2010/main"';
  const math = '<m:oMath xmlns:m="http://schemas.openxmlformats.org/officeDocument/2006/math"><m:r><m:t>x</m:t></m:r></m:oMath></a14:m>';
  const forms = `<mc:AlternateContent xmlns:mc="http://schemas.openxmlformats.org/markup-compatibility/2006"><mc:Choice ${space} Requires="a14">${box(`<a14:m>${math}`)}</mc:Choice><mc:Fallback>${box('<a:r><a:rPr lang="en-US"/><a:t>x</a:t></a:r>')}</mc:Fallback></mc:AlternateContent>`;
  const xml = new TextDecoder().decode(entries[slide]);
  const changed = addition === 'equation' ? xml.replace('</p:spTree>', `${forms}</p:spTree>`) : xml.replace('Words of first</a:t></a:r>', `$&<a14:m ${space}>${math}`);
  assert.notEqual(changed, xml);
  entries[slide] = new TextEncoder().encode(changed);
  return Buffer.from(zipSync(entries)).toString('base64');
}

test('changes of the page and of a font name what they leave in an opened file as it is', async () => {
  const client = new AislideClient(requestCore);
  const created = await client.createPresentation('left-alone', 'Left alone');
  const words = (id, y) => ({ type: 'text', id, x: 80, y, width: 400, height: 60, text: `Words of ${id}`, font_size: 24, color: '202525', bold: false, format: { font_family: 'Arial' } });
  await created.applyOperations([{ op: 'add_elements', slide_id: 'slide-1', elements: [words('first', 80), words('second', 200)] }]);
  const { base64 } = await created.exportPresentation();
  const said = session => session.renderWarnings.warnings.map(({ code, page_index, element_id }) => [code, page_index, element_id]);
  const steps = [
    ['equation', session => session.resizeCanvas({ width: 960, height: 540, mode: 'scale' }), [['NATIVE_OBJECT_NOT_RESIZED', 0, 'Formula']], ['Arial', 'Arial']],
    ['words', session => session.replaceFont('Arial', 'Verdana'), [['FONT_TEXT_KEPT', 0, 'first']], ['Arial', 'Verdana']],
  ];
  for (const [addition, change, expected, fonts] of steps) {
    const { session, warnings } = await client.openPresentation(addition, await byPowerPoint(base64, addition));
    assert.equal(warnings.some(warning => warning.includes('a text with an equation')), addition === 'equation', warnings.join('\n'));
    const opened = session.document;
    await change(session);
    assert.deepEqual([said(session), session.document.deck.slides[0].elements.map(({ format }) => format.font_family)], [expected, fonts], addition);
    await session.undo();
    assert.deepEqual([session.document.hash, session.renderWarnings], [opened.hash, null], `${addition}: one step back`);
  }

  // A deck of AISlide has nothing that would stay.
  await created.resizeCanvas({ width: 960, height: 540, mode: 'scale' });
  await created.replaceFont('Arial', 'Verdana');
  assert.equal(created.renderWarnings, null);
});

test('a long name costs no report of what an edit did', async () => {
  const client = new AislideClient(requestCore);
  for (const id of ['n'.repeat(80), '\u{1f600}'.repeat(41)]) {
    const session = await client.createPresentation('long-names', 'Long names');
    const words = (id, y) => ({ type: 'text', id, x: 80, y, width: 400, height: 60, text: 'Words', font_size: 24, color: '202525', bold: false });
    const table = { type: 'table', id: 'other', x: 80, y: 300, width: 400, height: 120, rows: [['A', 'B'], ['1', '2']], font_size: 14 };
    await session.applyOperations([{ op: 'add_elements', slide_id: 'slide-1', elements: [words(id, 80), words('second', 200), table] }]);
    const said = () => [session.renderWarnings.status, session.renderWarnings.warnings.map(({ code, element_id }) => [code, element_id])];
    await session.replaceTextContent('slide-1', { id, text: 'many words '.repeat(80) });
    assert.deepEqual(said(), ['complete', [['TEXT_OVERFLOW', id]]]);
    await session.applyOperations([{ op: 'remove_elements', slide_id: 'slide-1', ids: [id] }]);
    assert.deepEqual([session.removedElements.status, session.removedElements.removed], ['complete', [{ slide_id: 'slide-1', requested: [id], cascaded: [] }]]);
    await session.applyOperations([{ op: 'add_elements', slide_id: 'slide-1', elements: [{ ...table, id, y: 450 }] }]);
    await session.editTable('slide-1', { id, operations: [{ op: 'set_cell_style', row: 1, column: 1, style: { fill: 'FF0000' } }, { op: 'replace_cell_style', row: 1, column: 1, style: {} }] });
    assert.deepEqual(said(), ['complete', [['TABLE_STYLE_CLEARED', `${id}[1,1]`]]]);
    await session.removeElements('slide-1', [id]);
    const { session: opened } = await client.openPresentation('opened', await byPowerPoint((await session.exportPresentation()).base64, 'equation', id));
    await opened.resizeCanvas({ width: 960, height: 540, mode: 'scale' });
    assert.deepEqual([opened.renderWarnings.status, opened.renderWarnings.warnings.filter(({ code }) => code === 'NATIVE_OBJECT_NOT_RESIZED').map(({ element_id, message }) => [element_id, message.startsWith(`${id} on slide 1 `)])], ['complete', [[id, true]]]);
  }
});

test('SDK lays a diagram out for the fonts of a theme and for a frame', async () => {
  const sent = [];
  const client = new AislideClient((request, options) => { sent.push(request); return requestCore(request, options); });
  const theme = (await client.designPresets()).find(({ id }) => id === 'luxury').design.theme;
  const layout = { x: 80, y: 160, width: 520, height: 480 };
  const nodes = ['Request received', 'Check of the contents', 'Approval by the manager', 'Answer to the customer'].map((label, index) => ({ id: `n${index}`, label }));
  const edges = nodes.slice(1).map((node, index) => ({ id: `e${index}`, source: nodes[index].id, target: node.id }));
  const input = { version: 1, title: 'Path of a request', nodes, edges };
  const plain = await client.layoutGraph(input), themed = await client.layoutGraph(input, { theme });
  assert.deepEqual(sent.splice(1).map(({ theme, layout }) => [theme?.fonts?.major, layout]), [[undefined, undefined], [theme.fonts.major, undefined]]);
  const down = await client.transformGraph(themed, [{ op: 'arrange', direction: 'down' }], { theme, layout });
  assert.deepEqual(sent.splice(1).map(({ op, theme, layout }) => [op, theme?.fonts?.major, layout]), [['transform_graph', theme.fonts.major, layout]]);
  for (const [spec, look] of [[plain, undefined], [themed, theme], [down, theme]]) {
    assert.deepEqual(spec.nodes.map(({ id }) => id).sort(), nodes.map(({ id }) => id));
    const drawn = await client.createGraph({ id: 'graph', spec, ...(look && { theme: look }) });
    assert.ok(nodes.every(({ label }) => drawn.children.some(element => element.text?.replace(/\s+/g, ' ').includes(label))), JSON.stringify(drawn.children.map(({ text }) => text)));
  }
});
