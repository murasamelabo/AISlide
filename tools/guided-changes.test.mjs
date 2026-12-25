import test from 'node:test';
import assert from 'node:assert/strict';
import { changedGuidedInput } from './guided-changes.mjs';

const slide = (id, headline = id) => ({ id, headline });
const evidence = (id, statement = id) => ({ id, statement });
const stored = () => ({ version: 1, title: 'Synthetic', authoring: { context: 'reading', ledger_notes: 'summary' }, evidence: [evidence('E1'), evidence('E2')], slides: [slide('a'), slide('b'), slide('c')] });
const order = (input) => input.slides.map(({ id }) => id).join(' ');

test('slides are added, replaced, removed and put in order by id', () => {
  for (const [changes, expected] of [
    [{}, 'a b c'],
    [{ add_slides: [slide('d'), slide('e')] }, 'a b c d e'],
    [{ add_slides: [slide('d'), slide('e')], add_after: 'a' }, 'a d e b c'],
    [{ add_slides: [slide('d')], add_after: null }, 'd a b c'],
    [{ remove_slides: ['b', 'a'] }, 'c'],
    [{ slide_order: ['c', 'a', 'b'] }, 'c a b'],
    [{ remove_slides: ['b'], add_slides: [slide('d')], add_after: 'a', slide_order: ['d', 'c', 'a'] }, 'd c a'],
    [{ remove_slides: ['a'], add_slides: [slide('a', 'again')] }, 'b c a'],
  ]) assert.equal(order(changedGuidedInput(stored(), changes)), expected, JSON.stringify(changes));
  const changed = changedGuidedInput(stored(), { replace_slides: [slide('b', 'corrected')], add_slides: [slide('d')], add_after: 'b' });
  assert.deepEqual(changed.slides, [slide('a'), slide('b', 'corrected'), slide('d'), slide('c')]);
});

test('evidence is replaced in its place or added, and removed by id', () => {
  const { evidence: changed } = changedGuidedInput(stored(), { put_evidence: [evidence('E3'), evidence('E1', 'corrected')], remove_evidence: ['E2'] });
  assert.deepEqual(changed, [evidence('E1', 'corrected'), evidence('E3')]);
});

test('the other fields are replaced whole, and of authoring only the named options', () => {
  const changed = changedGuidedInput(stored(), { set: { title: 'Corrected', issues: [], authoring: { context: 'projection' } } });
  assert.deepEqual(changed, { ...stored(), title: 'Corrected', issues: [], authoring: { context: 'projection', ledger_notes: 'summary' } });
  assert.equal(changedGuidedInput(stored(), { set: { authoring: null } }).authoring, null);
  const { authoring: _none, ...plain } = stored();
  assert.deepEqual(changedGuidedInput(plain, { set: { authoring: { density: 'compact' } } }).authoring, { density: 'compact' });
});

test('a change that does not fit is refused with the ids and leaves the stored input as it was', () => {
  const many = (count, from = 0) => Array.from({ length: count }, (_, index) => slide(`n${index + from}`));
  for (const [changes, message] of [
    [{ replace_slides: [slide('x'), slide('y')] }, 'replace_slides names "x", "y", which the stored input does not have; add_slides adds new slides'],
    [{ replace_slides: [slide('a'), slide('a')] }, 'replace_slides repeats "a"'],
    [{ remove_slides: ['x'] }, 'remove_slides names "x", which the stored input does not have'],
    [{ remove_slides: ['a', 'a'] }, 'remove_slides repeats "a"'],
    [{ remove_slides: ['a'], replace_slides: [slide('a')] }, 'remove_slides and replace_slides both name "a"'],
    [{ remove_slides: ['a', 'b', 'c'] }, 'The changes leave no slide; a guided input has at least one'],
    [{ add_slides: [slide('b')] }, 'add_slides names "b", which the input already has; replace_slides replaces slides'],
    [{ add_slides: [slide('d'), slide('d')] }, 'add_slides repeats "d"'],
    [{ add_slides: many(126) }, 'The changes give 129 slides; a guided input holds at most 128'],
    [{ add_slides: [slide('d')], add_after: 'x' }, 'add_after names "x", which the input does not have'],
    [{ remove_slides: ['a'], add_slides: [slide('d')], add_after: 'a' }, 'add_after names "a", which the input does not have'],
    [{ add_after: 'a' }, 'add_after says where add_slides go; pass add_slides with it'],
    [{ slide_order: ['a', 'c'] }, 'slide_order leaves out "b"; it names every slide once, and remove_slides removes slides'],
    [{ slide_order: ['a', 'b', 'c', 'x'] }, 'slide_order names "x", which the input does not have'],
    [{ slide_order: ['a', 'b', 'c', 'a'] }, 'slide_order repeats "a"'],
    [{ remove_evidence: ['E9'] }, 'remove_evidence names "E9", which the stored input does not have'],
    [{ remove_evidence: ['E1'], put_evidence: [evidence('E1')] }, 'remove_evidence and put_evidence both name "E1"'],
    [{ put_evidence: [evidence('E3'), evidence('E3')] }, 'put_evidence repeats "E3"'],
    [{ put_evidence: many(63).map(({ id }) => evidence(id)) }, 'The changes give 65 evidence entries; a guided input holds at most 64'],
  ]) {
    const input = stored();
    assert.throws(() => changedGuidedInput(input, changes), { message }, JSON.stringify(changes).slice(0, 80));
    assert.deepEqual(input, stored());
  }
  assert.equal(changedGuidedInput(stored(), { add_slides: many(125) }).slides.length, 128);
});
