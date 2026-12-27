// Where the comments of a review are once the slides of their deck were made anew. A changed report (compile_report with deck_id) names
// every slide and every element by its place: after a slide is put in front, "slide-2" is another slide, and "s2-column-1" another card. An
// undo gives the names back to what had them before, and a redo takes them again. So the place of a comment, its slide and its element,
// belongs to the step of its history at which the deck is.
//
// The place of every comment is kept for each step. An undo and a redo find a comment where it was at that step. Elsewhere its place follows
// from the step before it: over the names that the core tells for the slides which are made anew, or for an undo or a redo over that, and as it
// is after an edit by hand. The contents of two steps, which their hashes tell, may be the same: an edit by hand can give what a report made
// before. So the hashes never say which names there are. A report, however, that gives a content which one gave before finds a comment where it
// was in that content, unless the way that has led there just now counts for more.
import { deflateRawSync, inflateRawSync } from 'node:zlib';

// The steps and the contents of a deck that are kept: the last ones. The undo history of a deck has 30 steps.
const KEPT = 128;

// The names of one rebuild, kept small: a deck of 256 slides has thousands of them. The copy has a memory of its own size: a Buffer would hold
// on to the larger piece of memory that it is a part of.
const pack = successors => new Uint8Array(deflateRawSync(JSON.stringify(successors)));
const unpack = names => lookup(JSON.parse(inflateRawSync(names).toString()));
// The names that the core told by the ID of each slide, { slide_id, elements }. What is gone is left out.
const lookup = successors => new Map(Object.entries(successors).filter(([, next]) => next).map(([id, { slide_id, elements }]) => [id, { slide_id, elements: new Map(Object.entries(elements)) }]));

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
// Whether a place of a comment counts for more than another one that it had in the same content. The way to it must not go over more changed
// reports, for on each of them a slide can turn to another subject a little. It counts for more if it goes over fewer, or if an edit by hand
// lies on the other one: an edit can give an element the words of another one, which the names of the next rebuild go by. A way that finds less
// of the place counts for more only if the other one has such an edit and it has none itself.
function countsMore(place, other) {
	if (found(place) > found(other)) return true;
	return place.reports <= other.reports && (found(place) < found(other) ? other.edited && !place.edited : other.edited || place.reports < other.reports);
}

// The makings of a deck whose content has this hash now.
export function createMakings(hash) {
	// The steps of its history in their order, each with the places of the comments there, by comment ID. byHand: an edit by hand has led to it.
	let present = { hash, places: new Map(), byHand: false };
	const steps = [present];
	// By hash: the places that comments had when a report gave this content or the user put them there, by comment ID, each time the one that
	// counts for most, and how the deck left it last: for which content, over which names.
	const contents = new Map();
	let number = 1;

	// This content, put at the end of those that are kept.
	function contentOf(hash) {
		const content = contents.get(hash) ?? { places: new Map(), left: null };
		contents.delete(hash);
		contents.set(hash, content);
		if (contents.size > KEPT) contents.delete(contents.keys().next().value);
		return content;
	}
	contentOf(hash);

	// Takes the deck to a step. successors: the names that slides and elements have there by those that they have now, or null when every name
	// stays. fresh: a changed report has made the slides anew just now.
	function go(step, successors, fresh) {
		const content = contentOf(step.hash);
		const names = successors && lookup(successors);
		let moved = Boolean(names);
		for (const [id, place] of present.places) {
			const told = names ? { ...renamed(names, place), reports: place.reports + 1 } : place.edited ? place : { ...place, edited: true };
			// Where the comment was at this step, and else where this way takes it. In the same content it may have been found when both lose it.
			const own = step.places.get(id);
			const here = own && found(own) >= found(told) ? own : told;
			const kept = content.places.get(id);
			const stays = !kept || (!fresh ? found(here) >= found(kept) : found(place) === 2 ? countsMore(here, kept) : found(here) > found(kept));
			const now = stays ? here : kept;
			step.places.set(id, now);
			// What an edit by hand leaves an element with says nothing of where a report has what the comment is about.
			if (!step.byHand && (!kept || countsMore(now, kept))) content.places.set(id, now);
			if (now.slide_id !== place.slide_id || now.element_id !== place.element_id) moved = true;
		}
		contents.get(present.hash).left = { hash: step.hash, names: successors && pack(successors) };
		present = step;
		while (steps.length > KEPT) { if (steps.indexOf(present) > KEPT / 2) steps.shift(); else steps.pop(); }
		if (moved) number += 1;
	}
	// A step that nobody has gone before. What was undone cannot be done again after it.
	function add(hash, byHand) {
		const step = { hash, places: new Map(), byHand };
		steps.splice(steps.indexOf(present) + 1, steps.length, step);
		return step;
	}
	// The deck has this content now, after an edit by hand: every name stays.
	function edited(hash) { if (hash !== present.hash) go(add(hash, true), null, false); }

	return {
		// A number that grows whenever names may stand for something else than before.
		get number() { return number; },
		edited,
		// The slides were made anew, which changed the content of the deck from `before` to `after`. successors: for each slide that there was,
		// by its ID, { slide_id, elements }, the names that it and its elements have now, or null when no slide is about the same any more.
		rebuilt(before, after, successors) {
			edited(before);
			if (after !== before) go(add(after, false), successors, true);
		},
		// The deck has this content now, after an undo (back) or a redo. successors: null for one over an edit by hand. For one over slides that
		// were made anew, the names in the form of rebuilt: what they leave out is not found. A step from before the places were kept is new here.
		restored(hash, back, successors) {
			if (hash === present.hash) return;
			const index = steps.indexOf(present) + (back ? 0 : 1);
			let step = steps[back ? index - 1 : index];
			if (step?.hash !== hash) steps.splice(index, 0, step = { hash, places: new Map(), byHand: !back && !successors });
			go(step, successors, false);
		},
		// A comment starts where the user puts it. reports and edited tell of the way from there to another step: how many changed reports lie
		// on it, and whether an edit by hand does.
		put({ id, slide_id, element_id, element_layer, element_path }) {
			const place = { slide_id, element_id, element_layer, element_path, reports: 0, edited: false };
			for (const { places } of [present, contents.get(present.hash)]) places.set(id, place);
		},
		place(id) {
			const { slide_id, element_id, element_path } = present.places.get(id);
			return { slide_id, element_id, element_path };
		},
		drop(id) { for (const { places } of [...steps, ...contents.values()]) places.delete(id); },
		// The names of now for a page that still shows the content `from`: by the ID of each slide, { slide_id, elements }, those of the slide
		// and of its elements. What is gone is left out, as is everything when that content is not kept any more. null: every name stayed.
		names(from) {
			const path = [];
			// A content that the deck came back to is followed from where it was left last.
			for (let hash = from; hash !== present.hash; hash = contents.get(hash).left.hash) {
				if (!contents.has(hash)) return {};
				const { names } = contents.get(hash).left;
				if (names) path.push(unpack(names));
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
