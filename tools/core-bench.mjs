// Times the core round trips of one guided deck: validation, creation, a typed batch, preview, preflight and PPTX export.
// A round trip is what an MCP tool call pays for the core: encoding the request, running the core and parsing the response.
// The deck is the synthetic guided examples repeated to the requested size; nothing is read from or written to the network.
// Usage: node tools/core-bench.mjs [--runs N] [--slides N] [--output file.json]
// The core is the executable that `npm run core:build` builds (target/dev-opt) unless AISLIDE_CORE_BINARY names another build.
import { statSync, writeFileSync } from 'node:fs';
import { cpus } from 'node:os';
import { parseArgs } from 'node:util';
import { coreBinary, requestCore } from './core-client.mjs';
import { guidedExamples } from './guided-demo.mjs';

const { values } = parseArgs({ options: { runs: { type: 'string', default: '5' }, slides: { type: 'string', default: '12' }, output: { type: 'string' } } });
const runs = Number(values.runs);
const slideCount = Number(values.slides);
if (!Number.isInteger(runs) || runs < 1 || runs > 50) throw new Error('--runs requires an integer from 1 to 50');
if (!Number.isInteger(slideCount) || slideCount < 1 || slideCount > 32) throw new Error('--slides requires an integer from 1 to 32');

function guidedInput(count) {
  const [, technical, event, report] = guidedExamples();
  const pool = [...technical.slides, ...event.slides, ...report.slides];
  const slides = Array.from({ length: count }, (_, index) => ({ ...structuredClone(pool[index % pool.length]), id: `s${index + 1}` }));
  return { ...technical, title: '計測用の架空デッキ', slides };
}

const median = sorted => sorted.length % 2 ? sorted[(sorted.length - 1) / 2] : (sorted[sorted.length / 2 - 1] + sorted[sorted.length / 2]) / 2;
const results = [];
async function measure(name, request, { repeat = runs } = {}) {
  const samples = [];
  let response;
  for (let run = 0; run < repeat; run++) {
    const input = typeof request === 'function' ? request() : request;
    const started = performance.now();
    response = await requestCore(input);
    samples.push(performance.now() - started);
  }
  const sorted = [...samples].sort((left, right) => left - right);
  const round = value => Math.round(value * 10) / 10;
  results.push({ name, runs: repeat, median_ms: round(median(sorted)), min_ms: round(sorted[0]), max_ms: round(sorted.at(-1)), request_bytes: Buffer.byteLength(JSON.stringify(typeof request === 'function' ? request() : request)) });
  return response;
}

const binary = coreBinary();
const input = guidedInput(slideCount);
const pages = Array.from({ length: Math.min(8, slideCount) }, (_, index) => index);

await measure('capacity_profiles (no document)', { op: 'capacity_profiles' });
await measure('part_catalog', { op: 'part_catalog' });
await measure('best_practice_guide', { op: 'best_practice_guide', profile_id: input.profile_id });
await measure('validate_guided_presentation', { op: 'validate_guided_presentation', input });
const created = await measure('create_guided_presentation', { op: 'create_guided_presentation', id: 'bench', input });
let document = created.document;
await measure('apply_operations (notes of one slide)', () => ({ op: 'apply_operations', document, expected_revision: document.revision, expected_hash: document.hash, operations: [{ op: 'update_notes', slide_id: document.deck.slides[0].id, notes: '計測用のノート' }] }));
const partSpec = input.slides[0].part;
const withPart = await measure('apply_operations (add one part)', () => ({ op: 'apply_operations', document, expected_revision: document.revision, expected_hash: document.hash, operations: [{ op: 'add_part', slide_id: document.deck.slides.at(-1).id, id: 'bench-part', spec: { ...partSpec, layout: { x: 64, y: 400, width: 560, height: 240, show_title: false } } }] }));
document = withPart.document ?? document;
await measure(`preview_presentation (${pages.length} pages, 640px JPEG contact sheet)`, { op: 'preview_presentation', document, options: { page_indices: pages, max_dimension: 640, layout: 'contact_sheet', format: 'jpeg', max_output_bytes: 384 * 1024 } });
await measure(`preflight_presentation (${pages.length} pages)`, { op: 'preflight_presentation', document, options: { page_indices: pages } });
await measure('export_presentation (PPTX)', { op: 'export_presentation', document });

const total = results.filter(result => !result.name.startsWith('capacity_profiles') && !result.name.startsWith('part_catalog') && !result.name.startsWith('best_practice_guide')).reduce((sum, result) => sum + result.median_ms, 0);
const report = {
  measured_at: new Date().toISOString(),
  binary,
  binary_bytes: statSync(binary).size,
  node: process.version,
  platform: `${process.platform} ${process.arch}`,
  logical_cpus: cpus().length,
  slides: slideCount,
  document_bytes: Buffer.byteLength(JSON.stringify(document)),
  results,
  deck_flow_median_ms: Math.round(total),
  note: 'Round trips on this machine with synthetic content. They include process start and JSON transfer and exclude model and network time.',
};
const width = Math.max(...results.map(result => result.name.length));
console.log(`core: ${binary}`);
console.log(`${'operation'.padEnd(width)}  median ms     min ms     max ms`);
for (const result of results) console.log(`${result.name.padEnd(width)}  ${String(result.median_ms).padStart(9)}  ${String(result.min_ms).padStart(9)}  ${String(result.max_ms).padStart(9)}`);
console.log(`deck flow (validate, create, two batches, preview, preflight, export), sum of medians: ${report.deck_flow_median_ms} ms`);
if (values.output) writeFileSync(values.output, `${JSON.stringify(report, null, 2)}\n`, { flag: 'wx' });
