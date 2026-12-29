// The names that were MCP tools and are none any more, and the call that does the work of each now. The table answers a client, a skill or a
// script that still has an old name, and docs/api.md prints it. An entry can go two releases after the tool went.

// A call that a former tool is replaced by: the tool, the arguments that only the caller knows, and the others as an example. `only` names what
// get_tool_schema shows of a long schema, and `note` says what an example cannot.
const operation = (op, fields, more = []) => ({ tool: 'apply_operations', given: ['deck_id', 'expected_revision', 'expected_hash'], example: { operations: [{ op, slide_id: 's2', ...fields }, ...more] }, only: [op] });

const tool = (tool, example = {}, note, given = ['deck_id']) => ({ tool, given, example, ...(note ? { note } : {}) });
const check = name => tool('preflight_presentation', { checks: [name] });
const picture = note => tool('preview_presentation', { options: { page_indices: [0] } }, note);
const topic = name => tool('authoring_capabilities', { topic: name }, undefined, []);
// A tool that changed a copy of an object or a diagram: the one that changes it on its slide.
const inPlace = (name, fields) => tool(name, { slide_id: 's2', ...fields }, 'It changes the slide itself, in one Undo.', ['deck_id', 'expected_revision']);

const steps = { version: 1, preset: 'flow/open-steps', title: 'Steps', data: { kind: 'open_steps', steps: [{ label: 'Ask' }, { label: 'Decide' }] } };
const graph = { version: 1, title: 'Request path', nodes: [{ id: 'app', label: 'App', x: 80, y: 200 }, { id: 'store', label: 'Store', x: 480, y: 200 }], edges: [{ id: 'saves', source: 'app', target: 'store', label: 'saves' }] };
const frame = { x: 72, y: 120, width: 500, height: 80 };
const table = { ...operation('add_elements', { elements: [{ type: 'table', id: 'plan', ...frame, rows: [['Step', 'Owner'], ['Draft', 'Design']], font_size: 16 }] }), note: 'Give a new object its content at once; the core fills in the look of tables and charts.' };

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
	add_object: table,
	create_object: table,
	add_diagram: { ...operation('add_part', { id: 'flow', spec: steps }), note: 'It takes 2-5 steps; more make a diagram (diagram/custom of part_catalog).' },
	transform_graph: inPlace('apply_graph', { id: 'map', operations: [{ op: 'put_node', node: { id: 'cache', label: 'Cache', x: 280, y: 360 } }] }),
	set_proofing_language: operation('set_text_style', { ids: ['t'], style: { language: 'ja-JP' } }),
	format_text_element: inPlace('format_text', { id: 't', start: 0, end: 3, style: { bold: true } }),
	replace_element_text: inPlace('replace_text_content', { id: 't', text: 'New words' }),
	set_table_cell_text: inPlace('edit_table', { id: 'table', operations: [{ op: 'set_cell_text', row: 1, column: 1, text: '3' }] }),
	capacity_profiles: topic('limits'),
	design_capabilities: topic('fields'),
	object_catalog: topic('shapes'),
	provider_status: topic('models'),
	segmentation_status: topic('models'),
	sample_report: tool('get_tool_schema', { name: 'compile_report' }, 'The resource aislide://report/example holds a whole report.', []),
	best_practice_profiles: tool('best_practice_guide', {}, undefined, []),
	proposal_guide: tool('propose_presentation', {}, undefined, []),
	recipe_catalog: tool('recommend_recipes', {}, undefined, []),
	component_styles: tool('get_design', { component_profile: 'technical_briefing' }),
	design_tokens: tool('get_design'),
	design_presets: tool('get_design', {}, 'With preset_id it gives that preset complete.', []),
	design_defaults: tool('get_design', { preset_id: 'trust' }, 'With deck_id and detail:"full" it gives the design of a deck, which update_design takes back.', []),
	graph_catalog: tool('part_catalog', { preset_id: 'diagram/custom' }, 'get_tool_schema shows the operations of apply_graph.', []),
	import_proofing_dictionary: tool('proof_text', { language: 'en-US', dictionary: { format: 'wordlist', content: 'slide\nreport' } }, undefined, ['text']),
	set_layout_patterns: tool('layout_patterns', {}, 'It is always there and needs no switch.', []),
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
