import { mkdir, readFile, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { requestCore } from './core-client.mjs';

const report = await requestCore({ op: 'sample' });
for (const [index, kind] of ['column', 'bar', 'line'].entries()) {
  report.sections[4 + index] = {
    title: `Synthetic ${kind} comparison`, layout: 'chart',
    body: ['Synthetic demonstration values. Not observed business results.'], metrics: [], rows: [],
    chart: { kind, categories: ['Q1', 'Q2', 'Q3', 'Q4'], series: [
      { name: 'Synthetic actual', values: [-2, 0, 8, 12] },
      { name: 'Synthetic plan', values: [1, 3, 6, 10] },
    ] },
  };
}
report.sections[7] = { title: 'From evidence to action', layout: 'process', body: ['Collect evidence', 'Validate values', 'Publish a copy'] };
report.sections[10] = {
  title: 'Editable pictures, native objects', layout: 'image',
  body: ['Embedded PNG with editable geometry and crop.', 'Source: repository-generated application asset.'],
  image: { base64: (await readFile('apps/studio/src-tauri/icons/app.png')).toString('base64'), mime_type: 'image/png', alt: 'AISlide application icon, generated within this repository' },
};
const { document } = await requestCore({ op: 'compile', id: 'poc', report });
const exported = await requestCore({ op: 'export_presentation', document });
await mkdir('.artifacts', { recursive: true });
const filename = join('.artifacts', `poc-${Date.now()}.pptx`);
await writeFile(filename, Buffer.from(exported.base64, 'base64'), { flag: 'wx' });
console.log(filename);