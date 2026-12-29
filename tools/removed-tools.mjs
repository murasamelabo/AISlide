// The names that were MCP tools and are none any more, and the call that does the work of each now. The table answers a client, a skill or a
// script that still has an old name, and docs/api.md prints it. An entry can go two releases after the tool went.

// A call that a former tool is replaced by: the tool, the arguments that only the caller knows, and the others as an example. `only` names what
// get_tool_schema shows of a long schema, and `note` says what an example cannot.
const operation = (op, fields, more = []) => ({ tool: 'apply_operations', given: ['deck_id', 'expected_revision', 'expected_hash'], example: { operations: [{ op, slide_id: 's2', ...fields }, ...more] }, only: [op] });

const tool = (tool, example = {}, note, given = ['deck_id']) => ({ tool, given, example, ...(note ? { note } : {}) });
const check = name => tool('preflight_presentation', { checks: [name] });
const picture = note => tool('preview_presentation', { options: { page_indices: [0] } }, note);

const steps = { version: 1, preset: 'flow/open-steps', title: 'Steps', data: { kind: 'open_steps', steps: [{ label: 'Ask' }, { label: 'Decide' }] } };
const graph = { version: 1, title: 'Request path', nodes: [{ id: 'app', label: 'App', x: 80, y: 200 }, { id: 'store', label: 'Store', x: 480, y: 200 }], edges: [{ id: 'saves', source: 'app', target: 'store', label: 'saves' }] };
const frame = { x: 72, y: 120, width: 500, height: 80 };

export const removedTools = {
	add_elements: operation('add_elements', { elements: [{ type: 'rect', id: 'box', ...frame, fill: '@accent1' }] }),
	set_frame: operation('set_frame', { id: 't', frame }),
	set_frames: operation('set_frame', { id: 't', frame }, [{ op: 'set_frame', slide_id: 's2', id: 'box', frame }]),
	set_text_style: operation('set_text_style', { ids: ['t'], style: { bold: true } }),
	set_surface: operation('set_surface', { ids: ['box'], surface: { fill: '@accent1' } }),
	set_effects: operation('set_effects', { ids: ['box'], effects: { shadow: null } }),
	set_text_padding: operation('set_text_padding', { ids: ['box'], padding: null }),
	set_rich_text: operation('set_rich_text', { id: 't', paragraphs: [{ runs: [{ text: 'New words' }] }] }),
	compose_slide: operation('compose_slide', { id: 'page', spec: { title: 'The message', pattern: { id: 'focus/full' }, slots: { primary: { kind: 'part', spec: steps } } } }),
	set_slide_background: operation('set_slide_background', { color: '@lt2' }),
	set_connector: operation('set_connector', { id: 'line', connector: { color: '@dk1', stroke_width: 2, arrow: true } }),
	set_picture_crop: operation('set_picture_crop', { id: 'photo', crop: { left: 0.1 } }),
	set_hyperlink: operation('set_hyperlink', { id: 't', link: 'https://example.com' }),
	set_shape_adjustment: operation('set_shape_adjustment', { id: 'box', adjustment: { name: 'adj', value: 10000 } }),
	add_picture: operation('add_picture', { id: 'photo', asset_id: 'photo:meeting', alt: 'A meeting', fit: 'cover' }),
	update_chart: operation('update_chart', { id: 'chart', categories: ['Q1', 'Q2'], series: [{ name: 'Orders', values: [3, 5] }] }),
	remove_elements: operation('remove_elements', { ids: ['old'] }),
	update_notes: operation('update_notes', { notes: 'What to say' }),
	set_table_headers: operation('set_table_headers', { element_id: 'table', policy: 'first_row' }),
	set_accessibility: operation('set_accessibility', { element_id: 'chart', metadata: { description: 'Orders rose from 3 to 5' } }),
	add_part: operation('add_part', { id: 'steps', spec: steps }),
	update_part: operation('update_part', { id: 'steps', spec: steps }),
	add_graph: operation('add_graph', { id: 'map', spec: graph }),
	update_graph: operation('update_graph', { id: 'map', spec: graph }),
	replace_deck: tool('apply_transaction', { operations: [{ op: 'replace', path: '/deck', value: { version: 1, title: 'Synthetic', width: 1280, height: 720, slides: [{ id: 's1', title: 'New', background: '@lt1', notes: '', elements: [] }] } }] }, 'The value is the whole deck.', ['deck_id', 'expected_revision']),
	list_decks: tool('get_deck_summary', {}, undefined, []),
	list_assets: tool('get_deck_summary', {}, undefined, []),
	get_deck: tool('get_document', {}, 'The scene is its field deck; slide_id reads one slide.'),
	get_graph: tool('get_document', { slide_id: 's2', id: 'map' }, 'The graph is spec.data.graph.'),
	get_session_recovery: tool('get_document', { history: true }),
	recover_session: tool('recover_presentation', {}, undefined, ['document_json']),
	verify_recovery: tool('recover_presentation', {}, 'It makes the same checks and opens a deck; close_deck releases it again.', ['document_json']),
	set_capacity_profile: tool('open_pptx', { capacity_profile: 'standard' }, 'Choose the limits when a deck is opened or created; an open deck keeps them. The default is the largest.', ['asset_id']),
	validate_deck: tool('preflight_presentation', { checks: ['layout', 'measurements'] }, 'Every edit and every opening checks the structure by itself.'),
	measure_layout: check('measurements'),
	check_accessibility: check('accessibility'),
	inspect_document: check('personal_data'),
	render_element_preview: picture(),
	compute_chart_presentation: picture('The picture shows trend lines, error bars and axes; the SDK has their numbers (computeChartPresentation).'),
};

const call = ({ tool, given, example }) => {
	const fields = [...given, ...Object.entries(example).map(([name, value]) => `${name}:${JSON.stringify(value)}`)].join(', ');
	return `${tool}(${fields && `{${fields}}`})`;
};

/** What a call of a removed name is told, or nothing for any other name. */
export const answerFor = name => {
	const now = Object.hasOwn(removedTools, name) ? removedTools[name] : undefined;
	return now && `${name} is no longer a tool; nothing was changed. Call ${call(now)}.${now.note ? ` ${now.note}` : ''}${now.only ? ` get_tool_schema(${JSON.stringify({ name: now.tool, only: now.only })}) shows the fields.` : ''}`;
};

/** The table of docs/api.md. */
export const tableForDocs = () => ['| Former tool | Now |', '| --- | --- |', ...Object.entries(removedTools).map(([name, now]) => `| \`${name}\` | \`${call(now)}\`${now.note ? `. ${now.note}` : ''} |`)].join('\n');
