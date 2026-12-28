// Lets the core draw once without a limit and says how long that took. On a machine that has just started, the first drawing reads the core and all fonts
// from the disk and can take longer than a request may (`coreTimeout`), so the CI runs this before the tests that send requests.
import { spawnSync } from 'node:child_process';
import { coreBinary } from './core-client.mjs';

const run = (request) => {
  const { status, stdout, stderr, error } = spawnSync(coreBinary(), [], { input: JSON.stringify(request), encoding: 'utf8', maxBuffer: 64 * 1048576 });
  if (error || status !== 0) throw error ?? new Error(`${request.op}: ${stdout || stderr}`);
  return JSON.parse(stdout);
};

for (const turn of ['first', 'second']) {
  const start = performance.now();
  const document = run({ op: 'create_presentation', id: 'warm', title: 'Warm 準備' });
  const { images } = run({ op: 'preview_presentation', document, options: { page_indices: [0], max_dimension: 320 } });
  if (images.length !== 1) throw new Error('The core drew no picture');
  console.log(`The ${turn} drawing took ${((performance.now() - start) / 1000).toFixed(1)} s`);
}
