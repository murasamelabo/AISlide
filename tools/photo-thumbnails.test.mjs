import test from 'node:test';
import assert from 'node:assert/strict';
import { readdir, readFile } from 'node:fs/promises';
import sharp from 'sharp';
import { requestCore } from './core-client.mjs';

const folder = new URL('../apps/studio/src/assets/photos/', import.meta.url);

test('Studio has a small copy of every preset photo and of no other picture', async () => {
  const { photos } = await requestCore({ op: 'preset_photos' });
  assert.deepEqual((await readdir(folder)).sort(), photos.map(({ name }) => `${name}.jpg`).sort());
  let total = 0;
  for (const { name } of photos) {
    const bytes = await readFile(new URL(`${name}.jpg`, folder));
    total += bytes.length;
    const { width, height } = await sharp(bytes).metadata();
    assert.deepEqual([width, height], [300, 200], name);
    const photo = await readFile(new URL(`../crates/aislide-core/src/photos/${name}.jpg`, import.meta.url));
    const [small, large] = await Promise.all([bytes, photo].map((picture) => sharp(picture).resize(300, 200).blur(4).raw().toBuffer()));
    const difference = small.reduce((sum, value, index) => sum + Math.abs(value - large[index]), 0) / small.length;
    assert.ok(difference < 4, `${name} shows another picture (${difference}); run node tools/prepare-photos.mjs --small`);
  }
  assert.ok(total < 300_000, `${total} bytes in all`);
});
