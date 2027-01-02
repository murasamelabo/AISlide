import test from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import sharp from 'sharp';
import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { contrastRatio } from '../packages/client/index.mjs';
import { edit, register, openFile } from './testing/edits.mjs';

const coreEnvironment = process.env.AISLIDE_CORE_BINARY ? { AISLIDE_CORE_BINARY: process.env.AISLIDE_CORE_BINARY } : undefined;

// A server with the real core and a folder with one picture that it may read, into which it may write.
async function realServer(run, { profile = 'full', assets = true } = {}) {
  const directory = await mkdtemp(join(tmpdir(), 'aislide-report-'));
  const picture = await sharp({ create: { width: 640, height: 360, channels: 3, background: '#4477AA' } }).png().toBuffer();
  await writeFile(join(directory, 'screen.png'), picture);
  const transport = new StdioClientTransport({ command: process.execPath, args: [resolve('tools/mcp.mjs'), '--tool-profile', profile, ...(assets ? ['--asset-dir', directory] : []), '--output-dir', directory], stderr: 'pipe', env: coreEnvironment });
  const client = new Client({ name: 'report', version: '1.0.0' });
  const raw = (name, input = {}) => client.callTool({ name, arguments: input });
  try {
    await client.connect(transport);
    await run({
      directory, picture, client,
      async tools() { return (await client.listTools()).tools; },
      async call(name, input) {
        const response = await raw(name, input);
        assert.ok(!response.isError, `${name}: ${JSON.stringify(response.content).slice(0, 2000)}`);
        return JSON.parse(response.content[0].text);
      },
      async refused(name, input) {
        const response = await raw(name, input);
        assert.equal(response.isError, true, `${name} was accepted`);
        return response.content[0].text;
      },
    });
  } finally { await client.close(); await rm(directory, { recursive: true, force: true }); }
}

const all = (elements) => elements.flatMap((element) => [element, ...all(element.children ?? [])]);
const picturesIn = (elements) => all(elements).filter(({ type }) => type === 'picture');
// The color that an icon is drawn in: that of a pixel which nothing shines through.
async function ink({ base64 }) {
  const { data, info } = await sharp(Buffer.from(base64, 'base64')).ensureAlpha().raw().toBuffer({ resolveWithObject: true });
  for (let at = 0; at < data.length; at += info.channels) if (data[at + 3] === 255) return data.subarray(at, at + 3).toString('hex').toUpperCase();
  return assert.fail('The icon has no opaque pixel');
}
const head = { title: 'Synthetic rollout', subtitle: 'A plan for a test', period: 'January 2027', source: 'Synthetic example' };
const item = (label, more) => ({ label, ...more });
const icon = (name, more) => ({ icon: { name, ...more } });

test('one call of compile_report makes a slide of every layout, with icons by name, a picture by asset and diagrams that stay managed', { timeout: 240000 }, async () => {
  await realServer(async ({ call, directory, picture }) => {
    const { asset_id } = await register(call, { path: 'screen.png' });
    const sections = [
      { title: 'Synthetic rollout', layout: 'cover', body: ['Operations'] },
      { title: 'Contents', layout: 'agenda' },
      { title: 'Where we stand', layout: 'section' },
      { title: 'Requests take four days', layout: 'chart', highlight: 2, source: 'Synthetic log', notes: 'Say where the numbers come from.', items: [item('Forms come back', { detail: 'One in three.' }), item('Nobody sees the queue', { detail: 'Teams ask by mail.' })],
        chart: { kind: 'column', categories: ['Q1', 'Q2', 'Q3'], series: [{ name: 'Days', values: [2, 3, 4], color: 'C00000' }] } },
      { title: 'Three numbers', layout: 'metrics', metrics: [{ label: 'Requests', value: '120', detail: 'per week', ...icon('inbox') }, { label: 'Days', value: '4.0', ...icon('timer') }, { label: 'Teams', value: '9', ...icon('users-round') }] },
      { title: 'Two tools compared', layout: 'table', highlight: 2, rows: [['', 'Today', 'Portal'], ['Forms', '3', '1'], ['Queues', '9', '1']], body: ['The portal halves the work.'] },
      { title: 'What changes', layout: 'section' },
      { title: 'One portal', layout: 'columns', items: [item('One form', { detail: 'It asks for less.', ...icon('clipboard-list') }), item('One queue', { detail: 'Everybody sees it.', ...icon('list-checks') }), item('One owner', { detail: 'The service desk.', ...icon('user-check', { color: '@accent2' }) })] },
      { title: 'Four steps', layout: 'process', items: ['Ask', 'Approve', 'Do', 'Check'].map((label) => item(label)) },
      { title: 'Three dates', layout: 'timeline', highlight: 1, items: [item('Set up', { date: '2027-02' }), item('Trial', { date: '2027-04' }), item('Go live', { date: '2027-09' })] },
      { title: 'The new form', layout: 'image', image: { asset_id, alt: 'The first page of the form', caption: 'Synthetic screen' }, body: ['It has four fields.'] },
      { title: 'Who does what', layout: 'diagram', part: { preset: 'list-horizontal/icon-cards', data: { kind: 'icon_cards', cards: [{ label: 'Team', detail: 'Asks', ...icon('users-round') }, { label: 'Desk', detail: 'Answers', ...icon('headset') }] } } },
      { title: 'How a request travels', layout: 'diagram', graph: { nodes: [{ id: 'team', label: 'Team' }, { id: 'portal', label: 'Portal', ...icon('app-window') }, { id: 'desk', label: 'Desk' }], edges: [{ id: 'a', source: 'team', target: 'portal' }, { id: 'b', source: 'portal', target: 'desk' }] } },
      { title: 'A voice', layout: 'quote', body: ['Now I know where my request is.', 'A synthetic colleague'] },
      { title: 'The point', layout: 'statement', body: ['One place to ask.'] },
      { title: 'Next steps', layout: 'closing', items: [item('Approve the trial', { date: 'by 31 Jan' }), item('Name two teams', { date: 'by 15 Feb' })] },
    ];
    const made = await call('compile_report', { report: { ...head, sections }, design_preset: 'trust' });
    assert.deepEqual([made.slides, made.slide_ids.length], [sections.length, sections.length]);
    // The answer has the IDs of the report that the deck keeps: one counter for its sections, items and metrics.
    assert.deepEqual([made.sections[0], made.sections[3], made.sections[4]], [{ id: 's1' }, { id: 's4', items: ['i5', 'i6'] }, { id: 's7', metrics: ['i8', 'i9', 'i10'] }]);
    assert.deepEqual(made.issues.map(({ code }) => code).sort(), ['FONT_PARITY_UNVERIFIED', 'SERIES_COLOR_REPLACED']);

    const { deck_id } = made;
    const document = await call('get_document', { deck_id });
    const { deck, parts, report } = document;
    assert.deepEqual(report.sections.map(({ id }) => id), made.sections.map(({ id }) => id));
    const colors = deck.design.theme.colors;
    assert.doesNotMatch(JSON.stringify(document), /clipboard-list|list-checks|users-round|headset|app-window|asset_id/);
    const at = (title) => deck.slides[sections.findIndex((section) => section.title === title)];

    // Icons take the colors of the chosen design, not those of the default theme.
    const inks = await Promise.all(picturesIn(at('One portal').elements).map(ink));
    assert.deepEqual(inks, [colors.accent1, colors.accent1, colors.accent2]);
    for (const title of ['Three numbers', 'Who does what', 'How a request travels']) {
      const drawn = picturesIn(at(title).elements);
      assert.equal(drawn.length, { 'Three numbers': 3, 'Who does what': 2, 'How a request travels': 1 }[title], title);
      for (const each of drawn) assert.ok(contrastRatio(await ink(each), colors.lt1) >= 3, `${title}: ${each.id}`);
    }

    const shown = picturesIn(at('The new form').elements);
    assert.deepEqual(shown.map(({ alt, base64 }) => [alt, base64 === picture.toString('base64')]), [['The first page of the form', true]]);
    assert.match(report.sections[10].image.base64, /^aislide-media:sha256:[0-9a-f]{64}$/, 'the document holds the picture once');
    assert.match(at('Requests take four days').notes, /^Say where the numbers come from\.\n\nSource: Synthetic log$/);
    assert.ok(all(at('Requests take four days').elements).some(({ text }) => text === 'Source: Synthetic log'));
    const chart = all(at('Requests take four days').elements).find(({ type }) => type === 'chart');
    assert.deepEqual([chart.series[0].color, chart.options.style.highlight], ['@accent1', [2]]);

    // Diagrams of the report are parts that can be changed as such, also in the saved file.
    assert.deepEqual(parts.map(({ spec, stale }) => [spec.preset, stale]), [['list/agenda', false], ['flow/milestones', false], ['list-horizontal/icon-cards', false], ['diagram/custom', false]]);
    const saved = await call('export_file', { deck_id, filename: 'report.pptx' });
    assert.deepEqual(saved.warnings.map((warning) => warning.split(':')[0]), ['REPORT_IN_FILE']);
    const opened = await openFile(call, (await readFile(join(directory, 'report.pptx'))).toString('base64'));
    assert.deepEqual((await call('get_document', { deck_id: opened.deck_id })).parts.map(({ spec, stale }) => [spec.preset, stale]), parts.map(({ spec, stale }) => [spec.preset, stale]));
    const { issues } = (await call('preflight_presentation', { deck_id, checks: ['measurements'] })).measurements;
    assert.deepEqual(issues.filter(({ code }) => code === 'TEXT_OVERFLOW'), []);
  });
});

test('an example of part_catalog whose data has a title stands in a section as it is, and in the other tools without the title of the part', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused, directory }) => {
    const catalog = await call('part_catalog', { detail: 'full' });
    const hasTitle = (value) => value !== null && typeof value === 'object' && (typeof value.title === 'string' && value.title !== '' || Object.values(value).some(hasTitle));
    const examples = [...catalog.presets, ...catalog.related].map(({ example }) => example).filter(({ data }) => hasTitle(data));
    assert.deepEqual(examples.map(({ preset }) => preset), ['diagram/custom']);
    const named = ({ parts }) => parts.map(({ spec, stale }) => [spec.title, spec.subtitle, stale]);
    for (const design_preset of ['trust', 'pop']) {
      const sections = examples.map(({ preset, data }, index) => ({ title: `How it works ${index + 1}`, layout: 'diagram', part: { preset, data } }));
      const { deck_id, issues } = await call('compile_report', { report: { ...head, sections }, design_preset });
      assert.deepEqual(issues.filter(({ code }) => code === 'SECTION_FIELD_UNUSED').map(({ severity, message }) => [severity, ...message.split(' ').filter((word) => word.startsWith('report.'))]), [['info', 'report.sections[0].part.data.graph.title', 'report.sections[0].part.data.graph.subtitle']]);
      const titles = examples.map(({ title, subtitle }) => [title, subtitle, false]);
      const made = await call('get_document', { deck_id });
      assert.deepEqual(named(made), titles);
      const texts = all(made.deck.slides[0].elements).map(({ text }) => text);
      assert.deepEqual(['How it works 1', examples[0].title].map((title) => texts.includes(title)), [true, false]);
      await call('export_file', { deck_id, filename: `${design_preset}.pptx` });
      const opened = await openFile(call, (await readFile(join(directory, `${design_preset}.pptx`))).toString('base64'));
      assert.deepEqual(named(await call('get_document', { deck_id: opened.deck_id })), titles);
    }
    for (const { preset, title, subtitle, data } of examples) {
      const spec = { version: 1, preset, title: '', data };
      await call('create_part', { id: 'alone', spec });
      const { deck_id } = await call('create_presentation', { title: 'Synthetic' });
      const { revision, hash } = await call('get_document', { deck_id });
      const operations = [{ op: 'compose_slide', slide_id: 'slide-1', id: 'made', spec: { title: 'How it works', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec } } } }, { op: 'add_part', slide_id: 'slide-1', id: 'added', spec }];
      await call('apply_operations', { deck_id, expected_revision: revision, expected_hash: hash, operations });
      assert.deepEqual(named(await call('get_document', { deck_id })), [[title, subtitle, false], [title, subtitle, false]]);
      assert.match(await refused('create_part', { id: 'alone', spec: { ...spec, title: 'Another title' } }), /graph titles must match part metadata: the title of the part is "Another title"/);
    }
  });
});

test('compile_report says that it can take edits away for good, for clients that ask before such a call', { timeout: 120000 }, async () => {
  await realServer(async ({ tools }) => {
    const listed = await tools();
    assert.deepEqual(listed.filter(({ annotations }) => annotations.destructiveHint).map(({ name }) => name), ['compile_report']);
    assert.deepEqual(listed.find(({ name }) => name === 'compile_report').annotations, { readOnlyHint: false, destructiveHint: true, openWorldHint: false });
  });
});

test('compile_report with a deck_id makes slides of that deck anew, in its colors or in another design, and undo takes it back', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused }) => {
    const portal = { title: 'One portal', layout: 'columns', items: [item('One form', { detail: 'It asks for less.', ...icon('clipboard-list') }), item('One queue', { detail: 'Everybody sees it.', ...icon('list-checks') })] };
    const steps = { title: 'Decide today', layout: 'closing', body: ['Then we start in March.'], items: [item('Approve the trial', { date: 'by 31 Jan' }), item('Name two teams', { date: 'by 15 Feb' })] };
    const { deck_id, sections: [{ id, items }] } = await call('compile_report', { report: { ...head, sections: [portal] }, design_preset: 'trust' });
    const kept = { ...portal, title: 'One portal for all requests', id, items: portal.items.map((entry, index) => ({ ...entry, id: items[index] })) };
    const { theme } = (await call('get_document', { deck_id })).deck.design;
    await call('apply_theme', { deck_id, expected_revision: 0, theme: { ...theme, colors: { ...theme.colors, accent1: '7A2E8C' } } });

    const again = (more) => ({ report: { ...head, sections: [kept, steps] }, deck_id, ...more });
    const shown = async () => { const { design, slides } = (await call('get_document', { deck_id })).deck; return [design.masters[0].name, design.theme.colors.accent1, slides.length, (await Promise.all(picturesIn(slides[0].elements).map(ink)))[0]]; };
    // The deck keeps the accent that somebody chose, also where the call names its design as the first one did.
    const made = await call('compile_report', again({ expected_revision: 1, design_preset: 'trust' }));
    assert.deepEqual([made.changes, 'overwritten' in made], [{ kept: [], remade: ['s1'], added: ['s4'], removed: [], own: [] }, false]);
    assert.deepEqual([made.deck_id, made.slides, made.slide_ids, made.revision, made.issues.map(({ code }) => code)], [deck_id, 2, ['s1', 's4'], 2, ['FONT_PARITY_UNVERIFIED']]);
    assert.deepEqual(await shown(), ['Trusted report', '7A2E8C', 2, '7A2E8C']);
    const { colors } = (await call('get_design', { preset_id: 'public' })).presets[0].design.theme;
    assert.deepEqual(made.sections, [{ id, items }, { id: 's4', items: ['i5', 'i6'] }]);
    // The next steps are sent without their IDs, so they are new ones, and those from before go.
    await call('compile_report', again({ expected_revision: 2, design_preset: 'public', remove: ['s4'] }));
    assert.deepEqual(await shown(), ['Civic clarity', colors.accent1, 2, colors.accent1]);
    for (const _ of [1, 2]) await call('undo', { deck_id });
    // The icon of the first call was drawn before the theme changed.
    assert.deepEqual(await shown(), ['Trusted report', '7A2E8C', 1, theme.colors.accent1]);
    assert.equal((await call('get_deck_summary')).decks.length, 1);

    assert.match(await refused('compile_report', again({})), /needs expected_revision with deck_id/);
    assert.match(await refused('compile_report', again({ expected_revision: 1 })), /Revision conflict/);
    assert.match(await refused('compile_report', { report: { ...head, sections: [steps] }, design_preset: 'trust', expected_revision: 0 }), /expected_revision belongs to deck_id/);
    assert.match(await refused('compile_report', { report: { ...head, sections: [steps] }, design_preset: 'trust', remove: ['s1'] }), /remove belongs to deck_id/);
    assert.match(await refused('compile_report', { report: { ...head, sections: [kept] }, design_preset: 'trust' }), /ID_RESERVED/);
    // A plan is for new decks.
    await call('set_proposal_mode', { mode: 'on' });
    const { revision } = await call('get_deck_summary', { deck_id });
    // What the report leaves out without a word is named with its title, and the deck stays as it was.
    const lost = await refused('compile_report', { deck_id, expected_revision: revision, report: { ...head, sections: [steps] } });
    assert.match(lost, /IDS_MISSING.*s1 "One portal" \(i2 "One form", i3 "One queue"\)/);
    assert.equal((await call('get_deck_summary', { deck_id })).revision, revision);
    assert.equal((await call('compile_report', again({ expected_revision: revision }))).slides, 2);
    assert.match(await refused('compile_report', { report: { ...head, sections: [steps] }, design_preset: 'trust' }), /plan_id/);
  });
});

test('compile_report takes the outline that made the deck again without ids, and names the ones that nobody can be sure of', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused, directory }) => {
    const { asset_id } = await register(call, { path: 'screen.png' });
    const outline = () => ({ ...head, sections: [
      { title: 'Synthetic rollout', layout: 'cover', image: { asset_id, alt: '' } },
      { title: 'One portal', layout: 'columns', items: [item('One form', { detail: 'It asks for less.', ...icon('clipboard-list') }), item('One queue', { detail: 'Everybody sees it.', ...icon('list-checks') })] },
      { title: 'The plan', layout: 'diagram', part: { preset: 'list/icon-rows', data: { kind: 'icon_rows', rows: [item('Ask', { detail: 'In May' }), item('Approve', { detail: 'In June' })] } } },
      { title: 'Decide today', layout: 'closing', items: [item('Approve the trial', { date: 'by 31 Jan' }), item('Name two teams', { date: 'by 15 Feb' })] },
    ] });
    const made = await call('compile_report', { report: outline(), design_preset: 'trust' });
    assert.equal('adopted' in made, false);
    await call('export_file', { deck_id: made.deck_id, filename: 'rollout.pptx' });
    const opened = await openFile(call, (await readFile(join(directory, 'rollout.pptx'))).toString('base64'));
    const ids = ['s1', 's2', 'i3', 'i4', 's5', 'i6', 'i7', 's8', 'i9', 'i10'];
    for (const { deck_id } of [made, opened]) {
      const send = (report, more) => call('compile_report', { deck_id, report, ...more });
      const same = await send(outline(), { expected_revision: 0 });
      assert.deepEqual([same.revision, same.changes.kept, same.adopted, same.sections], [0, ['s1', 's2', 's5', 's8'], ids, made.sections]);
      const changed = outline();
      changed.sections[1].items[0].detail = 'It asks for four fields.';
      changed.sections[2].part.data.rows[1].label = 'Decide';
      changed.sections[3].title = 'Decide this week';
      const next = await send(changed, { expected_revision: 0 });
      assert.deepEqual([next.changes, next.adopted, next.sections], [{ kept: ['s1'], remade: ['s2', 's5', 's8'], added: [], removed: [], own: [] }, ids, made.sections]);
      // Another card in the place of one is named, and the call that says that the former one goes makes it.
      changed.sections[1].items[1] = item('One owner', { detail: 'The service desk.' });
      const error = await refused('compile_report', { deck_id, report: changed, expected_revision: 1 });
      assert.match(error, /IDS_MISSING.*nor in remove: i4 "One queue"\. Give/);
      const last = await send(changed, { expected_revision: 1, remove: ['i4'] });
      assert.deepEqual([last.sections[1], last.adopted], [{ id: 's2', items: ['i3', 'i11'] }, ids.filter((id) => id !== 'i4')]);
      // With ids nothing is adopted, and the answer does not speak of it.
      const { report } = await call('get_document', { deck_id, binary: 'omit' });
      assert.equal('adopted' in await send(report, { expected_revision: 2 }), false);
    }
  });
});

test('compile_report changes the report of an opened file, leaves the slides of its other sections alone and names the edits that it keeps and replaces', { timeout: 120000 }, async () => {
  await realServer(async ({ call, directory }) => {
    const say = (title, text) => ({ title, layout: 'statement', body: [text] });
    const made = await call('compile_report', { report: { ...head, sections: [say('Costs', 'Each user pays for a license.'), say('Training', 'Two short lessons.')] }, design_preset: 'trust' });
    await call('export_file', { deck_id: made.deck_id, filename: 'plan.pptx' });
    const { deck_id } = await openFile(call, (await readFile(join(directory, 'plan.pptx'))).toString('base64'));
    const { report, deck: { slides } } = await call('get_document', { deck_id });
    for (const [revision, { id, elements }] of slides.entries()) {
      const statement = all(elements).find(({ text }) => /license|lessons/.test(text ?? ''));
      await call('update_text', { deck_id, slide_id: id, element_id: statement.id, text: `By hand on ${id}`, expected_revision: revision });
    }
    const [costs, training] = report.sections;
    const changed = await call('compile_report', { deck_id, expected_revision: 2, report: { ...report, sections: [costs, { ...training, title: 'Two lessons' }] } });
    assert.deepEqual([changed.changes, changed.slides], [{ kept: ['s1'], remade: ['s2'], added: [], removed: [], own: [] }, 2]);
    const named = (edits) => edits?.map(({ slide_id, what, was }) => [slide_id, what, was]);
    const byHand = async () => (await call('get_document', { deck_id })).deck.slides.map((slide, index) => JSON.stringify(slide).includes(`By hand on s${index + 1}`));
    // The report says about the lessons what it said before, so the words on the slide stay.
    assert.deepEqual([named(changed.kept_edits), 'overwritten' in changed, await byHand()], [[['s2', 'text', 'By hand on s2']], false, [true, true]]);
    assert.ok(changed.issues.some(({ code }) => code === 'SLIDE_EDITS_KEPT'));
    const other = await call('compile_report', { deck_id, expected_revision: 3, report: { ...report, sections: [costs, { ...training, title: 'Two lessons', body: ['Three short lessons.'] }] } });
    assert.deepEqual([named(other.overwritten), 'kept_edits' in other, await byHand()], [[['s2', 'text', 'By hand on s2']], false, [true, false]]);
    assert.ok(other.issues.some(({ code }) => code === 'SLIDE_EDITS_REPLACED'));
  });
});

test('the entries of a list have ids in the report and in the part, and keep them when they change', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused }) => {
    const plan = (rows) => ({ title: 'The plan', layout: 'diagram', part: { preset: 'list/icon-rows', data: { kind: 'icon_rows', rows } } });
    const { deck_id, sections } = await call('compile_report', { report: { ...head, sections: [plan([item('Ask'), item('Approve')])] }, design_preset: 'trust' });
    assert.deepEqual(sections, [{ id: 's1', part: ['i2', 'i3'] }]);
    const again = (rows, more) => ({ deck_id, expected_revision: 0, report: { ...head, sections: [{ ...plan(rows), id: 's1' }] }, ...more });
    assert.match(await refused('compile_report', again([item('Ask', { id: 'i2' }), item('Check')])), /IDS_MISSING.*i3 "Approve"/);
    const made = await call('compile_report', again([item('Order'), item('Ask', { id: 'i2' }), item('Decide', { id: 'i3' })]));
    assert.deepEqual(made.sections, [{ id: 's1', part: ['i4', 'i2', 'i3'] }]);
    const { parts: [{ element_id, spec }], deck } = await call('get_document', { deck_id });
    assert.deepEqual(spec.data.rows.map(({ id }) => id), ['i4', 'i2', 'i3']);
    assert.match(all(deck.slides[0].elements).find(({ id }) => id === `${element_id}.i3.text`).text, /Decide/);

    // A part that somebody adds by hand has ids as well. No other entry gets one that is used up.
    const list = (items) => ({ version: 1, preset: 'list/agenda', title: 'Steps', data: { kind: 'agenda', items } });
    const own = await call('create_presentation', { title: 'Synthetic steps' });
    const change = (op, expected_revision, items, send) => edit(call, op, { deck_id: own.deck_id, expected_revision, slide_id: 'slide-1', id: 'steps', spec: list(items) }, send);
    const ids = async () => (await call('get_document', { deck_id: own.deck_id })).parts[0].spec.data.items.map(({ id }) => id);
    await change('add_part', 0, [item('Ask'), item('Approve')]);
    assert.deepEqual(await ids(), ['i1', 'i2']);
    await change('update_part', 1, [item('Order'), item('Ask', { id: 'i1' }), item('Decide', { id: 'i2' })]);
    assert.deepEqual(await ids(), ['i3', 'i1', 'i2']);
    assert.match(await change('update_part', 2, [item('Order'), item('Ask', { id: 'i9' })], refused), /ID_UNKNOWN/);
  });
});

test('a report that was read without the bytes of its pictures can be changed and given back', { timeout: 120000 }, async () => {
  await realServer(async ({ call, picture }) => {
    const { asset_id } = await register(call, { path: 'screen.png' });
    const form = { title: 'The new form', layout: 'image', image: { asset_id, alt: 'The first page of the form' }, body: ['It has four fields.'] };
    const portal = { title: 'One portal', layout: 'columns', items: [item('One form', { detail: 'It asks for less.', ...icon('clipboard-list') }), item('One queue', { detail: 'Everybody sees it.', ...icon('list-checks') })] };
    const { deck_id } = await call('compile_report', { report: { ...head, sections: [form, portal] }, design_preset: 'public' });
    const shown = async () => (await call('get_document', { deck_id })).deck.slides.map(({ elements }) => picturesIn(elements).map(({ base64 }) => base64));
    const drawn = await shown();
    assert.deepEqual([drawn.map(({ length }) => length), drawn[0][0] === picture.toString('base64')], [[1, 2], true]);
    // Reads the report, gives all of its sections another title and sends it back. Answers what was left out of it.
    const change = async (word, expected) => {
      const { revision, report, omitted } = await call('get_document', { deck_id, binary: 'omit' });
      for (const { base64 } of [report.sections[0].image, ...report.sections[1].items.map((entry) => entry.icon)]) assert.match(base64, /^aislide-media:sha256:[0-9a-f]{64}$/);
      await call('compile_report', { deck_id, expected_revision: revision, report: { ...report, sections: report.sections.map((section) => ({ ...section, title: `${section.title} ${word}` })) } });
      assert.deepEqual(await shown(), expected);
      return omitted.binary.filter(({ path }) => path.startsWith('/report/'));
    };
    assert.deepEqual(await change('now', drawn), []);
    // No slide shows the pictures now, so that the report holds them itself.
    const { revision, hash, deck } = await call('get_document', { deck_id });
    await call('apply_operations', { deck_id, expected_revision: revision, expected_hash: hash, operations: deck.slides.map(({ id, elements }) => ({ op: 'remove_elements', slide_id: id, ids: picturesIn(elements).map((element) => element.id) })) });
    assert.deepEqual(await shown(), [[], []]);
    // What somebody has taken off a slide stays away while its section says the same of it.
    assert.deepEqual(await change('again', [[], []]), [['/report/sections/0/image/base64', drawn[0][0]], ['/report/sections/1/items/0/icon/base64', drawn[1][0]], ['/report/sections/1/items/1/icon/base64', drawn[1][1]]]
      .map(([path, base64]) => ({ path, bytes: Buffer.from(base64, 'base64').length })));
    const { report } = await call('get_document', { deck_id });
    assert.deepEqual([report.sections[0].image, ...report.sections[1].items.map((entry) => entry.icon)].map(({ base64 }) => base64), drawn.flat());
  });
});

test('the example of the guide works as it stands', { timeout: 120000 }, async () => {
  const page = await readFile(resolve('docs/authoring/report-sections.md'), 'utf8');
  const input = JSON.parse(page.match(/```json\r?\n([\s\S]*?)```/)[1]);
  await realServer(async ({ call }) => {
    const { slides, issues } = await call('compile_report', input);
    assert.deepEqual([slides, issues.map(({ code }) => code)], [input.report.sections.length, ['FONT_PARITY_UNVERIFIED']]);
  });
});

test('compile_report refuses by the path of the field, says what to do, and makes no deck', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused }) => {
    const attempt = (section, more = { design_preset: 'trust' }) => refused('compile_report', { report: { ...head, sections: [section] }, ...more });
    const two = [item('First'), item('Second')];
    assert.match(await attempt({ title: 'Icons', layout: 'columns', items: [item('First', icon('secure-shield')), item('Second')] }), /\/report\/sections\/0\/items\/0\/icon\/name: icon "secure-shield" is not in the installed Lucide library; near names: ShieldCheck/);
    assert.match(await attempt({ title: 'Items', layout: 'columns', items: two }, { design_preset: 'none' }), /design_preset "none" is the empty page of create_presentation, .* leave design_preset out/);
    assert.match(await attempt({ title: 'Dates', layout: 'timeline', items: two }), /report\.sections\[0\]\.items\[0\]\.date: an event of a timeline requires its date/);
    assert.match(await attempt({ title: 'Diagram', layout: 'diagram' }), /report\.sections\[0\]: a diagram section requires part .* or graph/);
    assert.match(await attempt({ title: 'Highlight', layout: 'table', rows: [['', 'A'], ['x', '1']], highlight: 4 }), /report\.sections\[0\]\.highlight: 4 is not one of the 2 columns, which are counted from 0/);
    assert.match(await attempt({ title: 'Steps', layout: 'process', body: ['Only one'] }), /Process requires 2-6 items, or 2-4 steps in body; actual=1/);
    assert.match(await attempt({ title: 'Long', layout: 'columns', items: Array.from({ length: 6 }, (_, index) => item(`Topic ${index + 1}`, { detail: 'A detail that goes on and on. '.repeat(8).slice(0, 240) })), body: ['And a sentence below them.'] }), /report\.sections\[0\] does not fit the trust design .*shorten the text or split the section/);
    assert.deepEqual((await call('get_deck_summary')).decks, []);
  });
});

test('the first contact leads to the choice of photos, and the tool list names all of them', { timeout: 120000 }, async () => {
  for (const assets of [false, true]) await realServer(async ({ client, call, tools }) => {
    const words = client.getInstructions();
    assert.match(words, /^New deck: first choose photos that fit it \(preset_photos\), own ones or none, then compile_report/);
    assert.match(words, /Photos set a mood, prove nothing; fetch or generate one only with consent\./);
    const listed = await tools();
    assert.equal(listed.length, 10);
    const compile = listed.find(({ name }) => name === 'compile_report');
    assert.match(compile.description.slice(0, 340), /Choose its photos first: preset ones that fit the content, own ones \(the user's, or made or fetched with consent\), or none\./);

    const { photos, own, license } = await call('preset_photos');
    const note = JSON.stringify(compile.inputSchema).match(/"alt\\?":\\?"\\?"\}: ([a-z, ]+) \(preset_photos describes them\)/)?.[1];
    assert.deepEqual(note?.split(', '), photos.map(({ use }) => use.asset_id.replace('photo:', '')), 'the note of image names the photos of the catalog');
    assert.equal(license, 'CC0-1.0');
    for (const photo of photos) assert.deepEqual(Object.keys(photo), ['use', 'group', 'subject', 'shows', 'mood', 'tone', 'calm', 'people', 'author']);
    for (const text of [own, (await client.getPrompt({ name: 'author_presentation' })).messages[0].content.text]) {
      assert.match(text, /a file of the user, or one that you make or get with the consent of the user/);
      assert.equal(/started without --asset-dir.*start it again with --asset-dir/.test(text), !assets);
      assert.equal(/register_assets gives its asset_id/.test(text), assets);
    }
    const workflow = (await client.readResource({ uri: 'aislide://authoring/workflow' })).contents[0].text;
    assert.ok(workflow.indexOf('Decide about photos before the outline') < workflow.indexOf('start with compile_report and a design_preset'));

    for (const query of ['photo', 'picture', 'stock image', 'cover', '写真', '画像']) assert.ok((await call('discover_tools', { query })).tools.some(({ name }) => name === 'preset_photos'), query);
  }, { profile: 'compact', assets });
});

test('a preset photo goes in by its name, takes no place for assets, and is exchanged with the report', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused }) => {
    const photo = (name, more) => ({ image: { asset_id: `photo:${name}`, alt: '', ...more } });
    const sections = [{ title: 'Synthetic harbor', layout: 'cover', ...photo('sea') }, { title: 'Where we stand', layout: 'section', ...photo('road', { arrangement: 'band' }) }, { title: 'The point', layout: 'statement', body: ['One place to ask.'] }];
    const made = await call('compile_report', { report: { ...head, sections }, design_preset: 'trust' });
    assert.equal(made.hint, undefined);
    const { deck_id } = made;
    const before = await call('get_document', { deck_id });
    const shown = before.deck.slides.map(({ elements }) => picturesIn(elements));
    assert.deepEqual(shown.map((pictures) => pictures.map(({ mime_type, alt }) => [mime_type, alt])), [[['image/jpeg', '']], [['image/jpeg', '']], []]);
    const { width, height, format } = await sharp(Buffer.from(shown[0][0].base64, 'base64')).metadata();
    assert.deepEqual([width, height, format], [1920, 1280, 'jpeg']);
    assert.ok(!JSON.stringify(before).includes('photo:'));

    const { report } = before;
    const changed = await call('compile_report', { deck_id, expected_revision: made.revision, report: { ...report, sections: [{ ...report.sections[0], ...photo('mountain') }, { ...report.sections[1], ...photo('road', { arrangement: 'band' }) }, report.sections[2]] } });
    assert.deepEqual([changed.changes.remade, changed.changes.kept.length, changed.hint], [[made.slide_ids[0]], 2, undefined]);
    const after = await call('get_document', { deck_id });
    assert.notEqual(picturesIn(after.deck.slides[0].elements)[0].base64, shown[0][0].base64);
    assert.deepEqual(after.deck.slides.slice(1), before.deck.slides.slice(1));

    await edit(call, 'add_picture', { deck_id, expected_revision: changed.revision, slide_id: made.slide_ids[2], id: 'more', asset_id: 'photo:sea', alt: 'A calm sea', frame: { x: 900, y: 400, width: 300, height: 200 }, fit: 'cover' });
    const columns = { version: 1, preset: 'list-horizontal/image-columns', title: 'Places', data: { kind: 'image_columns', items: ['sea', 'road'].map((name) => ({ label: name, ...photo(name, { alt: `The ${name}` }) })) } };
    const part = await call('create_part', { id: 'places', spec: columns });
    assert.equal(picturesIn(part.children ?? part.element.children).length, 2, 'the pictures of a part too');
    const { assets } = await call('get_deck_summary');
    assert.deepEqual(assets, []);
    const { assets: [gray] } = await call('prepare_assets', { assets: [{ asset_id: 'photo:sea', params: { grayscale: true, resize_longest_side: 300 } }] });
    assert.deepEqual([gray.source_asset_id, gray.width, gray.height], ['photo:sea', 300, 200]);
    await call('close_asset', { asset_id: gray.asset_id });

    const unknown = await refused('compile_report', { report: { ...head, sections: [{ title: 'Synthetic stock', layout: 'cover', ...photo('warehouse') }] }, design_preset: 'trust' });
    assert.match(unknown, /report\.sections\[0\]\.image: there is no preset photo "warehouse"; there are meeting, team, .*food\. preset_photos describes them/);
    const handles = [['close_asset', { asset_id: 'photo:sea' }], ['open_presentation', { asset_id: 'photo:sea' }], ['inspect_file', { asset_id: 'photo:sea' }], ['ingest_source', { name: 'sea.csv', format: 'csv', asset_id: 'photo:sea' }]];
    for (const [name, input] of handles) assert.match(await refused(name, input), /asset_id/, name);
  });
});

test('a new deck has the default design where none is named, and the theme and the font that are named with it', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused, tools }) => {
    const { presets } = await call('get_design');
    const [{ id: usual }, ...more] = presets.filter((preset) => preset.default);
    assert.deepEqual(more, []);
    // The texts that name the default name this one.
    const listed = await tools();
    const text = (name) => { const { description, inputSchema } = listed.find((tool) => tool.name === name); return description + JSON.stringify(inputSchema); };
    const read = (path) => readFile(path, 'utf8');
    for (const [where, written, pattern] of [
      ['create_presentation', text('create_presentation'), /in the (\w+) design for freeform pages/], ['compile_report', text('compile_report'), /(\w+) \(the default\)/],
      ['compile_data_report', text('compile_data_report'), /(\w+) when left out/], ['generate_report', text('generate_report'), /(\w+) when left out/],
      ['docs/api.md', await read('docs/api.md'), /Without a preset the presentation has the design `(\w+)`/],
      ['docs/authoring/report-sections.md', await read('docs/authoring/report-sections.md'), /When no preset is named, a new deck has `(\w+)`/],
      ['docs/authoring/README.md', await read('docs/authoring/README.md'), /`design_preset` \(`(\w+)` when none is named\)/], ['README.md', await read('README.md'), /without it the deck has `(\w+)`/],
    ]) assert.equal(pattern.exec(written)?.[1], usual, where);

    const look = async ({ deck_id }) => { const document = await call('get_document', { deck_id }); await call('close_deck', { deck_id }); return document; };
    const { source_id } = await call('ingest_source', { name: 'cities.csv', format: 'csv', base64: Buffer.from('City,Sales\nTokyo,12\nOsaka,8\n').toString('base64') });
    const mapping = { title: 'Cities', period: '2026', table_index: 0, category_column: 0, value_columns: [1], row_start: 0, row_count: 2, chart_kind: 'column' };
    const report = { ...head, sections: [{ title: 'Two steps', layout: 'process', body: ['Ask', 'Answer'] }] };
    const theme = { ...presets.find(({ id }) => id === 'pop').design.theme, name: 'Synthetic company' };
    for (const make of [(setup) => call('compile_report', { report, ...setup }), (setup) => call('compile_data_report', { source_id, mapping, ...setup }), (setup) => call('create_presentation', { title: 'Empty', setup })]) {
      const { deck: made, parts } = await look(await make({}));
      const named = await look(await make({ design_preset: usual }));
      assert.deepEqual([made, parts], [named.deck, named.parts]);
      const { theme: own, masters } = (await look(await make({ theme, font_family: 'Yu Gothic' }))).deck.design;
      assert.deepEqual([own.name, own.colors, own.fonts.major, masters[0].name], [theme.name, theme.colors, 'Yu Gothic', made.design.masters[0].name]);
    }
    const { deck: empty } = await look(await call('create_presentation', { title: 'Empty', setup: { design_preset: 'none' } }));
    assert.deepEqual([empty.slides[0].elements, empty.design.masters[0].elements], [[], []]);
    for (const [tool, input] of [['compile_report', { report }], ['compile_data_report', { source_id, mapping }], ['generate_report', { prompt: 'Synthetic', slide_count: 1 }]]) {
      const [, named] = /design_preset "none" is the empty page of create_presentation.*name a preset, or leave design_preset out of a new report, which is (\w+) then/.exec(await refused(tool, { ...input, design_preset: 'none' })) ?? [];
      assert.equal(named, usual, tool);
    }
    // A changed report takes another theme and another font with the design that the deck has.
    const { deck_id } = await call('compile_report', { report, design_preset: 'minimal' });
    const { report: made } = await call('get_document', { deck_id });
    await call('compile_report', { deck_id, expected_revision: 0, report: made, theme, font_family: 'Yu Gothic' });
    const { deck: changed } = await look({ deck_id });
    assert.deepEqual([changed.design.theme.colors, changed.design.theme.fonts.minor, changed.design.masters[0].name], [theme.colors, 'Yu Gothic', presets.find(({ id }) => id === 'minimal').design.masters[0].name]);
  });
});

test('a deck whose report was made without a design keeps its slides until one is named, and the refusal says how to change the words', { timeout: 120000 }, async () => {
  await realServer(async ({ call, refused }) => {
    const { deck_id } = await openFile(call, (await readFile('crates/aislide-core/tests/fixtures/report-without-design.pptx')).toString('base64'));
    const before = await call('get_document', { deck_id, binary: 'omit' });
    const report = structuredClone(before.report);
    assert.equal((await call('compile_report', { deck_id, expected_revision: 0, report })).revision, 0);
    report.sections[3].title = 'What the day costs';
    const error = await refused('compile_report', { deck_id, expected_revision: 0, report });
    assert.match(error, /REPORT_WITHOUT_DESIGN: nothing was changed, and the slides keep their look.*name design_preset, for example trust/);
    assert.equal((await call('get_deck_summary', { deck_id })).hash, before.hash);
    const operations = JSON.parse(/apply_operations with operations (\[.*\])\. Other changes/.exec(error)[1]);
    assert.deepEqual(operations.map(({ slide_id, id }) => [slide_id, id]), [['s4', 'title']]);
    const { revision } = await call('apply_operations', { deck_id, expected_revision: 0, expected_hash: before.hash, operations });
    const { deck: { slides } } = await call('get_document', { deck_id, binary: 'omit' });
    assert.deepEqual(slides.slice(0, 3), before.deck.slides.slice(0, 3));
    assert.equal(slides[3].elements.find(({ id }) => id === 'title').text, 'What the day costs');
    const made = await call('compile_report', { deck_id, expected_revision: revision, report, design_preset: 'trust' });
    assert.deepEqual([made.changes.remade, made.issues.map(({ code }) => code)], [['s1', 's2', 's3', 's4'], ['FONT_PARITY_UNVERIFIED', 'SLIDE_EDITS_UNKNOWN']]);
    await call('undo', { deck_id });
    assert.deepEqual((await call('get_document', { deck_id, binary: 'omit' })).deck.slides, slides);
  });
});

test('a new deck without any picture where one could stand says so once', { timeout: 120000 }, async () => {
  await realServer(async ({ call }) => {
    const cover = { title: 'Synthetic plan', layout: 'cover' };
    const steps = { title: 'Two steps', layout: 'process', body: ['Ask', 'Answer'] };
    const make = (sections, more = { design_preset: 'trust' }) => call('compile_report', { report: { ...head, sections }, ...more });
    const made = await make([cover, steps]);
    assert.match(made.hint, /^No picture was chosen .* preset_photos lists fitting ones\.$/);
    assert.ok(!made.issues.some(({ message }) => /picture|photo/.test(message)), 'it is no issue');
    const { report } = await call('get_document', { deck_id: made.deck_id });
    assert.equal((await call('compile_report', { deck_id: made.deck_id, expected_revision: 0, report: { ...report, title: 'Synthetic plan, second' } })).hint, undefined);
    assert.equal((await make([steps])).hint, undefined, 'no slide for a photo');
    assert.equal((await make([cover, steps], {})).hint, made.hint);
    const { asset_id } = await register(call, { path: 'screen.png' });
    assert.equal((await make([cover, { title: 'The point', layout: 'statement', body: ['One place.'], image: { asset_id, alt: 'A screen' } }])).hint, undefined, 'an own picture is one');
  });
});
