import test from 'node:test';
import assert from 'node:assert/strict';
import { resolve } from 'node:path';
import { randomUUID } from 'node:crypto';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { register } from './testing/edits.mjs';
import { ToolListChangedNotificationSchema } from '@modelcontextprotocol/sdk/types.js';
import { guidedExamples } from './guided-demo.mjs';
import { guidedChangeNames } from './guided-changes.mjs';

const coreEnvironment = process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined;

async function connect(args, name) {
  const client = new Client({ name, version: '1.0.0' });
  let notifications = 0;
  client.setNotificationHandler(ToolListChangedNotificationSchema, () => { notifications += 1; });
  await client.connect(new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), ...args], stderr: 'pipe', env: coreEnvironment }));
  const call = async (tool, input = {}) => {
    const result = await client.callTool({ name: tool, arguments: input });
    assert.ok(!result.isError, `${tool}: ${JSON.stringify(result.content)}`);
    return JSON.parse(result.content[0].text);
  };
  // The text of a refusal; a call that succeeds fails the test.
  const refusal = async (tool, input = {}) => {
    const result = await client.callTool({ name: tool, arguments: input });
    assert.equal(result.isError, true, `${tool} was not refused: ${JSON.stringify(result.content).slice(0, 300)}`);
    return result.content[0].text;
  };
  const listed = async () => (await client.listTools()).tools.map(tool => tool.name);
  const settled = () => new Promise(done => setTimeout(done, 100));
  return { client, call, refusal, listed, settled, notifications: () => notifications };
}

// A synthetic brief: three points, each with the relation its content has.
const explanation = (overrides = {}) => ({
  version: 1, instruction: 'Explain to new staff how sign-in works, in twenty minutes', language: 'en', goal: 'explanation', audience: 'New staff without a background in authentication', delivery: 'live', minutes: 20,
  points: [
    { id: 'flow', label: 'The sign-in sequence', relation: 'sequence', items: 5, evidence: 'source' },
    { id: 'parts', label: 'The components of the platform', relation: 'architecture', evidence: 'source' },
    { id: 'factors', label: 'The kinds of second factor', relation: 'comparison', items: 3 },
  ],
  ...overrides,
});

// The technical example of the guided demo with the slide IDs of a plan, and the brief and choice whose plan it follows slide for slide.
function plannedExample() {
  const example = structuredClone(guidedExamples().find(input => input.profile_id === 'technical-explainer'));
  const input = { ...example, slides: example.slides.map((slide, index) => ({ ...slide, id: `s${index + 1}` })) };
  const brief = { version: 1, instruction: '処理境界と異常時の動きを3枚で説明する', language: 'ja', goal: 'explanation', slide_count: 3, keep_order: true, points: [
    { id: 'boundary', label: '検証の順序', relation: 'sequence', items: 3 },
    { id: 'ownership', label: '責任の親子関係', relation: 'hierarchy', items: 4 },
    { id: 'failure', label: '失敗の種類と対応', relation: 'comparison', items: 3 },
  ] };
  const visuals = Object.fromEntries(input.slides.map(slide => [slide.id, slide.part.preset]));
  return { input, brief, visuals };
}

const newDeckTools = ['create_presentation', 'create_guided_presentation', 'compile_report', 'generate_report', 'compile_data_report', 'open_presentation with a template'];

test('proposal mode is opt-in, switches from the prompt and makes the tools that start a new deck ask for a plan', async () => {
  const report = { title: 'Synthetic', subtitle: '', period: '', source: 'Synthetic fixture', sections: [{ title: 'Statement', layout: 'statement', body: ['Synthetic'] }] };
  const mapping = { title: 'Synthetic', period: 'Synthetic', table_index: 0, category_column: 0, value_columns: [1], row_start: 0, row_count: 1, chart_kind: 'column' };
  const attempts = {
    create_presentation: { title: 'Synthetic' },
    create_guided_presentation: { input: guidedExamples()[0] },
    compile_report: { report },
    generate_report: { prompt: 'Synthetic', slide_count: 3 },
    compile_data_report: { source_id: randomUUID(), mapping },
    'open_presentation with a template': {},
  };
  assert.deepEqual(Object.keys(attempts).sort(), [...newDeckTools].sort());

  const off = await connect([], 'proposal-mode-off');
  try {
    const initial = await off.listed();
    assert.equal(initial.length, 10, 'the initial surface is unchanged while the mode is off');
    for (const name of ['propose_presentation', 'accept_proposal', 'set_proposal_mode']) assert.equal(initial.includes(name), false, name);
    assert.doesNotMatch(off.client.getInstructions(), /[Pp]roposal/);
    const found = (await off.call('discover_tools', { query: 'proposal', limit: 20 })).tools.map(tool => tool.name);
    for (const name of ['set_proposal_mode', 'propose_presentation', 'accept_proposal', 'get_presentation_plan']) assert.ok(found.includes(name), `${name} is found in either mode: ${found}`);

    const status = await off.call('set_proposal_mode', { mode: 'status' });
    assert.deepEqual([status.proposal_mode, status.changed, status.startup, status.source, status.persistent], ['off', false, 'off', 'startup', false]);
    assert.match(status.instruction, /Proposal mode is off/);
    assert.equal(off.notifications(), 0, 'status never announces a change');

    // Off: a deck is created directly, and a proposal is still there for whoever asks for one.
    const direct = await off.call('create_presentation', { title: 'Synthetic direct deck' });
    assert.equal(direct.plan, undefined);
    const proposal = await off.call('propose_presentation', { brief: explanation() });
    const plan = await off.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: proposal.outlines[0].id, confirmed_by_user: true });
    const planned = await off.call('create_presentation', { title: 'Synthetic planned deck', plan_id: plan.plan_id });
    assert.deepEqual(planned.plan, { plan_id: plan.plan_id, plan_hash: plan.plan_hash, outline_id: proposal.outlines[0].id });

    const turnedOn = await off.call('set_proposal_mode', { mode: 'on' });
    assert.deepEqual([turnedOn.proposal_mode, turnedOn.changed, turnedOn.startup, turnedOn.source], ['on', true, 'off', 'prompt']);
    assert.match(turnedOn.instruction, /propose_presentation.*accept_proposal.*plan_id/s);
    await off.settled();
    assert.equal(off.notifications(), 1);
    const whileOn = await off.listed();
    assert.equal(whileOn.length, 13);
    for (const name of ['propose_presentation', 'accept_proposal', 'set_proposal_mode']) assert.ok(whileOn.includes(name), name);
    assert.equal((await off.call('set_proposal_mode', { mode: 'on' })).changed, false);
    await off.settled();
    assert.equal(off.notifications(), 1, 'repeating the same mode is not a change');

    // On: every tool that starts a new deck is refused without a plan, before the core or a provider is asked.
    const decks = (await off.call('get_deck_summary')).decks.length;
    attempts['open_presentation with a template'] = { asset_id: (await register(off.call, { base64: 'UEs=', kind: 'potx' })).asset_id };
    for (const [name, input] of Object.entries(attempts)) {
      const message = await off.refusal(name.split(' ')[0], input);
      assert.match(message, new RegExp(`^Proposal mode is on: ${name} needs the plan_id`), name);
      assert.match(message, /propose_presentation.*accept_proposal.*set_proposal_mode with mode off/s, name);
    }
    assert.equal((await off.call('get_deck_summary')).decks.length, decks);
    assert.match(await off.refusal('create_presentation', { title: 'Synthetic', plan_id: 'pl-0000000000000000' }), /^Unknown plan_id/);
    assert.equal((await off.call('create_presentation', { title: 'Synthetic planned deck 2', plan_id: plan.plan_id })).plan.plan_id, plan.plan_id);

    // Work on a deck that exists is not planning: it goes on, and so does opening a file.
    const summary = await off.call('get_deck_summary', { deck_id: direct.deck_id });
    const edited = await off.call('apply_operations', { deck_id: direct.deck_id, expected_revision: summary.revision, expected_hash: summary.hash, operations: [{ op: 'update_notes', slide_id: 'slide-1', notes: 'Synthetic note' }] });
    assert.equal(edited.revision, summary.revision + 1);
    const { asset_id } = await register(off.call, { base64: 'UEsD', kind: 'pptx' });
    assert.doesNotMatch(await off.refusal('open_presentation', { asset_id }), /Proposal mode/);
    assert.match(await off.refusal('open_presentation', { asset_id, plan_id: plan.plan_id }), /plan_id belong to a new deck/);
    assert.equal((await off.call('validate_guided_presentation', { input: guidedExamples()[1] })).ready, true, 'a dry run needs no plan');

    const turnedOff = await off.call('set_proposal_mode', { mode: 'off' });
    assert.deepEqual([turnedOff.proposal_mode, turnedOff.changed, turnedOff.source], ['off', true, 'prompt']);
    await off.settled();
    assert.equal(off.notifications(), 2);
    assert.equal((await off.listed()).length, 10);
    assert.ok((await off.call('create_presentation', { title: 'Synthetic direct deck 2' })).deck_id);
    for (const input of [{ mode: 'auto' }, { mode: 'ON' }, {}, { mode: 'on', extra: true }]) await off.refusal('set_proposal_mode', input);
  } finally { await off.client.close(); }

  const on = await connect(['--proposal-mode', 'on'], 'proposal-mode-on');
  try {
    assert.match(on.client.getInstructions(), /Proposal mode is on: before creating a new deck.*propose_presentation.*accept_proposal.*plan_id/s);
    const tools = await on.listed();
    for (const name of ['propose_presentation', 'accept_proposal', 'set_proposal_mode']) assert.ok(tools.includes(name), name);
    const status = await on.call('set_proposal_mode', { mode: 'status' });
    assert.deepEqual([status.proposal_mode, status.startup, status.source], ['on', 'on', 'startup']);
    assert.match(await on.refusal('create_presentation', { title: 'Synthetic' }), /^Proposal mode is on/);
    assert.deepEqual((await on.call('get_deck_summary')).decks, []);
    const declined = await on.call('set_proposal_mode', { mode: 'off' });
    assert.deepEqual([declined.proposal_mode, declined.changed, declined.startup, declined.source], ['off', true, 'on', 'prompt']);
    assert.ok((await on.call('create_presentation', { title: 'Synthetic' })).deck_id, 'the user can decline the mode in the prompt');
  } finally { await on.client.close(); }
});

test('a proposal is named by its brief, the choice of the user becomes a plan, and both can be read again', async () => {
  const session = await connect([], 'proposal-plan');
  try {
    const guide = await session.call('propose_presentation');
    assert.deepEqual([guide.goals.length, guide.relations.length, guide.deliveries.length, guide.model_inference, guide.proposal_mode], [5, 20, 4, false, 'off']);
    assert.equal(guide.brief_schema, undefined, 'the tools publish their own schemas');
    for (const relation of guide.relations) assert.ok(relation.visuals.length > 0 && relation.description.ja && relation.description.en, relation.id);

    const proposal = await session.call('propose_presentation', { brief: explanation() });
    assert.match(proposal.proposal_id, /^pr-[0-9a-f]{16}$/);
    assert.equal(proposal.proposal_id, `pr-${proposal.brief_hash.slice(0, 16)}`);
    assert.deepEqual([proposal.status, proposal.model_inference, proposal.classification_verified, proposal.facts_verified], ['ready_for_choice', false, false, false]);
    assert.ok(proposal.outlines.length >= 2 && proposal.outlines.filter(outline => outline.recommended).length === 1);
    assert.deepEqual(proposal.points.map(point => point.id), ['flow', 'parts', 'factors']);
    for (const point of proposal.points) assert.ok(point.visual.primary.name && point.information.length > 0, point.id);
    assert.equal((await session.call('propose_presentation', { brief: explanation() })).proposal_id, proposal.proposal_id, 'the same brief is the same proposal');
    const shorter = await session.call('propose_presentation', { brief: explanation({ minutes: 5 }) });
    assert.notEqual(shorter.proposal_id, proposal.proposal_id);

    // A brief that does not say what the deck is for gets the question, and nothing to accept.
    const { goal: _goal, ...unclear } = explanation();
    const asking = await session.call('propose_presentation', { brief: unclear });
    assert.deepEqual([asking.status, asking.outlines.length], ['needs_input', 0]);
    assert.ok(asking.questions.some(question => question.id === 'goal' && question.blocking));
    assert.match(await session.refusal('accept_proposal', { proposal_id: asking.proposal_id, outline_id: 'overview-first', confirmed_by_user: true }), /no goal/);

    const outline = proposal.outlines[0];
    assert.match(await session.refusal('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, confirmed_by_user: false }), /confirmed_by_user must be true/);
    assert.match(await session.refusal('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: 'no-such-outline', confirmed_by_user: true }), /not an outline of this proposal/);
    assert.match(await session.refusal('accept_proposal', { proposal_id: 'pr-0000000000000000', outline_id: outline.id, confirmed_by_user: true }), /^Unknown proposal_id/);
    await session.refusal('accept_proposal', { proposal_id: proposal.brief_hash, outline_id: outline.id, confirmed_by_user: true });
    await session.refusal('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id });

    const plan = await session.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, confirmed_by_user: true });
    assert.match(plan.plan_id, /^pl-[0-9a-f]{16}$/);
    assert.equal(plan.plan_id, `pl-${plan.plan_hash.slice(0, 16)}`);
    assert.deepEqual([plan.outline_id, plan.confirmed_by_user, plan.model_inference, plan.facts_verified], [outline.id, true, false, false]);
    assert.deepEqual(plan.slides.map(slide => slide.id), outline.slides.map(slide => slide.id));
    assert.equal(plan.instruction, explanation().instruction);
    for (const slide of plan.slides.filter(slide => slide.visual.kind === 'part')) assert.ok(plan.inputs[slide.visual.preset], `${slide.id} has the input shape of ${slide.visual.preset}`);
    assert.equal((await session.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, visuals: {}, omit: [], confirmed_by_user: true })).plan_id, plan.plan_id, 'the same choice is the same plan');
    assert.deepEqual(await session.call('get_presentation_plan', { plan_id: plan.plan_id }), plan);
    assert.match(await session.refusal('get_presentation_plan', { plan_id: 'pl-0000000000000000' }), /^Unknown plan_id/);

    // The user changes a visual and removes an optional slide: another plan, which says what was chosen.
    const point = outline.slides.find(slide => slide.point_id === 'flow');
    const removable = outline.slides.find(slide => slide.origin === 'suggested' && slide.optional);
    const changed = await session.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, visuals: { [point.id]: 'text' }, omit: [removable.id], confirmed_by_user: true });
    assert.notEqual(changed.plan_id, plan.plan_id);
    assert.deepEqual(changed.slides.find(slide => slide.id === point.id).visual.kind, 'text');
    assert.equal(changed.slides.some(slide => slide.id === removable.id), false);
    assert.deepEqual(changed.omitted, [removable.id]);
    assert.match(await session.refusal('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, visuals: { [point.id]: 'no/such-preset' }, confirmed_by_user: true }), /neither "text" nor a preset of part_catalog/);
    assert.match(await session.refusal('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, omit: ['s99'], confirmed_by_user: true }), /not a slide of outline/);

    // The server keeps the sixteen proposals made last. A plan is kept on its own, with the brief it was accepted for.
    for (let index = 0; index < 16; index += 1) await session.call('propose_presentation', { brief: explanation({ audience: `Synthetic audience ${index}` }) });
    assert.match(await session.refusal('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, confirmed_by_user: true }), /^Unknown proposal_id: the server keeps the 16 proposals made last/);
    assert.equal((await session.call('get_presentation_plan', { plan_id: plan.plan_id })).plan_hash, plan.plan_hash);
    assert.equal((await session.call('propose_presentation', { brief: explanation() })).proposal_id, proposal.proposal_id, 'proposing again brings it back under the same id');
    assert.deepEqual((await session.call('get_deck_summary')).decks, [], 'proposing and accepting never create a document');
  } finally { await session.client.close(); }
});

test('the calls that decide what may be built are not read-only, the brief counts characters as the core does, and a refusal says what to change', async () => {
  const session = await connect(['--proposal-mode', 'on'], 'proposal-rules');
  try {
    // A client that runs read-only tools without asking still asks for the two calls that change what the creating tools accept.
    const tools = (await session.client.listTools()).tools;
    assert.deepEqual(['set_proposal_mode', 'accept_proposal', 'propose_presentation'].map(name => tools.find(tool => tool.name === name).annotations.readOnlyHint), [false, false, true]);
    const found = (await session.call('discover_tools', { query: 'proposal', limit: 20 })).tools;
    const flags = Object.fromEntries(found.map(tool => [tool.name, tool.read_only]));
    assert.deepEqual(['set_proposal_mode', 'accept_proposal', 'propose_presentation', 'get_presentation_plan'].map(name => flags[name]), [false, false, true, true]);

    // The limits of a brief count Unicode scalars: a text outside the Basic Multilingual Plane has the room the core gives it.
    const wide = String.fromCodePoint(0x20BB7);
    const longest = explanation({ instruction: wide.repeat(2000), audience: wide.repeat(240), purpose: wide.repeat(600), points: [{ id: 'flow', label: wide.repeat(120), relation: 'sequence', items: 5 }] });
    assert.equal((await session.call('propose_presentation', { brief: longest })).status, 'ready_for_choice');
    for (const [field, limit, brief] of [
      ['instruction', 2000, { ...longest, instruction: wide.repeat(2001) }],
      ['audience', 240, { ...longest, audience: wide.repeat(241) }],
      ['purpose', 600, { ...longest, purpose: wide.repeat(601) }],
      ['label', 120, { ...longest, points: [{ ...longest.points[0], label: wide.repeat(121) }] }],
    ]) assert.match(await session.refusal('propose_presentation', { brief }), new RegExp(`${field} exceeds ${limit} Unicode scalars`), field);
    const published = (await session.call('get_tool_schema', { name: 'propose_presentation' })).inputSchema;
    const fields = published.properties.brief.properties;
    const { items } = fields.points;
    const point = (items.$ref ? published.$defs[items.$ref.split('/').pop()] : items).properties;
    assert.deepEqual([fields.instruction.maxLength, fields.audience.maxLength, fields.purpose.maxLength, point.label.maxLength], [2000, 240, 600, 120], 'the published limits are the scalar limits');

    // Twelve steps do not fit one slide with any visual of a sequence, and the share has no measured values yet.
    const proposal = await session.call('propose_presentation', { brief: explanation({ points: [
      { id: 'steps', label: 'The twelve steps of the rollout', relation: 'sequence', items: 12 },
      { id: 'share', label: 'Where the time goes', relation: 'composition', items: 4 },
    ] }) });
    const outline = proposal.outlines[0];
    const slideOf = point => outline.slides.find(slide => slide.point_id === point).id;
    const steps = proposal.points.find(point => point.id === 'steps').visual;
    assert.equal(steps.split, 2, JSON.stringify(steps));
    assert.ok(steps.withheld.length > 0 && steps.withheld.every(candidate => /^12 items exceed what one slide holds/.test(candidate.reason)), JSON.stringify(steps.withheld));
    const accept = visuals => ({ proposal_id: proposal.proposal_id, outline_id: outline.id, visuals, confirmed_by_user: true });
    assert.match(await session.refusal('accept_proposal', accept({})), /presents point "steps", whose 12 items exceed what one slide holds with "[^"]+" \(\d+-\d+\)\. Divide the point into 2 points in the brief or reduce its items/);
    const chart = proposal.points.find(point => point.id === 'share').visual.withheld.find(candidate => /^The values are not at hand/.test(candidate.reason));
    assert.ok(chart?.preset, 'a chart of the share waits for the values');
    assert.match(await session.refusal('accept_proposal', accept({ [slideOf('steps')]: 'text', [slideOf('share')]: chart.preset })),
      /which the plan cannot use\. It draws measured values, and point "share" has none at hand\. Set quantities to true on the point/);
    const plan = await session.call('accept_proposal', accept({ [slideOf('steps')]: 'text' }));
    assert.equal(plan.slides.find(slide => slide.point_id === 'steps').visual.kind, 'text');
    assert.deepEqual((await session.call('get_deck_summary')).decks, []);
  } finally { await session.client.close(); }
});

test('a guided input is compared with the plan, and a deck is created from the plan while the mode is on', async () => {
  const session = await connect(['--proposal-mode', 'on'], 'proposal-alignment');
  try {
    const { input, brief, visuals } = plannedExample();
    const proposal = await session.call('propose_presentation', { brief });
    const outline = proposal.outlines[0];
    assert.deepEqual(outline.slides.map(slide => [slide.id, slide.point_id]), [['s1', 'boundary'], ['s2', 'ownership'], ['s3', 'failure']], 'three slides were asked for and the order was given');
    const plan = await session.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: outline.id, visuals, confirmed_by_user: true });
    assert.deepEqual(plan.slides.map(slide => slide.visual.preset), input.slides.map(slide => slide.part.preset));

    const review = await session.call('validate_guided_presentation', { input, plan_id: plan.plan_id });
    assert.equal(review.ready, true, JSON.stringify(review.issues));
    assert.deepEqual([review.plan_alignment.aligned, review.plan_alignment.planned_slides, review.plan_alignment.supplied_slides, review.plan_alignment.order_changed, review.plan_alignment.plan_hash], [true, 3, 3, false, plan.plan_hash]);
    assert.equal((await session.call('validate_guided_presentation', { input })).plan_alignment, undefined, 'without a plan there is nothing to compare');

    // A slide with another visual, a slide the plan lacks and a slide the input lacks are named; none of them is an error.
    const other = { ...input.slides[0], id: 's2' };
    const differing = await session.call('validate_guided_presentation', { input_id: review.input_id, replace_slides: [other], plan_id: plan.plan_id });
    assert.equal(differing.plan_alignment.aligned, false);
    assert.deepEqual(differing.plan_alignment.differences, [{ scope: 's2', field: 'visual', planned: input.slides[1].part.preset, supplied: input.slides[0].part.preset }]);
    const reshaped = { ...input, slides: [input.slides[0], input.slides[1], { ...input.slides[2], id: 'extra' }] };
    const moved = (await session.call('validate_guided_presentation', { input: reshaped, plan_id: plan.plan_id })).plan_alignment;
    assert.deepEqual([moved.aligned, moved.missing, moved.unplanned], [false, ['s3'], ['extra']]);
    const english = (await session.call('validate_guided_presentation', { input: { ...input, language: 'en' }, plan_id: plan.plan_id })).plan_alignment;
    assert.deepEqual(english.differences, [{ scope: 'deck', field: 'language', planned: 'ja', supplied: 'en' }]);
    assert.match(await session.refusal('validate_guided_presentation', { input, plan_id: 'pl-0000000000000000' }), /^Unknown plan_id/);

    // The mode is on: creation needs the plan, takes the validated input by its id and reports the comparison.
    assert.match(await session.refusal('create_guided_presentation', { input_id: review.input_id }), /^Proposal mode is on: create_guided_presentation needs the plan_id/);
    const created = await session.call('create_guided_presentation', { input_id: review.input_id, plan_id: plan.plan_id });
    assert.deepEqual([created.slides, created.profile_id, created.model_inference], [3, 'technical-explainer', false]);
    assert.deepEqual(created.plan, { plan_id: plan.plan_id, plan_hash: plan.plan_hash, outline_id: outline.id });
    assert.equal(created.plan_alignment.aligned, true);
    assert.deepEqual((await session.call('get_document', { deck_id: created.deck_id })).deck.slides.map(slide => slide.id).length, 3);
    // A deck that differs from the plan is still the user's to accept: it is created and the difference is reported.
    const different = await session.call('create_guided_presentation', { input_id: differing.input_id, plan_id: plan.plan_id });
    assert.equal(different.plan_alignment.aligned, false);
    assert.ok(different.deck_id);
  } finally { await session.client.close(); }
});

test('with one place in the core and no waiting, a call that compares its input with the plan is not refused because of its own request', async () => {
  const session = await connect(['--proposal-mode', 'on', '--core-concurrency', '1', '--busy-timeout-ms', '0'], 'proposal-one-place');
  try {
    const { input, brief, visuals } = plannedExample();
    const proposal = await session.call('propose_presentation', { brief });
    const plan = await session.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: proposal.outlines[0].id, visuals, confirmed_by_user: true });
    const review = await session.call('validate_guided_presentation', { input, plan_id: plan.plan_id });
    assert.equal(review.ready, true, JSON.stringify(review.issues));
    assert.equal(review.plan_alignment.aligned, true);
    const created = await session.call('create_guided_presentation', { input_id: review.input_id, plan_id: plan.plan_id });
    assert.deepEqual([created.slides, created.plan_alignment.aligned], [3, true]);
  } finally { await session.client.close(); }
});

test('with one place in the core and no waiting, the corrected call that follows a refused creation at once is not refused as busy', async () => {
  const session = await connect(['--proposal-mode', 'on', '--core-concurrency', '1', '--busy-timeout-ms', '0'], 'proposal-refused-creation');
  try {
    const { input, brief, visuals } = plannedExample();
    const proposal = await session.call('propose_presentation', { brief });
    const plan = await session.call('accept_proposal', { proposal_id: proposal.proposal_id, outline_id: proposal.outlines[0].id, visuals, confirmed_by_user: true });
    // The core refuses to create from an input whose headline names evidence that the input does not have. The comparison with the
    // plan waited for the creation and is cancelled with it: left to run, it would hold the one place when the next call arrives.
    const unsupported = structuredClone(input);
    unsupported.slides[0].support[0].evidence_ids = ['missing'];
    for (let attempt = 0; attempt < 3; attempt += 1) {
      assert.match(await session.refusal('create_guided_presentation', { input: unsupported, plan_id: plan.plan_id }), /missing evidence/);
      const created = await session.call('create_guided_presentation', { input, plan_id: plan.plan_id });
      assert.deepEqual([created.slides, created.plan_alignment.aligned], [3, true]);
    }
    assert.equal((await session.call('get_deck_summary')).decks.length, 3, 'a refused creation keeps no deck');
  } finally { await session.client.close(); }
});

test('a validated guided input is stored, corrected by slide and created without being sent again', async () => {
  const session = await connect([], 'guided-input-reuse');
  try {
    const input = structuredClone(guidedExamples().find(entry => entry.profile_id === 'technical-explainer'));
    const review = await session.call('validate_guided_presentation', { input });
    assert.equal(review.ready, true, JSON.stringify(review.issues));
    assert.match(review.input_id, /^gi-[0-9a-f]{16}$/);
    assert.equal((await session.call('validate_guided_presentation', { input })).input_id, review.input_id, 'the same input has the same id');
    const { input_id: _again, ...stored } = await session.call('validate_guided_presentation', { input_id: review.input_id });
    const { input_id: _first, ...whole } = review;
    assert.deepEqual(stored, whole, 'a stored input is reviewed as the input sent whole');

    // Creating from the id gives the deck that the input gives.
    const fromId = await session.call('create_guided_presentation', { input_id: review.input_id });
    const fromInput = await session.call('create_guided_presentation', { input });
    const deck = async deck_id => (await session.call('get_document', { deck_id })).deck;
    assert.deepEqual(await deck(fromId.deck_id), await deck(fromInput.deck_id));
    assert.deepEqual(fromId.validation, fromInput.validation);
    assert.match(await session.refusal('create_guided_presentation', { input, input_id: review.input_id }), /exactly one of input and input_id/);
    assert.match(await session.refusal('create_guided_presentation', {}), /exactly one of input and input_id/);
    assert.match(await session.refusal('validate_guided_presentation', {}), /exactly one of input and input_id/);
    assert.match(await session.refusal('create_guided_presentation', { input_id: 'gi-0000000000000000' }), /^Unknown input_id/);
    await session.refusal('create_guided_presentation', { input_id: review.input_id.slice(3) });

    // A correction sends the corrected slides only. The rest of the stored input stays, and the result is stored under its own id.
    const corrected = { ...input.slides[2], section: '修正した区分' };
    const second = await session.call('validate_guided_presentation', { input_id: review.input_id, replace_slides: [corrected] });
    assert.equal(second.ready, true, JSON.stringify(second.issues));
    assert.notEqual(second.input_id, review.input_id);
    const expected = { ...input, slides: [input.slides[0], input.slides[1], corrected] };
    assert.equal((await session.call('validate_guided_presentation', { input: expected })).input_id, second.input_id, 'the stored correction is the input with those slides replaced');
    assert.equal((await session.call('validate_guided_presentation', { input_id: review.input_id })).input_id, review.input_id, 'the input it started from is unchanged');
    assert.match(await session.refusal('validate_guided_presentation', { input_id: review.input_id, replace_slides: [{ ...corrected, id: 'unknown-slide' }] }), /replace_slides names "unknown-slide", which the stored input does not have/);
    assert.match(await session.refusal('validate_guided_presentation', { input_id: review.input_id, replace_slides: [corrected, corrected] }), /replace_slides repeats "failure"/);
    assert.match(await session.refusal('validate_guided_presentation', { input, replace_slides: [corrected] }), /replace_slides corrects a stored input/);
    await session.refusal('validate_guided_presentation', { input_id: review.input_id, replace_slides: [] });

    // An input that breaks a document rule is reviewed and stored like any other, so that it can be corrected by slide; creation refuses it.
    const breaking = structuredClone(input);
    breaking.slides[0].part = { version: 1, preset: 'list-horizontal/icon-columns', title: '区分', data: { kind: 'icon_columns', items: [{ label: '区分 1', detail: 'A\nB\nC\nD' }, { label: '区分 2', detail: 'E' }] } };
    const broken = await session.call('validate_guided_presentation', { input: breaking });
    assert.equal(broken.ready, false);
    assert.ok(broken.diagnostics.some(diagnostic => diagnostic.code === 'PART_INVALID' && diagnostic.slide_id === 'boundary' && diagnostic.path === '/data/items/0/detail'), JSON.stringify(broken.diagnostics));
    const { input_id: _third, ...brokenAgain } = await session.call('validate_guided_presentation', { input_id: broken.input_id });
    const { input_id: _fourth, ...brokenWhole } = broken;
    assert.deepEqual(brokenAgain, brokenWhole, 'the rules of a stored input are reported as those of an input sent whole');
    assert.match(await session.refusal('create_guided_presentation', { input_id: broken.input_id }), /^The stored input breaks a document rule .*slides\/0\/part\/data\/items\/0\/detail/);
    const repaired = await session.call('validate_guided_presentation', { input_id: broken.input_id, replace_slides: [input.slides[0]] });
    assert.deepEqual([repaired.ready, repaired.input_id], [true, review.input_id], 'replacing the slide gives the input that was ready');

    // The four inputs validated last are kept.
    const titled = index => ({ ...input, title: `合成の題名 ${index}` });
    const first = await session.call('validate_guided_presentation', { input: titled(0) });
    for (let index = 1; index <= 4; index += 1) await session.call('validate_guided_presentation', { input: titled(index) });
    assert.match(await session.refusal('create_guided_presentation', { input_id: first.input_id }), /^Unknown input_id: the server keeps the 4 inputs validated last/);
    assert.match(await session.refusal('validate_guided_presentation', { input_id: first.input_id, replace_slides: [corrected] }), /^Unknown input_id/);
  } finally { await session.client.close(); }
});

test('a guided input is sent in parts, changed by id and created', async () => {
  const session = await connect([], 'guided-input-parts');
  try {
    const input = structuredClone(guidedExamples().find(entry => entry.profile_id === 'technical-explainer'));
    const validate = args => session.call('validate_guided_presentation', args);
    const { inputSchema } = await session.call('get_tool_schema', { name: 'validate_guided_presentation' });
    assert.deepEqual(Object.keys(inputSchema.properties).sort(), ['input', 'input_id', 'plan_id', ...guidedChangeNames].sort(), 'every published change is one that the server applies');
    const whole = await validate({ input });
    // The fields with the first slide, which cites evidence that is still missing, then the other slides with all of the evidence.
    const [first, ...others] = input.slides;
    const started = await validate({ input: { ...input, evidence: [], slides: [first] } });
    assert.equal(started.ready, false);
    assert.ok(started.issues.some(issue => issue.includes('missing evidence')), JSON.stringify(started.issues));
    const complete = await validate({ input_id: started.input_id, add_slides: others, put_evidence: input.evidence });
    assert.equal(complete.ready, true, JSON.stringify(complete.issues));
    assert.equal(complete.input_id, whole.input_id, 'the parts give the input that was sent whole');

    // One call that takes a slide out, puts it back in front with other words, and changes a field: the ids of the inputs are hashes of their content.
    const moved = { ...others[1], parent_message: 'governing', section: '先頭の区分' };
    const changed = await validate({ input_id: complete.input_id, remove_slides: [moved.id], add_slides: [moved], add_after: null, set: { title: '合成の題名' } });
    const expected = { ...input, title: '合成の題名', slides: [moved, first, others[0]] };
    assert.equal(changed.input_id, (await validate({ input: expected })).input_id);
    const reordered = await validate({ input_id: complete.input_id, slide_order: [others[1], first, others[0]].map(slide => slide.id) });
    assert.equal(reordered.input_id, (await validate({ input: { ...input, slides: [others[1], first, others[0]] } })).input_id);
    const created = await session.call('create_guided_presentation', { input_id: whole.input_id });
    assert.equal(created.slides, input.slides.length);

    const refusal = changes => session.refusal('validate_guided_presentation', { input_id: whole.input_id, ...changes });
    assert.match(await refusal({ add_slides: [first] }), /add_slides names ".+", which the input already has/);
    assert.match(await refusal({ slide_order: [first.id] }), /slide_order leaves out/);
    assert.match(await refusal({ set: { slides: [] } }), /slides/, 'set takes no slides');
    assert.match(await session.refusal('validate_guided_presentation', { input, add_slides: [moved], remove_slides: [moved.id] }), /remove_slides, add_slides correct a stored input: pass input_id with them/);
    assert.equal((await validate({ input_id: whole.input_id })).input_id, whole.input_id, 'a refused change leaves the stored input');
  } finally { await session.client.close(); }
});
