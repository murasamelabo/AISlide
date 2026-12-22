import test from 'node:test';
import assert from 'node:assert/strict';
import * as filesystem from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { publishProject } from './atomic-project.mjs';

const bundle = { base64: Buffer.from('new pptx bytes').toString('base64'), checkpoint: { fixture: true } };
test('an existing checkpoint prevents any project publication and preserves existing data', async () => {
  const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-'));
  try {
    await filesystem.writeFile(join(directory, 'report.aislide.json'), 'keep existing');
    await assert.rejects(() => publishProject(directory, 'report.pptx', bundle), {
      name: 'NameTakenError', code: 'EEXIST', filenames: ['report.aislide.json'],
      message: 'report.aislide.json already exists in the output directory; choose another filename',
    });
    assert.deepEqual(await filesystem.readdir(directory), ['report.aislide.json']);
    assert.equal(await filesystem.readFile(join(directory, 'report.aislide.json'), 'utf8'), 'keep existing');
  } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
});
test('failed staging and pre-cancellation publish no project files', async () => {
  const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-'));
  try {
    let opened = 0;
    const io = { ...filesystem, open: async (...args) => {
      const file = await filesystem.open(...args); opened += 1;
      if (opened === 2) return { writeFile: async () => { throw new Error('injected write failure'); }, close: () => file.close() };
      return file;
    } };
    await assert.rejects(() => publishProject(directory, 'report.pptx', bundle, undefined, io), /injected write failure/);
    assert.deepEqual(await filesystem.readdir(directory), []);
    const controller = new AbortController(); controller.abort();
    await assert.rejects(() => publishProject(directory, 'report.pptx', bundle, controller.signal), /cancelled/);
    assert.deepEqual(await filesystem.readdir(directory), []);
  } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
});
test('a complete pair is published without overwriting either file', async () => {
  const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-'));
  try {
    const saved = await publishProject(directory, 'report.pptx', bundle);
    assert.deepEqual(Object.keys(saved), ['path', 'checkpoint_path', 'bytes']);
    assert.equal(await filesystem.readFile(saved.path, 'utf8'), 'new pptx bytes');
    assert.deepEqual(JSON.parse(await filesystem.readFile(saved.checkpoint_path, 'utf8')), bundle.checkpoint);
    await assert.rejects(() => publishProject(directory, 'report.pptx', bundle), {
      name: 'NameTakenError', filenames: ['report.pptx', 'report.aislide.json'],
      message: 'report.pptx, report.aislide.json already exist in the output directory; choose another name',
    });
    assert.deepEqual((await filesystem.readdir(directory)).sort(), ['report.aislide.json', 'report.pptx']);
  } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
});

test('a name taken while the files are staged is refused without a local path and nothing is published', async () => {
  const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-taken-'));
  try {
    const io = { ...filesystem, link: async (temporary, destination) => {
      await filesystem.writeFile(destination, 'concurrent presentation', { flag: 'wx' });
      await filesystem.link(temporary, destination);
    } };
    await assert.rejects(() => publishProject(directory, 'report.pptx', bundle, undefined, io), error => {
      assert.equal(error.name, 'NameTakenError');
      assert.equal(error.message, 'report.pptx already exists in the output directory; choose another filename');
      assert.equal(error.cause.code, 'EEXIST');
      return true;
    });
    assert.deepEqual(await filesystem.readdir(directory), ['report.pptx']);
    assert.equal(await filesystem.readFile(join(directory, 'report.pptx'), 'utf8'), 'concurrent presentation');
  } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
});

// Publishes with something happening right after the first file, the presentation, is out.
function interrupted(event, more = {}) {
  let linked = false;
  return { ...filesystem, ...more, link: async (temporary, destination) => {
    await filesystem.link(temporary, destination);
    if (!linked) { linked = true; await event(); }
  } };
}
const locked = { unlink: async (path) => { throw Object.assign(new Error(`EBUSY: resource busy or locked, unlink '${path}'`), { code: 'EBUSY' }); } };
const partial = (directory) => `Partial project publication: ${join(directory, 'report.pptx')}. No published paths were removed; verify the pair before use.`;

test('a racing destination is never deleted during partial publication recovery, and the error names it and what is published', async () => {
  // The error stays the same when the temporary files cannot be removed either.
  for (const more of [{}, locked]) {
    const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-race-'));
    try {
      const io = interrupted(() => filesystem.writeFile(join(directory, 'report.aislide.json'), 'concurrent checkpoint', { flag: 'wx' }), more);
      await assert.rejects(() => publishProject(directory, 'report.pptx', bundle, undefined, io), (error) => {
        assert.equal(error.message, `report.aislide.json already exists in the output directory; choose another filename. ${partial(directory)}`);
        assert.equal(error.cause.name, 'NameTakenError');
        assert.deepEqual(error.cause.filenames, ['report.aislide.json']);
        return true;
      });
      assert.equal(await filesystem.readFile(join(directory, 'report.pptx'), 'utf8'), 'new pptx bytes');
      assert.equal(await filesystem.readFile(join(directory, 'report.aislide.json'), 'utf8'), 'concurrent checkpoint');
      const names = await filesystem.readdir(directory);
      assert.deepEqual(names.filter((name) => !name.endsWith('.tmp')).sort(), ['report.aislide.json', 'report.pptx']);
      assert.equal(names.length, more === locked ? 4 : 2);
    } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
  }
});

test('a complete pair is a success, and temporary files that stay beside it are named without their directory', async () => {
  const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-locked-'));
  try {
    const saved = await publishProject(directory, 'report.pptx', bundle, undefined, { ...filesystem, ...locked });
    assert.deepEqual([saved.path, saved.checkpoint_path], [join(directory, 'report.pptx'), join(directory, 'report.aislide.json')]);
    const names = await filesystem.readdir(directory);
    assert.deepEqual(names.filter((name) => !name.endsWith('.tmp')).sort(), ['report.aislide.json', 'report.pptx']);
    assert.deepEqual([...saved.cleanup_errors].sort(), names.filter((name) => name.endsWith('.tmp')).map((name) => `Could not remove owned temporary ${name}`).sort());
    assert.equal(saved.cleanup_errors.length, 2);
  } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
});

test('a cancellation after the presentation is out says so and names what is published', async () => {
  const directory = await filesystem.mkdtemp(join(tmpdir(), 'aislide-pair-cancel-'));
  try {
    const controller = new AbortController();
    await assert.rejects(() => publishProject(directory, 'report.pptx', bundle, controller.signal, interrupted(() => controller.abort())), {
      message: `Operation cancelled. ${partial(directory)}`,
    });
    assert.deepEqual(await filesystem.readdir(directory), ['report.pptx']);
  } finally { await filesystem.rm(directory, { recursive: true, force: true }); }
});