// The names that were MCP tools and are none any more, and the call that does the work of each now. The table answers a client, a skill or a
// script that still has an old name, and docs/api.md prints it. An entry can go two releases after the tool went.

// A call that a former tool is replaced by: the tool, the arguments that only the caller knows, and the others as an example. `only` names what
// get_tool_schema shows of a long schema.
const operation = (op, fields, more = []) => ({ tool: 'apply_operations', given: ['deck_id', 'expected_revision', 'expected_hash'], example: { operations: [{ op, slide_id: 's2', ...fields }, ...more] }, only: [op] });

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
};

const example = ({ given, example }) => [...given, ...Object.entries(example).map(([name, value]) => `${name}:${JSON.stringify(value)}`)].join(', ');

/** What a call of a removed name is told, or nothing for any other name. */
export const answerFor = name => {
	const now = Object.hasOwn(removedTools, name) ? removedTools[name] : undefined;
	return now && `${name} is no longer a tool; nothing was changed. Call ${now.tool}({${example(now)}}).${now.only ? ` get_tool_schema(${JSON.stringify({ name: now.tool, only: now.only })}) shows the fields.` : ''}`;
};

/** The table of docs/api.md. */
export const tableForDocs = () => ['| Former tool | Now |', '| --- | --- |', ...Object.entries(removedTools).map(([name, now]) => `| \`${name}\` | \`${now.tool}({${example(now)}})\` |`)].join('\n');
