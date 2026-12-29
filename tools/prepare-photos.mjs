// Makes the files of the preset photos (crates/aislide-core/src/photos) and prints what photos.json says about each.
//   node tools/prepare-photos.mjs --from <folder> [--to <folder>] [--replace]
// The folder has the originals and a list.json: [{"name":"meeting","file":"original.jpg","focus":[0.6,0.5],"width":0.5}], where focus is the point of the
// original around which it is cut to 3:2, and width how much of the original's width is kept, without it as much as the form allows. soften blurs by that
// many pixels, so that names in the picture cannot be read. The printed focus is the same point in the cut picture. A name that is in use never gets another picture, so a file that exists is only written anew with --replace.
//   node tools/prepare-photos.mjs --small
// Makes the small copies that Studio shows for choosing (apps/studio/src/assets/photos) anew from the files of the core. Run it after a photo is added.
import { createHash } from 'node:crypto';
import { mkdir, readdir, readFile, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { parseArgs } from 'node:util';
import sharp from 'sharp';

const WIDTH = 1920;
const HEIGHT = 1280;
const MOST_BYTES = 400_000;
const QUALITIES = [86, 82, 78, 74, 70, 66, 62, 58];
const photos = fileURLToPath(new URL('../crates/aislide-core/src/photos/', import.meta.url));

const { values } = parseArgs({ options: { from: { type: 'string' }, to: { type: 'string', default: photos }, replace: { type: 'boolean', default: false }, small: { type: 'boolean', default: false } }, strict: true });
if (values.small) {
  const folder = fileURLToPath(new URL('../apps/studio/src/assets/photos/', import.meta.url));
  await mkdir(folder, { recursive: true });
  for (const file of (await readdir(photos)).filter((name) => name.endsWith('.jpg'))) await writeFile(join(folder, file), await sharp(await readFile(join(photos, file))).resize(300, 200).jpeg({ quality: 72, mozjpeg: true }).toBuffer());
  process.exit();
}
if (!values.from) throw new Error('Give --from <folder> with the originals and list.json');

const sha256 = (bytes) => createHash('sha256').update(bytes).digest('hex');
const round = (value) => Math.round(value * 1000) / 1000;

// The largest part of the given shape around the focus, as far as the edges allow, and where the focus is in it.
function cut(width, height, [x, y], kept) {
  const scale = Math.min(width * kept / WIDTH, height / HEIGHT);
  const [wide, high] = [Math.floor(WIDTH * scale), Math.floor(HEIGHT * scale)];
  const start = (whole, part, focus) => Math.round(Math.min(Math.max(focus * whole - part / 2, 0), whole - part));
  const [left, top] = [start(width, wide, x), start(height, high, y)];
  return { area: { left, top, width: wide, height: high }, focus: [round((x * width - left) / wide), round((y * height - top) / high)] };
}

// The best quality that fits. sharp writes no camera data, position or profile unless it is asked to.
async function jpeg(picture, name) {
  for (const quality of QUALITIES) {
    const bytes = await picture.clone().jpeg({ quality, mozjpeg: true }).toBuffer();
    if (bytes.length < MOST_BYTES) return bytes;
  }
  throw new Error(`${name}: more than ${MOST_BYTES} bytes at the lowest quality; choose a calmer part or photo`);
}

async function prepared({ name, file, focus = [0.5, 0.5], width: kept = 1, soften = 0 }) {
  const original = await readFile(join(values.from, file));
  // Turned as the camera says before anything is measured or cut, then in the colors of the screen.
  const { data, info } = await sharp(original).autoOrient().toColourspace('srgb').flatten({ background: '#FFFFFF' }).png({ compressionLevel: 1 }).toBuffer({ resolveWithObject: true });
  const { area, focus: point } = cut(info.width, info.height, focus, kept);
  if (area.width < WIDTH) throw new Error(`${name}: the part of 3:2 has ${area.width} x ${area.height} pixels, less than ${WIDTH} x ${HEIGHT}`);
  const small = sharp(data).extract(area).resize(WIDTH, HEIGHT);
  return { original_sha256: sha256(original), focus: point, bytes: await jpeg(soften ? sharp(await small.png().toBuffer()).blur(soften) : small, name) };
}

const wanted = JSON.parse((await readFile(join(values.from, 'list.json'), 'utf8')).replace(/^\uFEFF/, ''));
await mkdir(values.to, { recursive: true });
for (const entry of wanted) {
  if (!/^[a-z0-9-]{1,48}$/.test(entry.name)) throw new Error(`${entry.name}: a name has lower-case letters, digits and hyphens`);
  const { bytes, ...facts } = await prepared(entry);
  await writeFile(resolve(values.to, `${entry.name}.jpg`), bytes, { flag: values.replace ? 'w' : 'wx' });
  console.log(JSON.stringify({ name: entry.name, bytes: bytes.length, ...facts, sha256: sha256(bytes) }));
}
