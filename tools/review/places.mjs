// Where a comment is, for the review page and for what the assistant reads: the element that it is about, and its point.

// What a report draws for an item is called `s2-i3.card`, or `s2-primary.i3.text` in a diagram, and what leads from one step to the next `s2-i3.to.i4`
// (crates/aislide-core/src/report_names.rs and parts/entries.rs). What an element can be of its item, in the order in which another one of them
// takes the comment. Any other name, such as that of a copy, shows no item.
export const ROLES = Object.freeze(['head', 'label', 'value', 'card', 'text', 'detail', 'number', 'icon', 'icon-disc', 'surface', 'separator', 'area', 'rule', 'node', 'disc', 'box', 'pill', 'line']);
const NAME = '[a-z][a-z0-9-]*';
const ITEM = new RegExp(`^(?:primary\\.)?(?:(${NAME}\\.to\\.${NAME})|(${NAME})\\.(${ROLES.join('|')}))$`);
// What a graph draws for a node, an edge or a group, by the ID that its author gives, as `s2-primary.graph-nt-client`.
const ENTITY = /^primary\.graph-([egn])[a-z]?-([^.]+)$/;

// own: the name of an element behind the ID of its slide.
function itemOf(own) {
	const [, kind, entity] = ENTITY.exec(own) ?? [];
	if (kind) return { item: `${kind} ${entity}`, turn: 0 };
	const [, step, item, role] = ITEM.exec(own) ?? [];
	return step || item ? { item: step ?? item, turn: ROLES.indexOf(role) } : null;
}

// A design draws the same words as a text or as a shape.
const alike = (one, other) => one === other || [one, other].every(type => type === 'text' || type === 'shape');
// Whether a slide has a title of its own. On a closing slide `message` is the body then, and else the title, whatever words somebody has given it.
export const isTitled = slide => slide.elements.some(({ id, layer }) => layer === 'slide' && id === `${slide.id}-title`);

// The IDs of the groups that an element stands in and its own, from the outside.
export function elementPath(slide, element) {
	const byId = new Map(slide.elements.filter(item => item.layer === element.layer).map(item => [item.id, item]));
	const path = [];
	for (let item = element; item; item = item.parent_id ? byId.get(item.parent_id) : undefined) path.unshift(item.id);
	return path;
}

// The element that a comment is about on its slide as this is now: the one with the same ID, or else another one of the same item, or else the
// diagram that it stood in. undefined: the comment is on the slide as a whole, or what it was about is gone. An item that is gone has no place
// in its diagram, which shows the other items. IDs are unique within a layer only: the slide and its master may both hold a "logo".
// The other names that start with the ID of the slide are those of places, where a report can show something else later. So the element there has
// to be of the same kind, and a `message` with other words still the same one of title and body (isTitled).
export function targetOf({ element_id: id, element_layer, element_type: type, element_label: label, element_path: path, slide_titled: titled }, slide) {
	if (!id || !slide) return undefined;
	const layer = element_layer ?? 'slide';
	const all = slide.elements.filter(element => element.layer === layer);
	const named = all.find(element => element.id === id);
	const start = `${slide.id}-`;
	const own = name => (layer === 'slide' && name.startsWith(start) ? name.slice(start.length) : '');
	if (named && !own(id)) return named;
	const shown = itemOf(own(id));
	if (shown) {
		const others = named ? [] : all.map(element => ({ element, ...itemOf(own(element.id)) })).filter(({ item }) => item === shown.item).sort((one, other) => one.turn - other.turn);
		return named ?? (others.find(({ element }) => alike(element.type, type)) ?? others[0])?.element;
	}
	const turned = own(id) === 'message' && named?.label !== label && titled !== isTitled(slide);
	if (named && alike(named.type, type) && !turned) return named;
	const diagram = `${start}primary`;
	return id !== diagram && path?.includes(diagram) ? all.find(element => element.id === diagram && element.type === 'group') : undefined;
}

// The point of a comment. A comment on an element holds the frame that the element had when the user clicked on it, and the point goes with
// the element: it has the same place in the frame that the element has now. Any other point, and that of an element which is gone, stays where
// the user clicked.
export function pointNow({ point, element_frame: frame }, element) {
	if (!point || !frame || !element || ['x', 'y', 'width', 'height'].every(side => frame[side] === element[side])) return point ?? null;
	const along = (value, start, length, now, size) => Math.round((now + size * (length > 0 ? Math.min(1, Math.max(0, (value - start) / length)) : 0.5)) * 10) / 10;
	return { x: along(point.x, frame.x, frame.width, element.x, element.width), y: along(point.y, frame.y, frame.height, element.y, element.height) };
}
