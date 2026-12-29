// What tools/list and get_tool_schema publish of a tool's input schema. The server validates every call with its own whole schema; the
// published one is for reading, and whoever reads it pays for every byte. So a definition stands where it is used unless a reference is
// shorter, and what few calls need shows only its name until it is asked for: mcp.mjs marks it with onRequest.
const MARK = 'x-on-request';
const HELP = 'x-help';
const DEFINITIONS = '#/$defs/';
// The property that tells the variants of a union apart.
const KEYS = ['op', 'type', 'kind', 'rule'];

/**
 * Metadata for a zod schema that is left out until it is asked for. A union then shows the names of its variants and asks for each by its
 * own name; anything else is asked for by one of `names`. The note says what is left out and how to get it. A `brief` union does not even
 * name its variants: they mean nothing without what the note points to.
 */
export const onRequest = (note, names, { brief } = {}) => ({ [MARK]: { note, ...(names ? { names } : {}), ...(brief ? { brief } : {}) } });

/**
 * Metadata for the fields of an object that few calls need. The object leaves them out and names them all in its description; one of
 * `names`, which all of them share, asks for them.
 */
export const seldom = (...names) => ({ [MARK]: { names, field: true } });

/** Metadata for the text about a schema that is given to whoever asks for it with `only` or `complete`, as its description in place of a shorter one. */
export const help = text => ({ [HELP]: text });

const bytes = value => Buffer.byteLength(JSON.stringify(value));
const nameIn = reference => reference.slice(DEFINITIONS.length);

function reader(schema) {
	const definitions = schema.$defs ?? {};
	const target = node => {
		while (typeof node?.$ref === 'string') node = definitions[nameIn(node.$ref)];
		return node;
	};
	const unionOf = node => {
		const word = Array.isArray(node.oneOf) ? 'oneOf' : 'anyOf';
		if (!Array.isArray(node[word]) || node[word].length < 2) return undefined;
		const members = node[word].map(target);
		const key = KEYS.find(name => members.every(member => target(member?.properties?.[name])?.const !== undefined));
		return key && { word, key, variants: node[word].map((node, index) => ({ node, name: target(members[index].properties[key]).const })) };
	};
	/** The names below `start`: of the variants of unions, and of what is left out. `enter` tells whether to look into what is left out. The
	 * union with the variants `around` is passed over: an object that holds others of its kind has their names, but does not show them. */
	const namesBelow = (start, enter = () => true, around = undefined) => {
		const names = new Set();
		const seen = new Set();
		const step = node => {
			if (!node || typeof node !== 'object') return;
			if (Array.isArray(node)) { node.forEach(step); return; }
			const union = unionOf(node);
			if (union && node[union.word] === around) return;
			for (const { name } of union?.variants ?? []) names.add(name);
			for (const name of node[MARK]?.names ?? []) names.add(name);
			if (node[MARK] && !enter(node)) return;
			if (typeof node.$ref === 'string' && !seen.has(node.$ref)) { seen.add(node.$ref); step(definitions[nameIn(node.$ref)]); }
			for (const [name, value] of Object.entries(node)) if (name !== '$defs' && name !== MARK) step(value);
		};
		step(start);
		return names;
	};
	// What a tool takes directly is its subject and stands in its schema at once.
	const subjects = new Set(Object.values(schema.properties ?? {}).flatMap(node => [node, ...(target(node).anyOf ?? [])]).map(target));
	return { definitions, target, unionOf, namesBelow, subjects };
}

/** The names that `only` can ask for. */
export const askableNames = schema => reader(schema).namesBelow(schema);

/**
 * The schema as it is published for `tool`. `only` names variants of unions and what is left out until it is asked for; with `narrow` a union
 * shows just the variants that are named, and those that lead to a name which these do not have. What a union does not show it lists by name, so
 * that no valid call contradicts the published schema. `complete` leaves nothing out. `listed`, the form of the tool list, leaves out the texts of `help`.
 */
export function publishedSchema(schema, { tool, only = [], narrow = false, complete = false, listed = false } = {}) {
	const wanted = new Set(only);
	const { definitions, unionOf, namesBelow, subjects } = reader(schema);
	// A marked union shows the names of its variants, but none of their fields, also where it is the subject.
	const shownAtOnce = namesBelow(schema, node => subjects.has(node) && !unionOf(node));
	// Names that stand only inside something that is left out open it.
	const inside = only.filter(name => !shownAtOnce.has(name));
	const opened = node => complete || subjects.has(node) || node[MARK].names?.some(name => wanted.has(name)) || (inside.length > 0 && [...namesBelow(node)].some(name => inside.includes(name)));
	const made = new Map();
	// The mark of a field stands with its use or in the definition that it refers to.
	const markedField = node => {
		while (node && !node[MARK] && typeof node.$ref === 'string') node = definitions[nameIn(node.$ref)];
		return node?.[MARK]?.field ? node : undefined;
	};
	// An object without the fields that few calls need. It no longer says that it has no others.
	const withoutSeldom = node => {
		const left = Object.entries(node.properties ?? {}).map(([name, value]) => [name, markedField(value)]).filter(([, value]) => value && !opened(value));
		if (!left.length) return node;
		const { additionalProperties: _others, ...around } = node;
		const names = left.map(([name]) => name);
		const more = `Also ${names.join(', ')}; get_tool_schema with only:["${left[0][1][MARK].names[0]}"] shows them.`;
		return { ...around, properties: Object.fromEntries(Object.entries(node.properties).filter(([name]) => !names.includes(name))), description: node.description ? `${node.description} ${more}` : more };
	};
	const change = node => {
		if (Array.isArray(node)) return node.map(change);
		if (!node || typeof node !== 'object') return node;
		const { [MARK]: found, [HELP]: text, ...own } = node;
		if (text && !listed) own.description = text;
		// The format of a UUID says what its pattern says, in a tenth of the bytes.
		if (own.format === 'uuid') delete own.pattern;
		// A field that few calls need is left out by its object, so what stands here was asked for.
		const mark = found?.field ? undefined : found;
		const rest = withoutSeldom(own);
		const union = unionOf(rest);
		if (union && !complete && (mark || narrow)) {
			const { word, key, variants } = union;
			const named = variants.filter(({ name }) => wanted.has(name));
			const below = new Map(variants.map(({ node }) => [node, namesBelow(node, opened, rest[word])]));
			const found = new Set(named.flatMap(({ name, node }) => [name, ...below.get(node)]));
			// A union that is left out opens for its own names, and for those that stand nowhere else.
			const missing = (mark ? inside : only).filter(name => !found.has(name));
			let shown = variants.filter(variant => named.includes(variant) || missing.some(name => below.get(variant.node).has(name)));
			if (!shown.length && !mark) shown = variants;
			if (shown.length < variants.length) {
				const names = variants.filter(variant => !shown.includes(variant)).map(({ name }) => name);
				const others = { type: 'object', properties: { [key]: mark?.brief && !shown.length ? { type: 'string' } : { enum: names } }, required: [key],
					description: mark?.note ?? `Fields left out here; get_tool_schema({name:"${tool}",only:["${names[0]}"]}) shows them.` };
				const { [word]: _variants, ...around } = rest;
				return shown.length ? { ...change(around), [word]: [...shown.map(({ node }) => change(node)), others] } : { ...others, ...change(around) };
			}
		} else if (mark && !union && !opened(node)) {
			return { ...(rest.type ? { type: rest.type } : {}), description: mark.note };
		}
		if (typeof rest.$ref === 'string') define(nameIn(rest.$ref));
		return Object.fromEntries(Object.entries(rest).map(([name, value]) => [name, change(value)]));
	};
	const define = name => {
		if (made.has(name)) return;
		made.set(name, undefined);
		made.set(name, change(definitions[name]));
	};
	const { $defs: _definitions, ...root } = schema;
	return written(change(root), made);
}

/** Writes each definition where it is used, or once under a name where that is shorter. */
function written(root, definitions) {
	const uses = new Map();
	const inside = new Map([...definitions.keys()].map(name => [name, new Set()]));
	const count = (node, own) => {
		if (!node || typeof node !== 'object') return;
		if (typeof node.$ref === 'string') { const name = nameIn(node.$ref); uses.set(name, (uses.get(name) ?? 0) + 1); own?.add(name); }
		for (const value of Object.values(node)) count(value, own);
	};
	count(root);
	for (const [name, definition] of definitions) count(definition, inside.get(name));
	const holdsItself = name => {
		const seen = new Set();
		const open = [...inside.get(name)];
		while (open.length) {
			const next = open.pop();
			if (next === name) return true;
			if (!seen.has(next)) { seen.add(next); open.push(...inside.get(next)); }
		}
		return false;
	};
	const reference = bytes({ $ref: `${DEFINITIONS}s99` });
	const inPlace = new Set([...definitions].filter(([name, definition]) => {
		if (holdsItself(name)) return false;
		if (uses.get(name) === 1) return true;
		const whole = bytes(definition);
		return !inside.get(name).size && uses.get(name) * whole <= uses.get(name) * reference + whole;
	}).map(([name]) => name));
	const named = {};
	const names = new Map();
	const write = node => {
		if (Array.isArray(node)) return node.map(write);
		if (!node || typeof node !== 'object') return node;
		const { $ref: reference, ...rest } = node;
		const around = Object.fromEntries(Object.entries(rest).map(([name, value]) => [name, write(value)]));
		if (typeof reference !== 'string') return around;
		const name = nameIn(reference);
		// A description beside the reference and the one of the definition both stay.
		if (inPlace.has(name) && !Object.keys(rest).some(key => key in definitions.get(name))) return { ...write(definitions.get(name)), ...around };
		if (!names.has(name)) {
			const short = `s${names.size + 1}`;
			names.set(name, short);
			named[short] = undefined;
			named[short] = write(definitions.get(name));
		}
		return { ...around, $ref: DEFINITIONS + names.get(name) };
	};
	const schema = write(root);
	return names.size ? { ...schema, $defs: named } : schema;
}
