import test from 'node:test';
import assert from 'node:assert/strict';
import { execFile } from 'node:child_process';
import { unzipSync } from 'fflate';
import { LIGHTER, shapeParts, shapeTextInsets } from '../apps/studio/src/preset-shapes.ts';
import { coreBinary, requestCore } from './core-client.mjs';

// The Studio draws shapes itself, while the previews, the file and the checks have theirs from the core. Both work out the same definitions
// (crates/aislide-core/src/preset_shapes.json), each in its own language, and a slide must not change when it is no longer edited.
const sizes = [[150, 90], [60, 140], [333.25, 41.5]];
const adjusted = {
  roundRect: [{ adj: 0 }, { adj: 30000 }, { adj: 50000 }], triangle: [{ adj: 0 }, { adj: 20000 }, { adj: 100000 }], chevron: [{ adj: 0 }, { adj: 25000 }, { adj: 250000 }],
  rightArrow: [{ adj1: 20000, adj2: 90000 }, { adj2: 500000 }], upDownArrow: [{ adj1: 80000, adj2: 20000 }], homePlate: [{ adj: 20000 }], can: [{ adj: 60000 }],
  star5: [{ adj: 40000 }, { adj: 0, hf: 90000, vf: 100000 }], hexagon: [{ adj: 45000 }], pentagon: [{ hf: 1, vf: 90000 }],
  wedgeRectCallout: [{ adj1: -90000, adj2: 140000 }, { adj1: 10000, adj2: 20000 }], wedgeRoundRectCallout: [{ adj1: 120000, adj2: -30000, adj3: 40000 }], wedgeEllipseCallout: [{ adj1: 30000, adj2: -150000 }],
};
const { shapes } = await requestCore({ op: 'object_catalog' });
const cases = shapes.flatMap(({ id: preset }) => [{}, ...(adjusted[preset] ?? [])].flatMap(values => sizes.map(([width, height]) => ({ preset, width, height, adjustments: Object.entries(values).map(([name, value]) => ({ name, value })) }))));
const named = ({ preset, width, height, adjustments }) => [preset, `${width} x ${height}`, ...adjustments.map(({ name, value }) => `${name} ${value}`)].join(', ');
const element = ({ preset, width, height, adjustments }, id) => ({
  type: 'shape', id, x: 0, y: 0, width, height, preset, fill: 'DCEBFA', stroke: '1F4E79', stroke_width: 2, rotation: 0, text: '', font_size: 12, color: '000000', bold: false,
  format: { padding: { left: 0, right: 0, top: 0, bottom: 0 } }, visual: { adjustments },
});

// The bridge sends one preview at a time, and this test asks for more than a hundred.
const preview = entry => new Promise((resolve, reject) => {
  const child = execFile(coreBinary(), ['request'], { windowsHide: true, maxBuffer: 1 << 24 }, (error, stdout, stderr) => error ? reject(new Error(`${named(entry)}: ${stderr || error.message}`)) : resolve(JSON.parse(stdout)));
  child.stdin.end(JSON.stringify({ op: 'render_element_preview', element: element(entry, 'shape') }));
});

test('the Studio draws the preset shapes of the catalog as the core does', async () => {
  assert.ok(shapes.length >= 40);
  const commands = path => path.match(/[A-Z]|-?[\d.]+(?:e-?\d+)?/g).map(word => Number.isNaN(Number(word)) ? word : Number(word));
  for (let start = 0; start < cases.length; start += 8) {
    await Promise.all(cases.slice(start, start + 8).map(async entry => {
      const { svg } = await preview(entry);
      const drawn = [...svg.matchAll(/<path ([^>]*)\/>/g)].map(([, attributes]) => Object.fromEntries([...attributes.matchAll(/([\w-]+)="([^"]*)"/g)].map(([, name, value]) => [name, value])));
      const parts = shapeParts(entry.preset, entry.width, entry.height, entry.adjustments);
      assert.deepEqual(drawn.map(path => [path.fill, Number(path['fill-opacity']), path.stroke]),
        parts.map(({ fill, stroke }) => [{ normal: '#DCEBFA', lighten: '#FFFFFF', none: 'none' }[fill], fill === 'lighten' ? LIGHTER : 1, stroke ? '#1F4E79' : 'none']), named(entry));
      for (const [index, { d }] of parts.entries()) {
        const [mine, other] = [commands(d), commands(drawn[index].d)];
        assert.equal(mine.length, other.length, named(entry));
        for (const [at, value] of mine.entries()) assert.ok(typeof value === 'string' ? value === other[at] : Math.abs(value - other[at]) <= 0.0011, `${named(entry)}: ${d} and ${drawn[index].d}`);
      }
    }));
  }
});

test('the Studio places the words of a shape in the area that the file gives them', async () => {
  const document = await requestCore({ op: 'new_document', id: 'text-areas', deck: { version: 1, title: 'Text areas', width: 1280, height: 720, slides: [{ id: 'slide', title: 'Text areas', background: 'FFFFFF', notes: '', elements: cases.map((entry, index) => element(entry, `shape-${index}`)) }] } });
  const { base64 } = await requestCore({ op: 'export_presentation', document });
  const slide = new TextDecoder().decode(unzipSync(Buffer.from(base64, 'base64'))['ppt/slides/slide1.xml']);
  const written = [...slide.matchAll(/<a:bodyPr ([^>]*)>/g)].map(([, attributes]) => ['lIns', 'tIns', 'rIns', 'bIns'].map(name => Number(new RegExp(`${name}="(-?\\d+)"`).exec(attributes)[1])));
  assert.equal(written.length, cases.length);
  // A padding of zero counts from the frame, and the insets of the file count from the area that the form leaves. The frame of the file has whole
  // EMU, and an adjustment multiplies what they leave out.
  const exact = ({ adjustments }) => Math.max(1, ...adjustments.map(({ value }) => 1 + Math.abs(value) / 100_000));
  for (const [index, entry] of cases.entries()) {
    const { left, top, right, bottom } = shapeTextInsets(entry.preset, entry.width, entry.height, entry.adjustments);
    for (const [side, inset] of [left, top, right, bottom].entries()) assert.ok(Math.abs(inset * 9525 + written[index][side]) <= exact(entry), `${named(entry)}: ${JSON.stringify([left, top, right, bottom])} px and ${written[index]} EMU`);
  }
});
