import test from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { randomUUID } from 'node:crypto';
import { registerHooks } from 'node:module';
import { requestCore, coreTimeout, coreLanes, coreConcurrency, MAX_REQUEST_BYTES } from './core-client.mjs';
import { CAPACITY_PROFILES } from '../packages/client/index.mjs';

test('managed batch timeout scales with bounded work without changing ordinary requests', () => {
  const batch = count => ({ op: 'apply_operations', operations: Array.from({ length: count }, () => ({ op: 'add_part' })) });
  assert.equal(coreTimeout({ op: 'sample' }), 20000);
  assert.equal(coreTimeout({ op: 'apply_operations', operations: [{ op: 'set_frame' }] }), 20000);
  assert.equal(coreTimeout({ op: 'transaction' }, 4 * 1048576 + 1), 120000);
  assert.equal(coreTimeout({ op: 'verify_session_recovery' }), 120000);
  assert.equal(coreTimeout(batch(1)), 65000);
  assert.equal(coreTimeout(batch(21)), 165000);
  assert.equal(coreTimeout(batch(128)), 300000);
  assert.equal(coreTimeout(batch(129)), 300000);
  assert.equal(coreTimeout(batch(1), 5 * 1048576), 120000);
  for (const op of ['insert_part', 'update_part', 'insert_graph', 'update_graph', 'apply_graph']) assert.equal(coreTimeout({ op }), 65000);
  for (const op of ['generate', 'text_assist', 'segment_image']) assert.equal(coreTimeout({ op }), 310000);
  assert.equal(coreTimeout({ op: 'apply_operations', operations: null }), 20000);
  assert.equal(coreTimeout({ op: 'sample', timeout: Infinity }), 20000);
});

test('accessibility updates receive a finite authoring budget without changing ordinary requests', () => {
  assert.equal(coreTimeout({ op: 'set_accessibility' }), 65000);
  assert.equal(coreTimeout({ op: 'apply_operations', operations: [{ op: 'set_accessibility' }] }), 65000);
  assert.equal(coreTimeout({ op: 'apply_operations', operations: [{ op: 'update_notes' }, { op: 'set_table_headers' }] }), 20000);
  assert.equal(coreTimeout({ op: 'set_accessibility' }, 5 * 1048576), 120000);
  assert.equal(coreTimeout({ op: 'set_accessibility', timeout: Infinity }), 65000);
  assert.equal(coreTimeout({ op: 'sample' }), 20000);
});

test('document work and read-only rendering receive finite size-aware time budgets', () => {
  const document = { deck: { slides: Array.from({ length: 42 }, () => ({ elements: Array.from({ length: 32 }, () => ({ type: 'text' })) })) } };
  for (const op of ['transaction', 'apply_operations', 'measure_layout', 'preflight_presentation']) assert.equal(coreTimeout({ op, document }, 3653348), 80000, op);
  assert.equal(coreTimeout({ op: 'apply_operations', document, operations: [{ op: 'add_graph' }] }), 80000);
  assert.equal(coreTimeout({ op: 'open_presentation' }, 1461087), 60000);
  assert.equal(coreTimeout({ op: 'import_document' }, 1048576), 60000);
  assert.equal(coreTimeout({ op: 'preview_presentation', document, options: { page_indices: [0] } }), 80000);
  assert.equal(coreTimeout({ op: 'preview_presentation', document, options: { page_indices: [0,1,2,3,4,5,6,7] } }), 95000);
  assert.equal(coreTimeout({ op: 'preview_presentation', options: { page_indices: [0] } }), 60000);
  for (const op of ['preview_slide_revision', 'prepare_delivery']) assert.equal(coreTimeout({ op }), 120000, op);
  const nested = { deck: { slides: [{ elements: [{ type: 'group', children: Array.from({ length: 1344 }, () => ({ type: 'text' })) }] }] } };
  assert.equal(coreTimeout({ op: 'transaction', document: nested }), 80000);
  assert.equal(coreTimeout({ op: 'transaction', document: { deck: { slides: Array.from({ length: 10000 }, () => ({ elements: [] })) } } }), 180000);
  assert.equal(coreTimeout({ op: 'transaction' }, 96 * 1048576), 180000);
  assert.equal(coreTimeout({ op: 'sample' }, Number.NaN), 20000);
  assert.equal(coreTimeout({ op: 'transaction', document, timeout: Infinity }), 80000);
  assert.equal(coreTimeout({ op: 'apply_operations', document, operations: Array.from({ length: 128 }, () => ({ op: 'add_graph' })) }), 300000);
});

test('timeout diagnostics separate elapsed time limits and read-only outcomes', async () => {
  const bridge = await import('./core-client.mjs');
  assert.equal(typeof bridge.coreTimeoutMessage, 'function');
  const preview = bridge.coreTimeoutMessage({ op: 'preview_presentation' }, 20000, 29526);
  assert.match(preview, /preview.*timed out after 29\.5 seconds elapsed.*limit 20 seconds/i);
  assert.match(preview, /preview interrupted.*no document changes/i);
  assert.doesNotMatch(preview, /session was not committed/);
  const opened = bridge.coreTimeoutMessage({ op: 'open_presentation' }, 60000, 62500);
  assert.match(opened, /62\.5 seconds elapsed.*limit 60 seconds/);
  assert.match(opened, /no presentation was opened/);
  assert.match(bridge.coreTimeoutMessage({ op: 'import_document' }, 60000, 62500), /no presentation was opened/);
  const changed = bridge.coreTimeoutMessage({ op: 'transaction' }, 80000, 81350);
  assert.match(changed, /81\.4 seconds elapsed.*limit 80 seconds.*session was not committed/);
  for (const op of ['measure_layout', 'preflight_presentation', 'preview_slide_revision', 'prepare_delivery', 'validate']) assert.match(bridge.coreTimeoutMessage({ op }, 80000, 80000), /no document changes/);
});

test('recipe preview uses the finite composite budget and reports no document changes', async () => {
  const bridge = await import('./core-client.mjs');
  assert.equal(coreTimeout({ op: 'preview_recipe', max_dimension: 1600 }), 120000);
  assert.equal(coreTimeout({ op: 'preview_recipe', timeout: Infinity }), 120000);
  assert.match(bridge.coreTimeoutMessage({ op: 'preview_recipe' }, 120000, 120500), /read-only.*120\.5 seconds elapsed.*no document changes/i);
  assert.equal(coreTimeout({ op: 'sample' }), 20000);
});

test('an operator can select an isolated local core binary without request-controlled paths', async () => {
  const bridge = await import('./core-client.mjs');
  assert.equal(typeof bridge.coreBinary, 'function');
  const selected = process.platform === 'win32' ? 'C:\\isolated\\aislide.exe' : '/isolated/aislide';
  assert.equal(bridge.coreBinary(selected), selected);
  assert.match(bridge.coreBinary(''), /target[\\/]dev-opt[\\/]aislide/);
  for (const value of ['relative/aislide', '\\\\server\\share\\aislide.exe', '//server/share/aislide', 'https://example.test/aislide']) {
    assert.throws(() => bridge.coreBinary(value), /absolute local path/i);
  }
});

test('the bridge returns the real Rust sample', async () => {
  const report = await requestCore({ op: 'sample' });
  assert.equal(report.sections.length, 12);
  assert.deepEqual(await requestCore({ op: 'capacity_profiles' }), { default: 'large', ...CAPACITY_PROFILES });
});

test('the bridge compiles and exports with the shared core', async () => {
  const report = await requestCore({ op: 'sample' });
  const { deck } = await requestCore({ op: 'compile', report });
  const result = await requestCore({ op: 'export', deck });
  assert.equal(Buffer.from(result.base64, 'base64').subarray(0, 2).toString(), 'PK');
});

test('the bridge rejects oversized inputs and already-cancelled work', async () => {
  await assert.rejects(requestCore({ payload: 'a'.repeat(MAX_REQUEST_BYTES) }), /limit|large/i);
  const controller = new AbortController();
  controller.abort();
  await assert.rejects(requestCore({ op: 'sample' }, { signal: controller.signal }), /cancel|abort/i);
});

test('the bridge surfaces a Rust protocol error', async () => {
  await assert.rejects(requestCore({ op: 'execute_shell' }), /unknown variant|unknown operation/i);
});

test('phase5 background recovery has one isolated worker and does not block normal editing requests', async () => {
  const request = { op: 'prepare_recovery', state: { version: 2, enabled: false, generation: 0, consent_epoch: 0, entries: [] }, expected_generation: 0, action: { op: 'open' }, now_ms: 1000 };
  const pending = requestCore(request);
  const editing = requestCore({ op: 'sample' });
  const competing = assert.rejects(requestCore(request), /busy/i);
  const [result, report] = await Promise.all([pending, editing, competing]);
  assert.equal(result.state.enabled, false);
  assert.equal(report.sections.length, 12);
});

test('phase3 read-only preview has a bounded separate worker without blocking editing', async () => {
  const input = { op: 'render_element_preview', element: { type: 'text', id: 'wordart', x: 0, y: 0, width: 300, height: 180, text: 'office affinity', font_size: 30, bold: true, color: '087F73', visual: { text_warp: 'wave2' } } };
  const pending = requestCore(input);
  const normal = requestCore({ op: 'sample' });
  const competing = assert.rejects(requestCore(input), /busy/i);
  const [preview, report] = await Promise.all([pending, normal, competing]);
  assert.ok(preview.svg.includes('<path'));
  assert.equal(preview.office_parity_verified, false);
  assert.equal(report.sections.length, 12);
});

test('the admission rule runs as many editing requests as the concurrency says and gives a request that runs alone the whole lane', async () => {
  const lanes = coreLanes();
  const sample = { op: 'sample' };
  assert.equal(lanes.concurrency(), 1);
  for (const value of [0, 9, 1.5, '2', null]) assert.throws(() => lanes.concurrency(value), /integer from 1 to 8/);
  assert.equal(lanes.concurrency(3), 3);
  const places = [await lanes.enter(sample, 100), await lanes.enter(sample, 100), await lanes.enter(sample, 100)];
  await assert.rejects(lanes.enter(sample, 100), /Core is busy/);
  assert.throws(() => lanes.concurrency(2), /while a request runs/);
  // The two background lanes keep one request each, whatever the concurrency.
  const recovery = await lanes.enter({ op: 'prepare_recovery' }, 100);
  await assert.rejects(lanes.enter({ op: 'verify_recovery_record' }, 100), /Core is busy/);
  const chart = await lanes.enter({ op: 'render_element_preview' }, 100);
  await assert.rejects(lanes.enter({ op: 'compute_chart_presentation' }, 100), /Core is busy/);
  recovery();
  chart();
  // A place given back twice is free once.
  places[0]();
  places[0]();
  const again = await lanes.enter(sample, 100);
  await assert.rejects(lanes.enter(sample, 100), /Core is busy/);
  // A payload above 16 MiB, and a request that calls a model, need every place of the lane.
  await assert.rejects(lanes.enter(sample, 16 * 1048576 + 1), /Core is busy/);
  await assert.rejects(lanes.enter({ op: 'segment_image' }, 100), /Core is busy/);
  again();
  places[1]();
  places[2]();
  for (const [request, bytes] of [[sample, 16 * 1048576 + 1], [{ op: 'segment_image' }, 100], [{ op: 'generate' }, 100], [{ op: 'text_assist' }, 100]]) {
    const alone = await lanes.enter(request, bytes);
    await assert.rejects(lanes.enter(sample, 100), /Core is busy/);
    alone();
  }
  const exact = await lanes.enter(sample, 16 * 1048576);
  const beside = await lanes.enter(sample, 100);
  exact();
  beside();
  assert.equal(lanes.concurrency(1), 1);
});

test('a caller with a queue of its own is asked for a place first and gets it back in every outcome', async () => {
  const lanes = coreLanes();
  lanes.concurrency(2);
  const asked = [];
  const returned = [];
  const admit = async place => { asked.push(place); return () => returned.push(place.units); };
  const leave = await lanes.enter({ op: 'sample' }, 10, { admit });
  assert.deepEqual(asked, [{ lane: 'editing', units: 1, capacity: 2 }]);
  // A queue that admits more than the lane holds: the bridge still refuses, and the place goes back to the queue.
  await assert.rejects(lanes.enter({ op: 'generate' }, 10, { admit }), /Core is busy/);
  assert.deepEqual(asked[1], { lane: 'editing', units: 2, capacity: 2 });
  assert.deepEqual(returned, [2]);
  leave();
  assert.deepEqual(returned, [2, 1]);
  await assert.rejects(lanes.enter({ op: 'sample' }, 10, { admit: async () => { throw new Error('Synthetic queue refusal'); } }), /Synthetic queue refusal/);
  // Cancelled while it waited in the queue: the request does not start.
  const controller = new AbortController();
  await assert.rejects(lanes.enter({ op: 'sample' }, 10, { signal: controller.signal, admit: async place => { controller.abort(); return admit(place); } }), /Operation cancelled/);
  assert.deepEqual(returned, [2, 1, 1]);
  const free = [await lanes.enter({ op: 'sample' }, 10), await lanes.enter({ op: 'sample' }, 10)];
  free.forEach(place => place());
  assert.deepEqual((await lanes.enter({ op: 'prepare_recovery' }, 10, { admit }), asked.at(-1)), { lane: 'recovery', units: 1, capacity: 1 });
});

test('the concurrency does not change while a request waits for its place, so a request that runs alone gets the whole lane', async () => {
  const lanes = coreLanes();
  const turn = Promise.withResolvers();
  const asked = [];
  // A request that runs alone waits in the queue of its caller. It asked for the one unit that the lane has.
  const alone = lanes.enter({ op: 'generate' }, 10, { admit: async place => { asked.push(place); await turn.promise; return () => asked.push('returned'); } });
  assert.deepEqual(asked, [{ lane: 'editing', units: 1, capacity: 1 }]);
  // With two places that unit would be half of the lane, and an ordinary request would run beside the one that has to run alone.
  assert.throws(() => lanes.concurrency(2), /cannot change while a request runs or waits for its place/);
  assert.equal(lanes.concurrency(), 1);
  turn.resolve();
  const leave = await alone;
  await assert.rejects(lanes.enter({ op: 'sample' }, 10), /Core is busy/);
  assert.throws(() => lanes.concurrency(2), /cannot change while a request runs or waits for its place/);
  leave();
  assert.equal(asked.at(-1), 'returned');
  // A request that its queue refused waits no longer, and the lane is free: the concurrency can change again.
  await assert.rejects(lanes.enter({ op: 'sample' }, 10, { admit: async () => { throw new Error('Synthetic queue refusal'); } }), /Synthetic queue refusal/);
  assert.equal(lanes.concurrency(2), 2);
  const both = [await lanes.enter({ op: 'sample' }, 10), await lanes.enter({ op: 'sample' }, 10)];
  both.forEach(place => place());
  assert.equal(lanes.concurrency(1), 1);
});

test('with a concurrency of two the bridge runs two core processes side by side and rejects a third request', async () => {
  assert.equal(coreConcurrency(), 1);
  coreConcurrency(2);
  const running = [requestCore({ op: 'sample' }), requestCore({ op: 'capacity_profiles' })];
  try {
    await assert.rejects(requestCore({ op: 'sample' }), /Core is busy/);
    const [report, profiles] = await Promise.all(running);
    assert.equal(report.sections.length, 12);
    assert.equal(profiles.default, 'large');
  } finally {
    await Promise.allSettled(running);
    coreConcurrency(1);
  }
  // The caller's queue is asked before the process starts and gets the place back when it ends.
  const order = [];
  const report = await requestCore({ op: 'sample' }, { admit: async place => { order.push(place); return () => order.push('returned'); } });
  assert.equal(report.sections.length, 12);
  assert.deepEqual(order, [{ lane: 'editing', units: 1, capacity: 1 }, 'returned']);
});

test('a request that waits in the queue of its caller does not keep its encoded form and is encoded again when its turn comes', async () => {
  // The admission rule hands the queue the means to say that the request has to wait; nothing is said for a request that does not.
  const lanes = coreLanes();
  let told = 0;
  const waits = async (_place, queued) => { queued(); return () => {}; };
  (await lanes.enter({ op: 'sample' }, 10, { admit: waits, queued: () => { told += 1; } }))();
  (await lanes.enter({ op: 'sample' }, 10, { admit: async () => () => {}, queued: () => { told += 1; } }))();
  (await lanes.enter({ op: 'sample' }, 10, { admit: waits }))();
  assert.equal(told, 1);

  // Only an encoding reads capacity_profile, so its reads count the encodings of this request.
  let reads = 0;
  const request = { op: 'sample', get capacity_profile() { reads += 1; return 'large'; } };
  assert.equal((await requestCore(request)).sections.length, 12);
  const once = reads;
  assert.ok(once > 0);
  assert.equal((await requestCore(request, { admit: async () => () => {} })).sections.length, 12);
  assert.equal(reads, 2 * once, 'a request that found its place at once is encoded once');
  const returned = [];
  const queue = async (place, queued) => { queued(); await new Promise(resolve => setImmediate(resolve)); return () => returned.push(place.units); };
  assert.equal((await requestCore(request, { admit: queue })).sections.length, 12);
  assert.equal(reads, 4 * once, 'a request that waited is encoded again: it held no encoded form meanwhile');
  assert.deepEqual(returned, [1]);

  // The place was given for the request as it was measured. One that belongs elsewhere when its turn comes is refused and gives the place back.
  const changed = { op: 'sample' };
  await assert.rejects(requestCore(changed, { admit: async (place, queued) => { queued(); changed.op = 'generate'; return () => returned.push(place.units); } }), /changed while it waited/);
  assert.deepEqual(returned, [1, 1]);
  assert.equal((await requestCore({ op: 'sample' })).sections.length, 12, 'the lane is free again');
});

test('a cancelled request keeps its place in the lane until its core process has closed', async () => {
  // A core client of its own whose processes this test watches: it starts the real core, and cancels the request once the process runs.
  const key = `aislide-core-client-${randomUUID()}`;
  const entry = new URL(`./core-client.mjs?${key}`, import.meta.url).href;
  const order = [];
  const controller = new AbortController();
  globalThis[key] = { execFile: (...args) => {
    const child = execFile(...args);
    child.once('spawn', () => { order.push('process started'); controller.abort(); });
    child.once('close', () => order.push('process closed'));
    return child;
  } };
  const hooks = registerHooks({ resolve(specifier, context, nextResolve) {
    if (context.parentURL !== entry || specifier !== 'node:child_process') return nextResolve(specifier, context);
    return { url: `data:text/javascript,${encodeURIComponent(`export const execFile = globalThis[${JSON.stringify(key)}].execFile;`)}`, shortCircuit: true };
  } });
  try {
    const client = await import(entry);
    await assert.rejects(client.requestCore({ op: 'sample' }, { signal: controller.signal, admit: async () => () => order.push('place returned') }), /Operation cancelled/);
    // Node reports a cancellation when it has sent the kill, which is before the process has ended. A place returned then would let
    // the next request start a process while this one still runs, one more than the lane runs at once.
    assert.deepEqual(order, ['process started', 'process closed', 'place returned']);
    assert.equal((await client.requestCore({ op: 'sample' })).sections.length, 12, 'the lane is free again');
  } finally { hooks.deregister(); delete globalThis[key]; }
});
