import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';
import test from 'node:test';

const read = async (path) => (await readFile(new URL(path, import.meta.url), 'utf8')).replaceAll('\r\n', '\n');

const jobs = (workflow) => {
  const parts = workflow.slice(workflow.indexOf('\njobs:\n') + 7).split(/^ {2}([\w-]+):\n/m);
  return new Map(parts.slice(1).flatMap((part, index, all) => index % 2 ? [] : [[part, all[index + 1]]]));
};

test('the check that the main branch requires fails unless every Windows job has passed', async () => {
  const all = jobs(await read('../.github/workflows/verify.yml'));
  const required = all.get('windows');
  assert.ok(required, 'The rule of the main branch names the check "windows"');
  const needs = /^ {4}needs: \[(.+)\]$/m.exec(required)?.[1].split(', ');
  assert.deepEqual(needs, [...all.keys()].filter((name) => name.startsWith('windows-')), 'A job that is not listed can fail without holding back a merge');
  assert.match(required, /^ {4}if: always\(\)$/m, 'GitHub counts a skipped check as passed');
  assert.match(required, /join\(needs\.\*\.result, ' '\)/);
  assert.match(required, /\[ "\$result" = success \] \|\| exit 1/);
});

test('every Windows job takes its Rust cache from the shared setup, whose key follows the build profiles', async () => {
  const all = jobs(await read('../.github/workflows/verify.yml'));
  for (const [name, job] of all) {
    if (!name.startsWith('windows-')) continue;
    assert.match(job, /uses: \.\/\.github\/actions\/windows-setup\n {8}with:\n {10}cache: \w+\n/, name);
    assert.doesNotMatch(job, /rust-cache/, name);
  }
  const setup = await read('../.github/actions/windows-setup/action.yml');
  assert.match(setup, /^ {8}shared-key: \$\{\{ inputs\.cache \}\}-\$\{\{ hashFiles\('Cargo\.toml'\) \}\}$/m);
  const root = await read('../Cargo.toml');
  assert.match(root, /^\[profile\./m, 'The hash of the root Cargo.toml is in the key because the build profiles are there');
});

test('the core draws once without a time limit before anything sends it a request', async () => {
  const builds = [...jobs(await read('../.github/workflows/verify.yml')).values()].filter((job) => job.includes('npm run core:build'));
  assert.equal(builds.length, 2);
  for (const job of builds) assert.match(job, /run: npm run core:build -- --locked\n {6}- name: .+\n {8}run: node tools\/warm-core\.mjs\n/);
});

test('the parts of the editor tests cover all of them', async () => {
  const job = jobs(await read('../.github/workflows/verify.yml')).get('windows-browser');
  const parts = /^ {8}part: \[(.+)\]$/m.exec(job)[1].split(', ').map(Number);
  assert.deepEqual(parts, parts.map((_, index) => index + 1));
  assert.ok(job.includes(`npm run test:e2e -- --shard=\${{ matrix.part }}/${parts.length}\n`));
});
