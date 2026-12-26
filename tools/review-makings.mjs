// Where the comments of a review are once the slides of their deck were made anew. A changed report (compile_report with deck_id) names
// every slide and every element by its place: after a slide is put in front, "slide-2" is another slide, and "s2-column-1" another card. An
// undo gives the names back to what had them before, and a redo takes them again. So the place of a comment, its slide and its element,
// belongs to the content that the deck has, which its hash tells.
//
// The place of every comment is kept for each content that the deck had. An undo and a redo find a comment where it was in that content, and
// so does the same report again, unless the way that has led there just now counts for more. In a content that is new to a comment, its place
// follows from the one before: over the names that the core told for the rebuild between the two (successors of update_report), read
// backwards for an undo, and as it is after an edit by hand.
import { deflateRawSync, inflateRawSync } from 'node:zlib';

// The contents of a deck that are kept, and the rebuilds whose names are: the last ones. The undo history of a deck has 30 steps.
const KEPT = 128;

// Puts an entry at the end of a map that keeps the last KEPT ones.
function keep(map, key, value) {
	map.delete(key);
	map.set(key, value);
	if (map.size > KEPT) map.delete(map.keys().next().value);
	return value;
}

// The names of one rebuild, kept small: a deck of 256 slides has thousands of them. The copy has a memory of its own size: a Buffer would hold
// on to the larger piece of memory that it is a part of.
const pack = successors => new Uint8Array(deflateRawSync(JSON.stringify(successors)));
// These names by the ID of each slide, { slide_id, elements }, as the core told them or backwards. What is gone is left out.
function unpack({ told, back }) {
	const names = new Map();
	for (const [slide_id, next] of Object.entries(JSON.parse(inflateRawSync(told).toString()))) {
		if (!next) continue;
		const elements = Object.entries(next.elements);
		if (back) names.set(next.slide_id, { slide_id, elements: new Map(elements.map(([id, now]) => [now, id])) });
		else names.set(slide_id, { slide_id: next.slide_id, elements: new Map(elements) });
	}
	return names;
}

// Where a place is after a renaming. "" stands for what is gone: no slide and no element has it as its ID.
function renamed(names, place) {
	const slide = names.get(place.slide_id);
	// What a layout or the master draws has the name that it has there, on whatever slide.
	const now = id => (!slide ? undefined : (place.element_layer ?? 'slide') === 'slide' ? slide.elements.get(id) : id);
	const element_id = place.element_id === null ? null : now(place.element_id) ?? '';
	return { ...place, slide_id: slide?.slide_id ?? '', element_id, element_path: element_id ? place.element_path.map(now).filter(Boolean) : [] };
}
// How much of a place is there: 2 for all of it, 1 for the slide without the element.
const found = ({ slide_id, element_id }) => (slide_id === '' ? 0 : element_id === '' ? 1 : 2);
// Whether the way by which a changed report finds a comment now counts for more than the one that led to the place kept for it. It must not go
// over more changed reports, for on each of them a slide can turn to another subject a little. It counts for more if it goes over fewer, or if
// an edit by hand lies on the kept one: an edit can give an element the words of another one, which the names of the next rebuild go by. A way
// that finds less of the place counts for more only if the kept one has such an edit and it has none itself.
const countsMore = (told, kept) => told.reports <= kept.reports && (found(told) < found(kept) ? kept.edited && !told.edited : kept.edited || told.reports < kept.reports);

// The makings of a deck whose content has this hash now.
export function createMakings(hash) {
	// By hash: the places of the comments in this content, by comment ID, and how the deck left it last: for which content, over which names.
	const contents = new Map();
	const contentOf = hash => contents.get(hash) ?? { hash, places: new Map(), left: null };
	let present = keep(contents, hash, contentOf(hash));
	// By the hashes of the contents before and after it: the names of a rebuild.
	const rebuilds = new Map();
	let number = 1;

	// Takes the deck to another content. names: those of the rebuild that lies between the two, { told, back }, or null when every name stays.
	// fresh: the deck was made anew just now, and is not back or on in its history.
	function go(hash, names, fresh) {
		const next = contentOf(hash);
		const renaming = names && unpack(names);
		let moved = Boolean(names);
		for (const [id, place] of present.places) {
			const told = renaming ? { ...renamed(renaming, place), reports: place.reports + 1 } : place.edited ? place : { ...place, edited: true };
			const kept = next.places.get(id);
			const outdone = kept && fresh && found(place) === 2 && countsMore(told, kept);
			const now = kept && !outdone && found(kept) >= found(told) ? kept : told;
			next.places.set(id, now);
			if (now.slide_id !== place.slide_id || now.element_id !== place.element_id) moved = true;
		}
		present.left = { hash, names };
		present = keep(contents, hash, next);
		if (moved) number += 1;
	}
	// The names between two contents when one was made anew from the other.
	function between(from, to) {
		for (const [key, back] of [[`${from} ${to}`, false], [`${to} ${from}`, true]]) if (rebuilds.has(key)) return { told: keep(rebuilds, key, rebuilds.get(key)), back };
		return null;
	}
	// The deck has this content now, after an edit by hand, an undo or a redo. remade is asked when no names are known for the two contents. If
	// slides may have been made anew between them, it tells what is there again under its name, in the form of the successors of rebuilt, and
	// nothing else is found then. Otherwise it gives null, and every name stays.
	function at(hash, remade) {
		if (hash === present.hash) return;
		const known = between(present.hash, hash);
		const kept = known ? null : remade?.() ?? null;
		go(hash, known ?? (kept && { told: pack(kept), back: false }), false);
	}

	return {
		// A number that grows whenever names may stand for something else than before.
		get number() { return number; },
		at,
		// The slides were made anew, which changed the content of the deck from `before` to `after`. successors: for each slide that there was,
		// by its ID, { slide_id, elements }, the names that it and its elements have now, or null when no slide is about the same any more.
		rebuilt(before, after, successors) {
			at(before);
			if (after !== before) go(after, { told: keep(rebuilds, `${before} ${after}`, pack(successors)), back: false }, true);
		},
		// A comment starts where the user puts it. reports and edited tell of the way from there to another content: how many changed reports lie
		// on it, and whether an edit by hand does.
		put({ id, slide_id, element_id, element_layer, element_path }) { present.places.set(id, { slide_id, element_id, element_layer, element_path, reports: 0, edited: false }); },
		place(id) {
			const { slide_id, element_id, element_path } = present.places.get(id);
			return { slide_id, element_id, element_path };
		},
		drop(id) { for (const { places } of contents.values()) places.delete(id); },
		// The names of now for a page that still shows the content `from`: by the ID of each slide, { slide_id, elements }, those of the slide
		// and of its elements. What is gone is left out, as is everything when that content is not kept any more. null: every name stayed.
		names(from) {
			const path = [];
			// A content that the deck came back to is followed from where it was left last.
			for (let content = contents.get(from); content !== present; content = contents.get(content.left.hash)) {
				if (!content) return {};
				if (content.left.names) path.push(unpack(content.left.names));
			}
			if (!path.length) return null;
			const now = (slide_id, element_id) => path.reduce((place, names) => renamed(names, place), { slide_id, element_id, element_path: [] });
			return Object.fromEntries([...path[0]].flatMap(([id, { elements }]) => {
				const { slide_id } = now(id, null);
				const kept = [...elements.keys()].map(element => [element, now(id, element).element_id]).filter(([, element]) => element);
				return slide_id ? [[id, { slide_id, elements: Object.fromEntries(kept) }]] : [];
			}));
		},
	};
}
