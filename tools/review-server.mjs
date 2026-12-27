// Review mode (experimental). A page on 127.0.0.1 shows each slide of an open deck as the core renders it, outlines the element under the
// pointer, and keeps the comments the user leaves on the whole deck, a slide, an element or a point for the assistant: list_review_comments
// and wait_for_review hand them over, update_review_comments records what the assistant did, and Finish review on the page tells the
// assistant that the user wants no more changes. Comments live in this process and, with --output-dir, in one JSON file per deck under
// aislide-review/; they never enter the presentation.
//
// A request can carry part presets of part_catalog that the user picked from a gallery of sample pictures, and an answer of the assistant
// can suggest presets for the user to pick. The core draws the samples from the synthetic examples of the catalog, never from the deck.
//
// The first request of a comment can also carry up to three images: pasted, dropped, chosen with the file picker, or read from a path that
// the user wrote in the text. The page decodes each image and scales it down before it uploads it, so that the server keeps only PNG and
// JPEG images that the asset registry of the MCP server takes as they are, and SVG images with a PNG preview. The images live in memory
// with the comments and, with --output-dir, in aislide-review/<deck_id>/ next to the comment file; deleting a comment deletes its images.
//
// Only this machine reaches the page and its data. The server listens on 127.0.0.1 and answers only requests whose Host names that
// address and its port, so that a page elsewhere cannot rebind a name of its own to it. Data goes only to requests that carry the token of
// the review URL, which a page of another origin cannot read, and a request that changes comments must also come from the page (Origin).
import { AsyncLocalStorage } from 'node:async_hooks';
import { createServer } from 'node:http';
import { createHash, randomBytes, randomUUID, timingSafeEqual } from 'node:crypto';
import { constants } from 'node:fs';
import { lstat, mkdir, open as openFile, readFile, readlink, realpath, rename, unlink, writeFile } from 'node:fs/promises';
import { basename, dirname, isAbsolute, join, parse as parsePath, resolve as resolvePath } from 'node:path';
import { isDeepStrictEqual } from 'node:util';
import { createMakings } from './review-makings.mjs';
import { pointNow } from './review/places.mjs';

// response_bytes: the comments that one read of the assistant returns, as JSON. The tool response that carries them stays below the
// smallest capacity profile (4 MiB), even if the text of each had to be escaped twice.
// elements: the frames of one slide. The core takes at most 256 elements, those in groups included, in a slide, a layout and a master
// each (elements_per_slide in crates/aislide-core/src/limits.rs), so every element that it draws on a slide has a frame, and the target
// of a comment is found as long as the slide shows it.
// parts: the part presets that one request carries, and that one answer suggests. reason: the length of the reason for a suggestion.
// attachments: the images that the first request of a comment carries. attachment_bytes: a PNG or JPEG image as the page uploads it, the
// most that the asset registry of the MCP server takes (register_review_attachments); attachment_svg_bytes: an SVG image, whose PNG
// preview, of attachment_bytes at most, comes with it. attachment_dimension: the longest side of an image or a preview in pixels, about
// what a model looks at without scaling it down. attachment_body_bytes: an upload, as base64 in JSON. pending_attachments: the images
// uploaded for comments that are not added or saved yet, the oldest dropped first. attachment_store_bytes: the images of one review in
// memory, pending ones included. file_bytes: a file that the page reads from a path that the user wrote in a request.
export const REVIEW_LIMITS = Object.freeze({ comments: 200, entries: 20, text: 2000, body_bytes: 64 * 1024, image_cache_bytes: 48 * 1048576, wait_seconds: 600, elements: 3 * 256, response_bytes: 1048576,
	parts: 3, reason: 240, part_image_cache_bytes: 24 * 1048576,
	attachments: 3, attachment_bytes: 1048576, attachment_svg_bytes: 256 * 1024, attachment_dimension: 1568, attachment_body_bytes: 2 * 1048576,
	pending_attachments: 12, attachment_store_bytes: 128 * 1048576, attachment_name: 120, file_bytes: 20 * 1048576, path: 1024 });
export const REVIEW_STATUSES = Object.freeze(['open', 'addressed', 'needs_user', 'resolved']);
// Rendered at the canvas size, as preview_presentation does by default. The core renders a few pages per request; a batch that it cannot
// render is split until each page goes alone (see renderPages).
export const REVIEW_PREVIEW = Object.freeze({ layout: 'pages', format: 'png', max_dimension: 1280, max_output_bytes: 2 * 1048576 });
// The sample pictures of part presets: small, PART_BATCH presets to a document (see drawSamples).
export const PART_SAMPLE_PREVIEW = Object.freeze({ layout: 'pages', format: 'png', max_dimension: 640, max_output_bytes: 2 * 1048576 });
const PAGE_BATCH = 4;
const PART_BATCH = 4;
const PART_ID = /^[a-z0-9-]{1,40}\/[a-z0-9-]{1,40}$/;
// A render failure that another try may not repeat: the core stayed busy, or the request was cancelled or ran out of time.
const transient = error => error?.name === 'BusyTimeoutError' || error?.name === 'AbortError' || /cancelled|timed out/i.test(error instanceof Error ? error.message : '');
// The document that renders and frames come from is let go after this long without use; the frames stay.
const SNAPSHOT_IDLE_MS = 30000;
const DECK_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const COMMENT_ID = /^c[1-9][0-9]{0,5}$/;
export const ATTACHMENT_ID = /^a[0-9a-f]{16}$/;
// The images of the requests that a read of the assistant takes first (listing), by attachment ID: the MCP server shows them to the
// assistant with the comments. The key is a symbol, so that the images never enter the JSON of the comments.
export const REVIEW_ATTACHMENTS = Symbol('reviewAttachments');
const ATTACHMENT_EXTENSIONS = new Map([['image/png', '.png'], ['image/jpeg', '.jpg'], ['image/svg+xml', '.svg']]);
// A waiting image that a form of an open page named within this time does not give way to an upload (addAttachment). A page names the
// waiting images of its forms whenever it reads the state, every 1.5 seconds, or every 5 seconds in a hidden tab; a browser may slow the
// timers of a tab that stays hidden to once a minute.
const ATTACHMENT_HOLD_MS = 3 * 60 * 1000;
const TOKEN_HEADER = 'x-aislide-review-token';
const ASSETS = new Map([['page.mjs', 'text/javascript; charset=utf-8'], ['places.mjs', 'text/javascript; charset=utf-8'], ['page.css', 'text/css; charset=utf-8']]);
const SECURITY_HEADERS = {
	'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
	'X-Content-Type-Options': 'nosniff',
	'Referrer-Policy': 'no-referrer',
	'Cross-Origin-Opener-Policy': 'same-origin',
	'Cross-Origin-Resource-Policy': 'same-origin',
	'X-Frame-Options': 'DENY',
	'Cache-Control': 'no-store',
};

// `code`, when given, is a word that the page acts on; the message is for people. `details` go into the answer with them, such as the
// images that a save names and the server no longer holds.
export class ReviewError extends Error {
	constructor(status, message, code, details) {
		super(message);
		this.name = 'ReviewError';
		this.status = status;
		if (code) this.code = code;
		if (details) this.details = details;
	}
}

const PNG_SIGNATURE = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
// The format and the size in pixels of a PNG or JPEG image, as its header gives them; undefined for anything else. A JPEG image gives its
// size in its first frame header (SOF0-SOF15 but DHT, JPG and DAC), after the segments before it.
export function imageInfo(bytes) {
	if (bytes.length >= 24 && bytes.subarray(0, 8).equals(PNG_SIGNATURE) && bytes.toString('latin1', 12, 16) === 'IHDR') {
		return { mime_type: 'image/png', width: bytes.readUInt32BE(16), height: bytes.readUInt32BE(20) };
	}
	if (bytes.length < 4 || bytes[0] !== 0xff || bytes[1] !== 0xd8 || bytes[2] !== 0xff) return undefined;
	let offset = 2;
	while (offset + 4 <= bytes.length) {
		if (bytes[offset] !== 0xff) return undefined;
		const marker = bytes[offset + 1];
		// Fill bytes, and markers without a length.
		if (marker === 0xff) { offset += 1; continue; }
		if (marker === 0x01 || (marker >= 0xd0 && marker <= 0xd8)) { offset += 2; continue; }
		const length = bytes.readUInt16BE(offset + 2);
		if (length < 2) return undefined;
		if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker)) {
			if (offset + 9 > bytes.length) return undefined;
			return { mime_type: 'image/jpeg', height: bytes.readUInt16BE(offset + 5), width: bytes.readUInt16BE(offset + 7) };
		}
		offset += 2 + length;
	}
	return undefined;
}
// The text of an SVG image: UTF-8 whose root element is svg, after an XML declaration, comments, processing instructions or a document
// type without an internal subset. A root with a prefix, as in <s:svg xmlns:s="http://www.w3.org/2000/svg">, is svg when its start tag
// binds the prefix to the SVG namespace, as browsers and the core read it. Entity declarations are refused: they let a small file expand
// without end in what reads it. Each part before the root ends where its end first comes, as a comment does at its first -->, and so does
// each attribute of the root at its closing quote: a part that could run on into the next would let a file of a few comments before
// another root take the matcher time that doubles with each comment, while the server waits.
const SVG_ROOT = /^\s*(?:(?:<\?[^>]*\?>|<!--(?:[^-]|-(?!->))*-->|<!DOCTYPE[^>[]*>)\s*)*<(?:([A-Za-z_][\w.-]*):)?svg(?=[\s>/])/i;
const SVG_NAMESPACE = 'http://www.w3.org/2000/svg';
export function svgText(bytes) {
	let text;
	try { text = new TextDecoder('utf-8', { fatal: true }).decode(bytes); } catch { return undefined; }
	text = text.replace(/^\uFEFF/, '');
	if (/<!ENTITY/i.test(text)) return undefined;
	const root = SVG_ROOT.exec(text);
	if (!root) return undefined;
	const prefix = root[1];
	if (prefix === undefined) return text;
	const start = /^(?:\s+[^\s=/>]+\s*=\s*(?:"[^"]*"|'[^']*'))*/.exec(text.slice(root[0].length))[0];
	const bound = [...start.matchAll(/\s+([^\s=/>]+)\s*=\s*(?:"([^"]*)"|'([^']*)')/g)].some(([, name, double, single]) => name === `xmlns:${prefix}` && (double ?? single) === SVG_NAMESPACE);
	return bound ? text : undefined;
}
// The format of an image file that the page reads from a path, from its content, not its name: PNG, JPEG, GIF, WebP or SVG. The page
// decodes it and converts it to what an upload takes.
export function sniffImage(bytes) {
	if (bytes.length >= 8 && bytes.subarray(0, 8).equals(PNG_SIGNATURE)) return 'image/png';
	if (bytes.length >= 3 && bytes[0] === 0xff && bytes[1] === 0xd8 && bytes[2] === 0xff) return 'image/jpeg';
	if (bytes.length >= 6 && ['GIF87a', 'GIF89a'].includes(bytes.toString('latin1', 0, 6))) return 'image/gif';
	if (bytes.length >= 12 && bytes.toString('latin1', 0, 4) === 'RIFF' && bytes.toString('latin1', 8, 12) === 'WEBP') return 'image/webp';
	return svgText(bytes) === undefined ? undefined : 'image/svg+xml';
}
// The name of an image as the page gives it: the last part of a path, without control characters, of at most attachment_name scalars.
function attachmentName(value, fallback) {
	const name = typeof value === 'string' ? value.replace(/[\u0000-\u001F\u007F-\u009F]/g, '').split(/[\\/]/).at(-1).trim() : '';
	return Array.from(name).slice(0, REVIEW_LIMITS.attachment_name).join('') || fallback;
}
// A path that names a network share or a device, which the page does not read: \\server\share, \\?\..., \\.\... and //server.
const networkPath = path => /^[\\/]{2}/.test(path);
const networkRefusal = () => new ReviewError(403, 'Files on network shares are not read; copy the image to this machine', 'file_unreadable');
// Links that one path goes through at most, as the system follows them.
const PATH_LINKS = 32;
// The place of a file that a full path names, without links, with its entry (lstat). This process follows each link on the way itself,
// once it has read where the link leads: the system, following a link, would connect to a network share before anything could see that
// the link leads there. A drive mapped to a network share is refused too: the system tells where its root leads. On Windows, .. goes by
// the text of a path, before any link, as the system takes it there; elsewhere, it goes to the parent of the folder that the path reached.
async function localFile(path) {
	const windows = process.platform === 'win32';
	const parts = text => text.split(windows ? /[\\/]+/ : /\/+/).filter(part => part && part !== '.');
	const localRoot = async root => {
		if (windows && networkPath(await realpath(root))) throw networkRefusal();
		return root;
	};
	const start = windows ? resolvePath(path) : path;
	let place = await localRoot(parsePath(start).root);
	const rest = parts(start.slice(parsePath(start).root.length));
	for (let links = 0; rest.length;) {
		const name = rest.shift();
		if (name === '..') { place = dirname(place); continue; }
		const next = join(place, name);
		if (!(await lstat(next)).isSymbolicLink()) { place = next; continue; }
		if (++links > PATH_LINKS) throw new ReviewError(400, 'The path goes through too many links', 'file_unreadable');
		const target = await readlink(next);
		if (networkPath(target)) throw networkRefusal();
		if (windows) {
			// A link written from the drive, or from the folder of the link.
			const resolved = resolvePath(place, target);
			if (networkPath(resolved)) throw networkRefusal();
			place = await localRoot(parsePath(resolved).root);
			rest.unshift(...parts(resolved.slice(parsePath(resolved).root.length)));
		} else {
			if (target.startsWith('/')) place = '/';
			rest.unshift(...parts(target));
		}
	}
	return { path: place, entry: await lstat(place, { bigint: true }) };
}

// One to `limit` (REVIEW_LIMITS.text) Unicode scalars, without control characters other than line breaks and tabs.
export function reviewText(value, what = 'Comment text', limit = REVIEW_LIMITS.text) {
	if (typeof value !== 'string') throw new ReviewError(400, `${what} is required`);
	const text = value.replace(/\r\n?/g, '\n').replace(/[\u0000-\u0008\u000B-\u001F\u007F-\u009F]/g, '').trim();
	const length = Array.from(text).length;
	if (!length) throw new ReviewError(400, `${what} is empty`);
	if (length > limit) throw new ReviewError(400, `${what} exceeds ${limit} characters`);
	return text;
}

function clipped(value, limit) {
	const scalars = Array.from(String(value ?? '').replace(/\s+/g, ' ').trim());
	return scalars.length > limit ? `${scalars.slice(0, limit - 1).join('')}…` : scalars.join('');
}

const slideNumberRun = run => run?.field?.kind === 'slidenum';
const hasSlideNumber = element => (element.type === 'text' || element.type === 'shape')
	&& (element.format?.paragraphs ?? []).some(paragraph => (paragraph?.runs ?? []).some(slideNumberRun));

// The text of a text or a shape as the core draws it on the slide at `number`, its 1-based position in the deck: a slide number field
// shows that number in place of its cached text (fields::display_element and rich_text::plain_text in crates/aislide-core). Without
// a number, the text as the document holds it.
function drawnText(element, number) {
	if (number === undefined || !hasSlideNumber(element)) return element.text;
	return element.format.paragraphs.map(paragraph => (paragraph?.runs ?? []).map(run => (slideNumberRun(run) ? String(number) : run?.text ?? '')).join('')).join('\n');
}

// What the page names an element by, and what a comment keeps of it: the start of the text that the core draws, the first row of a
// table, the alternative text of a picture, or a title.
function elementLabel(element, number) {
	if (element.type === 'text' || element.type === 'shape') return clipped(drawnText(element, number), 60);
	if (element.type === 'table') return clipped((element.rows?.[0] ?? []).join(' / '), 60);
	if (element.type === 'picture') return clipped(element.alt, 60);
	return typeof element.title === 'string' ? clipped(element.title, 60) : '';
}

const round = value => Math.round(value * 100) / 100;

// The elements of one layer in drawing order with frames in canvas pixels. The layer is 'slide', or 'layout:<id>' or 'master:<id>' for
// what a slide shows of its layout and master. A group draws its children in its own view, scaled to its frame and mirrored with it when
// it is flipped, as the core renders them; frames are not rotated. Hidden elements are left out, and so are the placeholders of a layout
// or a master, which the core does not draw on a slide. `number`, the 1-based position of the slide in the deck, is the page number that
// labels show for a slide number field, as the core draws it.
export function slideElements(elements, limit = REVIEW_LIMITS.elements, layer = 'slide', number = undefined) {
	const flat = [];
	let truncated = false;
	const visit = (list, parent_id, origin, depth) => {
		for (const element of list ?? []) {
			if (element?.visual?.hidden) continue;
			if (layer !== 'slide' && depth === 0 && element.type === 'text' && element.format?.placeholder != null) continue;
			if (flat.length >= limit) { truncated = true; return; }
			// origin maps the coordinates of the list to canvas pixels; a negative scale mirrors them.
			const left = origin.x + element.x * origin.sx;
			const right = origin.x + (element.x + element.width) * origin.sx;
			const top = origin.y + element.y * origin.sy;
			const bottom = origin.y + (element.y + element.height) * origin.sy;
			flat.push({ id: element.id, layer, type: element.type, parent_id, depth, x: round(Math.min(left, right)), y: round(Math.min(top, bottom)),
				width: round(Math.abs(right - left)), height: round(Math.abs(bottom - top)), label: elementLabel(element, number) });
			if (element.type === 'group' && element.view_width > 0 && element.view_height > 0) {
				// The core scales the view of a group to its frame, then flips it about the centre of the frame.
				const flipH = element.visual?.flip_h === true;
				const flipV = element.visual?.flip_v === true;
				const sx = origin.sx * element.width / element.view_width;
				const sy = origin.sy * element.height / element.view_height;
				visit(element.children, element.id, {
					x: origin.x + (element.x + (flipH ? element.width : 0)) * origin.sx, sx: flipH ? -sx : sx,
					y: origin.y + (element.y + (flipV ? element.height : 0)) * origin.sy, sy: flipV ? -sy : sy,
				}, depth + 1);
			}
		}
	};
	visit(elements, null, { x: 0, y: 0, sx: 1, sy: 1 }, 0);
	return { elements: flat, truncated };
}

// The layout and the master under a slide.
function slideDesign(deck, slide) {
	const design = deck.design;
	const layout = design ? (slide.layout_id != null ? design.layouts.find(item => item.id === slide.layout_id) : undefined) ?? design.layouts[0] : undefined;
	const master = layout ? design.masters.find(item => item.id === layout.master_id) : undefined;
	return { layout, master };
}

// The layers that the core paints on a slide, in order: the master unless the slide or its layout hides its graphics, the layout unless the
// slide hides the background graphics, then the slide itself (slide_layers in crates/aislide-core/src/render.rs).
export function slideLayers(deck, slide) {
	const { layout, master } = slideDesign(deck, slide);
	return [
		...(master && !slide.hide_master_graphics && !layout.hide_master_graphics ? [{ layer: `master:${master.id}`, elements: master.elements }] : []),
		...(layout && !slide.hide_master_graphics ? [{ layer: `layout:${layout.id}`, elements: layout.elements }] : []),
		{ layer: 'slide', elements: slide.elements },
	];
}

// The name of a picture in a report, which stands there in place of its data while a slide shows it: the hash of its bytes (report_pictures.rs).
const MEDIA_REFERENCE = 'aislide-media:sha256:';
const pictureName = base64 => (base64.startsWith(MEDIA_REFERENCE) ? base64 : `${MEDIA_REFERENCE}${createHash('sha256').update(base64, 'base64').digest('hex')}`);

// The slides of `before` that show the same in `after` under the same ID, in the form in which update_report names successors: with all their
// elements, also those in groups. null when these are all of them.
function sameSlides(before, after) {
	const now = new Map(after.map(slide => [slide.id, slide.elements]));
	const same = before.filter(({ id, elements }) => isDeepStrictEqual(elements, now.get(id)));
	const ids = elements => elements.flatMap(({ id, children }) => [[id, id], ...ids(children ?? [])]);
	return same.length === before.length ? null : Object.fromEntries(same.map(({ id, elements }) => [id, { slide_id: id, elements: Object.fromEntries(ids(elements)) }]));
}

// Every element that a slide shows, in drawing order. The limit takes the slide's own elements first, then those of the layout and the
// master. `number` is the position of the slide in the deck, as in slideElements.
export function slideGeometry(deck, slide, limit = REVIEW_LIMITS.elements, number = undefined) {
	let room = limit;
	let truncated = false;
	const layers = slideLayers(deck, slide).reverse().map(({ layer, elements }) => {
		const part = slideElements(elements, room, layer, number);
		room -= part.elements.length;
		truncated ||= part.truncated;
		return part.elements;
	});
	return { elements: layers.reverse().flat(), truncated };
}

// Whether a slide shows its page number. In place of the cached text of a slide number field, the core draws the position of the slide
// in the deck (fields::display_element), in a text or a shape that it draws on the slide from the slide, its layout or its master,
// within groups too; hidden elements and the placeholders of a layout or a master are not drawn.
function showsPageNumber(deck, slide) {
	const shows = (list, layer, depth) => (list ?? []).some(element => {
		if (!element || element.visual?.hidden) return false;
		if (layer !== 'slide' && depth === 0 && element.type === 'text' && element.format?.placeholder != null) return false;
		return element.type === 'group' ? shows(element.children, layer, depth + 1) : hasSlideNumber(element);
	});
	return slideLayers(deck, slide).some(({ layer, elements }) => shows(elements, layer, 0));
}

// The fields of a slide that the core draws its image from (render_with_effect_policy and slide_layers in
// crates/aislide-core/src/render.rs, rendered_background and slide_theme in crates/aislide-core/src/design.rs): its elements, its
// background and whether it takes that of its layout or master instead, its layout, and whether it hides the graphics of both. Its
// ID, title, notes, review data and native source are not drawn.
export const DRAWN_SLIDE_FIELDS = Object.freeze(['elements', 'background', 'inherit_background', 'layout_id', 'hide_master_graphics']);

// What the image of each slide shows, as a short hash of what the core draws it from (render_with_effect_policy in
// crates/aislide-core/src/render.rs): the slide size, the theme, the embedded fonts that it draws text with (those whose license is
// acknowledged, fonts::document_system), the master and the layout under the slide, the fields of the slide that are drawn, and the page
// number when the slide shows one. An edit of what is not drawn, such as the notes or the title of the slide, leaves it as it was, and so
// does an edit of another slide, unless the slide shows its page number and the edit changes its place in the deck, as adding or removing
// a slide before it does. A comment is added only to a slide whose fingerprint is still the one that the page showed when the user chose
// the comment's target (createComment). Each master and layout is hashed once.
export function slideFingerprints(deck) {
	const hash = value => createHash('sha256').update(JSON.stringify(value) ?? 'null').digest('base64url').slice(0, 22);
	const parts = new Map();
	const part = item => {
		if (!item) return null;
		if (!parts.has(item)) parts.set(item, hash(item));
		return parts.get(item);
	};
	const fonts = (deck.embedded_fonts ?? []).filter(font => font?.license_acknowledged === true);
	const shared = hash([deck.width, deck.height, deck.design?.theme ?? null, fonts]);
	return deck.slides.map((slide, index) => {
		const { layout, master } = slideDesign(deck, slide);
		const drawn = DRAWN_SLIDE_FIELDS.map(field => slide[field] ?? null);
		return hash([shared, part(master), part(layout), drawn, showsPageNumber(deck, slide) ? index + 1 : null]);
	});
}

// The key of the image of a slide: what the core draws it with and what it shows. REVIEW_PREVIEW is the whole of the options, and the
// fingerprint covers everything of the document that the core draws the page from (slideFingerprints), so a slide that a change of
// the deck leaves as it was keeps its image: only the slides that an edit touches are drawn again.
const PREVIEW_KEY = createHash('sha256').update(JSON.stringify(REVIEW_PREVIEW)).digest('base64url').slice(0, 12);
const imageKey = fingerprint => `${PREVIEW_KEY}|${fingerprint}`;

function deckLayout(document) {
	const { deck } = document;
	const fingerprints = slideFingerprints(deck);
	return {
		revision: document.revision, hash: document.hash, title: deck.title, width: deck.width, height: deck.height,
		slides: deck.slides.map((slide, index) => ({ index, id: slide.id, title: slide.title, fingerprint: fingerprints[index], ...slideGeometry(deck, slide, REVIEW_LIMITS.elements, index + 1) })),
	};
}

// IDs are unique within a layer only: the slide and its master may both hold a "logo".
const elementIn = (slide, id, layer) => slide.elements.find(item => item.id === id && item.layer === layer);

function elementPath(slide, element) {
	const byId = new Map(slide.elements.filter(item => item.layer === element.layer).map(item => [item.id, item]));
	const path = [];
	for (let item = element; item; item = item.parent_id ? byId.get(item.parent_id) : undefined) path.unshift(item.id);
	return path;
}

function only(body, allowed) {
	if (!body || typeof body !== 'object' || Array.isArray(body)) throw new ReviewError(400, 'Expected a JSON object');
	const unknown = Object.keys(body).filter(key => !allowed.includes(key));
	if (unknown.length) throw new ReviewError(400, `Unknown field: ${unknown.join(', ')}`);
	return body;
}

function counts(comments) {
	const result = Object.fromEntries(REVIEW_STATUSES.map(status => [status, 0]));
	for (const comment of comments) result[comment.status] += 1;
	return { ...result, total: comments.length };
}

async function writeReviewFile(directory, name, value) {
	await mkdir(directory, { recursive: true });
	const folder = await lstat(directory);
	if (!folder.isDirectory() || folder.isSymbolicLink()) throw new Error('aislide-review in the output folder is not a plain folder');
	const target = join(directory, name);
	const temporary = join(directory, `.${name}.${randomUUID()}.tmp`);
	try {
		await writeFile(temporary, `${JSON.stringify(value, null, 2)}\n`, { flag: 'wx', mode: 0o600 });
		// Windows refuses to replace a file that another program has open for a moment; the write is retried a few times.
		for (let attempt = 0; ; attempt += 1) {
			try { await rename(temporary, target); break; }
			catch (error) {
				if (attempt >= 4 || !['EPERM', 'EACCES', 'EBUSY'].includes(error?.code)) throw error;
				await new Promise(resolve => setTimeout(resolve, 40 * (attempt + 1)));
			}
		}
	} catch (error) {
		await unlink(temporary).catch(() => {});
		throw error;
	}
}

// deck(deck_id) returns { summary(), document() } for an open deck and undefined otherwise. summary() is cheap; document() may answer with
// the document of the session itself, which this service reads and never changes.
// render(document, page_indices, signal) renders pages with REVIEW_PREVIEW through the core; the signal aborts the render when the service
// closes, and when the deck no longer shows the revision that it draws. close() ends the service with the MCP connection: the page server
// stops and the renders under way end, so that nothing of the review keeps the process running after its client has gone.
// parts, when given, offers the presets of part_catalog: parts.catalog(signal) reads the catalog, and parts.render(presets, signal) draws
// one page per preset from its synthetic example with PART_SAMPLE_PREVIEW. Without it, a request carries no presets.
// clock: the time in milliseconds that the holds of waiting images go by (ATTACHMENT_HOLD_MS), which a test may set; a monotonic clock
// by default, so that a change of the system clock does not end a hold early or prolong it.
export function createReviewService({ outputDirectory, deck, render, parts, assetDirectory = new URL('./review/', import.meta.url), clock = () => performance.now() }) {
	const token = randomBytes(24).toString('base64url');
	const tokenBytes = Buffer.from(token);
	const reviews = new Map();
	// Where the comments of each deck are in each content that it had (review-makings.mjs), kept from the first rebuild of its slides or from the
	// beginning of its review on, whichever comes first: an undo can go back behind the beginning of the review.
	const histories = new Map();
	const assetCache = new Map();
	// The catalog as read from the core (a promise), the presets by ID once it is read, and the sample pictures drawn so far.
	let catalog;
	let presets;
	const partImages = new Map();
	let partImageBytes = 0;
	const partFailures = new Map();
	const partDraws = new Map();
	let partQueue = Promise.resolve();
	const folder = outputDirectory ? join(outputDirectory, 'aislide-review') : undefined;
	const stopping = new AbortController();
	// The page server runs in the async context in which the service was made. Started from the call that opens the first review, it would
	// otherwise run every request of the page in the context of that call, long after it ended: the MCP server would count the renders of
	// the page as requests of that call (requestCore in tools/mcp.mjs).
	const outside = AsyncLocalStorage.snapshot();
	let listening;
	let port;
	let server;

	const openDeck = deck_id => {
		const value = deck(deck_id);
		if (!value) throw new ReviewError(404, 'This deck is not open; ask the assistant for a new review URL');
		return value;
	};
	const reviewOf = deck_id => {
		const review = reviews.get(deck_id);
		if (!review) throw new ReviewError(404, 'No review is open for this deck; call open_review first');
		settle(deck_id);
		return review;
	};
	// Puts each comment where what it is about is now, once the slides of the deck were made anew, or an undo or a redo went over that. What is
	// gone is "" (review-makings.mjs), which no slide and no element has as its ID, and an undo brings it back. The list has a new version then,
	// also without any comment, for the page takes the list and the slides of one making only. remade: see at() there.
	function settle(deck_id, remade) {
		const makings = histories.get(deck_id);
		const summary = makings && deck(deck_id)?.summary();
		if (!summary) return;
		makings.at(summary.hash, remade);
		const review = reviews.get(deck_id);
		if (!review || review.making === makings.number) return;
		for (const comment of review.comments) if (comment.slide_id !== null) Object.assign(comment, makings.place(comment.id));
		review.making = makings.number;
		changed(review);
	}

	function persist(review) {
		if (!folder) return;
		review.dirty = true;
		if (review.saving) return;
		review.saving = (async () => {
			try {
				while (review.dirty) {
					review.dirty = false;
					// finished records the last Finish review until a new request takes it back; the deck may have changed since.
					const finished = review.finished ? { at: review.finished.at, revision: review.finished.revision } : null;
					const value = { format: 'aislide.review', version: 1, deck_id: review.deck_id, title: review.title, updated_at: new Date().toISOString(),
						note: 'Comments left on the AISlide review page and the assistant\'s replies. They are not part of the presentation.', finished, comments: review.comments };
					try {
						await writeReviewFile(folder, `${review.deck_id}.json`, value);
						review.save_error = null;
					} catch (error) {
						review.save_error = error instanceof Error ? error.message : 'The comment file could not be written';
					}
				}
			} finally { review.saving = null; }
		})();
	}
	// A change of the comments is written to the comment file, and tries again the image files that earlier runs could not write or remove.
	function changed(review) {
		review.version += 1;
		persist(review);
		syncImageFiles(review);
	}

	function touch(review, snapshot) {
		clearTimeout(snapshot.idle);
		snapshot.idle = setTimeout(() => { if (!review.renders.size && review.snapshot === snapshot) snapshot.document = null; }, SNAPSHOT_IDLE_MS);
		snapshot.idle.unref?.();
	}
	// A snapshot is stale once the deck no longer shows its revision: the assistant has changed the deck or closed it. Its renders are then
	// cancelled. Each holds a place in a core lane that the assistant's edits and previews need too, for an image that nobody will see.
	function stale(review, snapshot) {
		if (snapshot.cancel.signal.aborted) return true;
		const summary = deck(review.deck_id)?.summary();
		if (summary && `${summary.revision}:${summary.hash}` === snapshot.key) return false;
		snapshot.cancel.abort();
		return true;
	}
	// The frames and the renders of one revision come from one document. A new revision cancels the renders of the old one and drops the
	// images of the slides that it no longer shows as they were; the image of a slide that is still the same stays (imageKey). An image
	// that the core drew smaller than asked is of its revision alone: the core reduces a whole batch when its images do not fit the
	// output limit, so the size of such an image comes from the slides drawn with it, not from its own.
	function snapshotOf(review, open, summary) {
		const key = `${summary.revision}:${summary.hash}`;
		let snapshot = review.snapshot;
		if (snapshot?.key !== key || snapshot.cancel.signal.aborted) {
			if (snapshot) {
				clearTimeout(snapshot.idle);
				snapshot.cancel.abort();
			}
			const document = open.document();
			const cancel = new AbortController();
			snapshot = review.snapshot = { key, document, layout: deckLayout(document), cancel, signal: AbortSignal.any([stopping.signal, cancel.signal]) };
			review.title = snapshot.layout.title;
			const shown = new Set(snapshot.layout.slides.map(slide => imageKey(slide.fingerprint)));
			for (const [cacheKey, image] of review.images) {
				if (shown.has(cacheKey) && (image.revision === undefined || image.revision === key)) continue;
				review.images.delete(cacheKey);
				review.image_bytes -= image.bytes.length;
			}
		} else if (!snapshot.document) {
			snapshot.document = open.document();
		}
		touch(review, snapshot);
		return snapshot;
	}
	function keepImage(review, key, image) {
		const previous = review.images.get(key);
		if (previous) review.image_bytes -= previous.bytes.length;
		review.images.set(key, image);
		review.image_bytes += image.bytes.length;
		for (const [cacheKey, cached] of review.images) {
			if (review.image_bytes <= REVIEW_LIMITS.image_cache_bytes || cacheKey === key) break;
			review.images.delete(cacheKey);
			review.image_bytes -= cached.bytes.length;
		}
	}
	// Keeps the images of the pages and returns the pages that the core could not draw, each with its error. The core refuses a whole batch
	// when its images do not fit the output limit or when one of its pages cannot be drawn (a chart whose labels do not fit), so a batch
	// that fails is split until each page goes alone: a page that cannot be drawn leaves the others visible. A failure that another try
	// may not repeat ends the rendering instead (a busy core, a cancelled request, a request out of time): the page asks again later.
	// Nothing more is drawn for a stale snapshot: its render under way is cancelled, and no part of its batch is tried again.
	async function renderPages(review, snapshot, document, pages, failures = new Map()) {
		if (stale(review, snapshot)) return failures;
		let result;
		try { result = await render(document, pages, snapshot.signal); }
		catch (error) {
			if (stale(review, snapshot)) return failures;
			if (transient(error)) throw error;
			if (pages.length === 1) {
				failures.set(pages[0], error);
				return failures;
			}
			const half = Math.ceil(pages.length / 2);
			await renderPages(review, snapshot, document, pages.slice(0, half), failures);
			await renderPages(review, snapshot, document, pages.slice(half), failures);
			return failures;
		}
		if (stale(review, snapshot)) return failures;
		const reduced = result.actual_max_dimension < result.requested_max_dimension;
		for (const page of result.pages) {
			const image = result.images[page.image_index];
			const key = imageKey(snapshot.layout.slides[page.page_index].fingerprint);
			// A reduced image does not take the place of one in the size asked for, which another slide that shows the same has left.
			if (reduced && review.images.has(key) && review.images.get(key).revision === undefined) continue;
			keepImage(review, key, { bytes: Buffer.from(image.base64, 'base64'), mime_type: image.mime_type,
				width: image.width, height: image.height, ...(reduced ? { revision: snapshot.key } : {}) });
		}
		return failures;
	}
	async function pageImage(deck_id, index, hash) {
		const review = reviewOf(deck_id);
		const open = openDeck(deck_id);
		const summary = open.summary();
		if (hash !== summary.hash) throw new ReviewError(409, 'The deck has changed; reload its state');
		if (!Number.isSafeInteger(index) || index < 0 || index >= summary.slide_count) throw new ReviewError(404, 'No such slide');
		const snapshot = snapshotOf(review, open, summary);
		const key = imageKey(snapshot.layout.slides[index].fingerprint);
		const kept = review.images.get(key);
		if (kept) {
			// An image in use is the last to make room for a new one (keepImage drops from the front).
			review.images.delete(key);
			review.images.set(key, kept);
		} else {
			const start = index - index % PAGE_BATCH;
			const batch = `${snapshot.key}|${start}`;
			let rendering = review.renders.get(batch);
			if (!rendering) {
				// The pages of the batch that have no image yet: a slide that an earlier revision drew as it is now is not drawn again, and a
				// page that could not be drawn is tried again without the others.
				const pages = Array.from({ length: Math.min(PAGE_BATCH, summary.slide_count - start) }, (_unused, offset) => start + offset)
					.filter(page => page === index || !review.images.has(imageKey(snapshot.layout.slides[page].fingerprint)));
				rendering = renderPages(review, snapshot, snapshot.document, pages).finally(() => { review.renders.delete(batch); touch(review, snapshot); });
				review.renders.set(batch, rendering);
			}
			// A page of a stale snapshot has no image: the page reloads the state of the deck.
			const failure = (await rendering).get(index);
			if (failure && !stale(review, snapshot)) throw failure;
		}
		const image = review.images.get(key);
		if (!image) throw new ReviewError(409, 'The deck has changed; reload its state');
		return image;
	}

	// The presets of part_catalog by ID, read from the core once. A read that fails is tried again at the next use.
	function partCatalog() {
		if (!parts) return Promise.reject(new ReviewError(404, 'Part presets are not offered on this server', 'parts_unavailable'));
		if (!catalog) {
			const reading = parts.catalog(stopping.signal).then(value => {
				presets = new Map((value?.presets ?? []).map(preset => [preset.id, preset]));
				return presets;
			});
			catalog = reading;
			reading.catch(() => { if (catalog === reading) catalog = undefined; });
		}
		return catalog;
	}
	// What the page lists of each preset, in the order of the catalog: no example, no schema. A deprecated preset is not offered anew, but its
	// ID stays valid in a request.
	async function partList() {
		const known = await partCatalog();
		return {
			note: 'The sample pictures draw the synthetic examples of the catalog; they show the form of each part, not facts.',
			max_per_request: REVIEW_LIMITS.parts,
			presets: [...known.values()].filter(({ deprecated }) => !deprecated).map(({ id, name, category, category_name, family, use_when, avoid_when }) => ({ id, name, category, category_name, family, use_when, avoid_when })),
		};
	}
	// The presets that a request of the user carries: IDs of part_catalog, at most REVIEW_LIMITS.parts, each once. Undefined when the request
	// names none. The catalog has been read before (see api).
	function chosenParts(value) {
		if (value === undefined || value === null) return undefined;
		if (!Array.isArray(value) || value.length > REVIEW_LIMITS.parts) throw new ReviewError(400, `parts lists at most ${REVIEW_LIMITS.parts} part presets`);
		const ids = [];
		for (const id of value) {
			if (typeof id !== 'string' || !presets?.has(id)) throw new ReviewError(400, `Unknown part preset: ${clipped(id, 80)}`);
			if (!ids.includes(id)) ids.push(id);
		}
		return ids;
	}
	// The presets that an answer of the assistant suggests: 1 to REVIEW_LIMITS.parts of part_catalog, each once, each with the reason that it
	// fits. The catalog has been read before (see update).
	function suggestedParts(value) {
		if (!Array.isArray(value) || !value.length || value.length > REVIEW_LIMITS.parts) throw new ReviewError(400, `suggestions lists 1 to ${REVIEW_LIMITS.parts} part presets`);
		const seen = new Set();
		return value.map(item => {
			const { preset_id, reason } = only(item, ['preset_id', 'reason']);
			if (typeof preset_id !== 'string' || !presets?.has(preset_id)) throw new ReviewError(400, `Unknown part preset: ${clipped(preset_id, 80)}`);
			if (seen.has(preset_id)) throw new ReviewError(400, `Part preset ${preset_id} is suggested twice`);
			seen.add(preset_id);
			return { preset_id, reason: reviewText(reason, 'reason', REVIEW_LIMITS.reason) };
		});
	}
	// A preset as the assistant reads it in a thread: its ID and the names that the catalog gives it.
	const partSummary = id => {
		const preset = presets?.get(id);
		return { preset_id: id, name: preset?.name ?? null, category: preset?.category ?? null, category_name: preset?.category_name ?? null };
	};
	function keepPartImage(id, image) {
		const previous = partImages.get(id);
		if (previous) partImageBytes -= previous.bytes.length;
		partImages.set(id, image);
		partImageBytes += image.bytes.length;
		for (const [key, cached] of partImages) {
			if (partImageBytes <= REVIEW_LIMITS.part_image_cache_bytes || key === id) break;
			partImages.delete(key);
			partImageBytes -= cached.bytes.length;
		}
	}
	// Draws the samples of the presets, PART_BATCH to a document. The core refuses a whole document when one of its parts cannot be drawn, so a
	// batch that fails is split until each preset goes alone: a preset that cannot be drawn is recorded, and the others stay. A failure that
	// another try may not repeat (a busy core, a cancelled request) ends the drawing: the page asks again later.
	async function drawSamples(group) {
		for (let start = 0; start < group.length; start += PART_BATCH) await drawBatch(group.slice(start, start + PART_BATCH));
	}
	async function drawBatch(batch) {
		let result;
		try { result = await parts.render(batch, stopping.signal); }
		catch (error) {
			if (transient(error) || stopping.signal.aborted) throw error;
			if (batch.length === 1) { partFailures.set(batch[0].id, error); return; }
			const half = Math.ceil(batch.length / 2);
			await drawBatch(batch.slice(0, half));
			await drawBatch(batch.slice(half));
			return;
		}
		for (const page of result.pages ?? []) {
			const image = result.images?.[page.image_index];
			const preset = batch[page.page_index];
			if (preset && image) keepPartImage(preset.id, { bytes: Buffer.from(image.base64, 'base64'), mime_type: image.mime_type, width: image.width, height: image.height });
		}
	}
	// The sample picture of a preset. The presets of its category are drawn together, one category at a time: the gallery shows a category at
	// a time, and the core lanes stay free for the edits of the assistant, which wait for one batch at most.
	async function partImage(id) {
		const known = await partCatalog();
		const preset = known.get(id);
		if (!preset) throw new ReviewError(404, 'Unknown part preset');
		if (!partImages.has(id) && !partFailures.has(id)) {
			let drawing = partDraws.get(preset.category);
			if (!drawing) {
				drawing = partQueue.then(() => drawSamples([...known.values()].filter(item => item.category === preset.category && !partImages.has(item.id) && !partFailures.has(item.id))))
					.finally(() => partDraws.delete(preset.category));
				partQueue = drawing.catch(() => {});
				partDraws.set(preset.category, drawing);
			}
			// The drawing of the category ends at the first batch that fails, such as one that ran out of time: a picture that an earlier batch
			// drew is served all the same.
			try { await drawing; }
			catch (error) { if (!partImages.has(id)) throw error; }
		}
		if (partFailures.has(id)) throw partFailures.get(id);
		const image = partImages.get(id);
		// Drawn, then dropped for the pictures drawn after it: the next request draws it again.
		if (!image) throw new ReviewError(503, 'The sample is not ready; ask again');
		return image;
	}

	// Images. The page uploads each image as soon as the user attaches it, and the server keeps it as pending until a comment that names it
	// is added or saved: it then belongs to that comment (comment_id), and with --output-dir its file is written. A record holds the image
	// as uploaded: a PNG or JPEG image, or an SVG image with its PNG preview, which the page and the assistant see in its place.
	const attachmentSize = record => record.bytes.length + (record.preview?.bytes.length ?? 0);
	// The files of an image, each [name, bytes]: the image as uploaded, and the PNG preview of an SVG image.
	const attachmentFiles = record => [[`${record.id}${ATTACHMENT_EXTENSIONS.get(record.mime_type)}`, record.bytes], ...(record.preview ? [[`${record.id}.preview.png`, record.preview.bytes]] : [])];
	// What a request holds of an image, and what the page and the comment file show of it.
	const attachmentSummary = record => ({ id: record.id, name: record.name, mime_type: record.mime_type, width: record.width, height: record.height, byte_length: record.bytes.length });
	const attachmentsOf = (review, comment) => [...review.attachments.values()].filter(record => record.comment_id === comment.id);
	// The image files of a review follow its images in aislide-review/<deck_id>/: the files of an image that a comment holds are written, and
	// those of an image deleted since are removed. What is to be done waits in unwritten (the records) and unremoved (the names of the files,
	// by attachment ID) until a run does it; runs go one after another. A file that a run cannot write or remove waits for the next run, which
	// the next change of the comments or of their images starts, and image_error holds the failure until no file is left waiting.
	function syncImageFiles(review) {
		if (!folder || review.files_queued || (!review.unwritten.size && !review.unremoved.size)) return;
		review.files_queued = true;
		review.files = review.files.then(async () => {
			review.files_queued = false;
			let failure;
			try {
				await mkdir(folder, { recursive: true });
				const directory = join(folder, review.deck_id);
				await mkdir(directory, { recursive: true });
				for (const path of [folder, directory]) {
					const entry = await lstat(path);
					if (!entry.isDirectory() || entry.isSymbolicLink()) throw new Error('The image folder of the review is not a plain folder');
				}
				const remove = name => unlink(join(directory, name)).catch(error => { if (error?.code !== 'ENOENT') throw error; });
				for (const [id, names] of review.unremoved) {
					try {
						for (const name of names) await remove(name);
						review.unremoved.delete(id);
					} catch (error) { failure ??= error; }
				}
				for (const record of review.unwritten.values()) {
					try {
						// What an earlier run left of a file goes first: each file is created anew, never written through.
						for (const [name, bytes] of attachmentFiles(record)) {
							await remove(name);
							await writeFile(join(directory, name), bytes, { flag: 'wx', mode: 0o600 });
						}
						review.unwritten.delete(record.id);
					} catch (error) { failure ??= error; }
				}
			} catch (error) { failure ??= error; }
			review.image_error = failure === undefined ? null : failure instanceof Error ? failure.message : 'An image file could not be saved';
		});
	}
	function forgetAttachment(review, record) {
		if (!review.attachments.delete(record.id)) return;
		review.attachment_bytes -= attachmentSize(record);
		if (record.comment_id === null || !folder) return;
		// A file of the image may be there, or on its way: it is removed either way.
		review.unwritten.delete(record.id);
		review.unremoved.set(record.id, attachmentFiles(record).map(([name]) => name));
		syncImageFiles(review);
	}
	// The bytes of an upload, given as base64: at most `limit` of them.
	function decodedImage(type, data, limit) {
		if (!ATTACHMENT_EXTENSIONS.has(type)) throw new ReviewError(415, 'An image is uploaded as PNG, JPEG or SVG; the page converts other formats', 'attachment_invalid');
		if (typeof data !== 'string' || !data || data.length % 4 !== 0 || !/^[A-Za-z0-9+/]+={0,2}$/.test(data)) throw new ReviewError(400, 'data is the image as base64', 'attachment_invalid');
		const bytes = data.length > Math.ceil(limit / 3) * 4 ? undefined : Buffer.from(data, 'base64');
		if (!bytes || bytes.length > limit) throw new ReviewError(413, `The image is larger than ${Math.round(limit / 1024)} KiB`, 'attachment_invalid');
		return bytes;
	}
	// The size of a PNG or JPEG image of the type that the upload names, within attachment_dimension.
	function rasterSize(bytes, type) {
		const info = imageInfo(bytes);
		if (!info || info.mime_type !== type) throw new ReviewError(400, `The data is not a ${type === 'image/png' ? 'PNG' : 'JPEG'} image`, 'attachment_invalid');
		if (!(info.width >= 1 && info.height >= 1 && Math.max(info.width, info.height) <= REVIEW_LIMITS.attachment_dimension)) {
			throw new ReviewError(400, `An image is at most ${REVIEW_LIMITS.attachment_dimension} pixels on its longest side`, 'attachment_invalid');
		}
		return { width: info.width, height: info.height };
	}
	// An upload of the page: { name, mime_type, data } with the image as base64, and for an SVG image preview: { mime_type: 'image/png', data }.
	// Beyond pending_attachments waiting images, the oldest that no open page holds (holdAttachments), such as one of a tab that was closed,
	// gives way to it. While pages hold all of them, the upload is refused instead, so that an upload in one tab never takes away an image
	// that a form of another shows. An upload that the images of the review leave no room for is refused.
	function addAttachment(review, body) {
		const { name, mime_type: type, data, preview } = only(body, ['name', 'mime_type', 'data', 'preview']);
		const svg = type === 'image/svg+xml';
		const bytes = decodedImage(type, data, svg ? REVIEW_LIMITS.attachment_svg_bytes : REVIEW_LIMITS.attachment_bytes);
		let size;
		let shown = null;
		if (svg) {
			if (svgText(bytes) === undefined) throw new ReviewError(400, 'The data is not an SVG image: UTF-8 text whose root element is svg, or svg with a prefix that its start tag binds to the SVG namespace, without entity declarations', 'attachment_invalid');
			if (!preview) throw new ReviewError(400, 'An SVG image comes with its PNG preview', 'attachment_invalid');
			const given = only(preview, ['mime_type', 'data']);
			if (given.mime_type !== 'image/png') throw new ReviewError(400, 'The preview of an SVG image is a PNG image', 'attachment_invalid');
			const previewBytes = decodedImage('image/png', given.data, REVIEW_LIMITS.attachment_bytes);
			size = rasterSize(previewBytes, 'image/png');
			shown = { mime_type: 'image/png', bytes: previewBytes, ...size };
		} else {
			if (preview !== undefined) throw new ReviewError(400, 'Only an SVG image comes with a preview', 'attachment_invalid');
			size = rasterSize(bytes, type);
		}
		// The form that uploads an image holds it from the start.
		const record = { id: `a${randomBytes(8).toString('hex')}`, comment_id: null, name: attachmentName(name, `image${ATTACHMENT_EXTENSIONS.get(type)}`), mime_type: type, ...size, bytes, preview: shown, held_at: clock() };
		const pending = [...review.attachments.values()].filter(item => item.comment_id === null);
		const free = pending.filter(item => record.held_at - item.held_at > ATTACHMENT_HOLD_MS);
		const excess = pending.length + 1 - REVIEW_LIMITS.pending_attachments;
		if (excess > free.length) {
			throw new ReviewError(409, `${REVIEW_LIMITS.pending_attachments} images wait in forms open on this review, in other tabs too: add or cancel a comment that holds images, then attach this one again; the images of a tab closed with images attached give way after a few minutes`, 'attachments_waiting');
		}
		for (const item of free.slice(0, Math.max(0, excess))) forgetAttachment(review, item);
		if (review.attachment_bytes + attachmentSize(record) > REVIEW_LIMITS.attachment_store_bytes) {
			throw new ReviewError(413, `The images of this review take the ${REVIEW_LIMITS.attachment_store_bytes / 1048576} MiB kept for them; delete comments whose images are no longer needed`, 'attachments_full');
		}
		review.attachments.set(record.id, record);
		review.attachment_bytes += attachmentSize(record);
		return attachmentSummary(record);
	}
	// The waiting images that the forms of an open page hold, which the page names whenever it reads the state (holding: IDs joined by commas,
	// at most pending_attachments): they do not give way to an upload while the page keeps naming them (ATTACHMENT_HOLD_MS).
	function holdAttachments(review, value) {
		if (!value) return;
		for (const id of value.split(',').slice(0, REVIEW_LIMITS.pending_attachments)) {
			const record = ATTACHMENT_ID.test(id) ? review.attachments.get(id) : undefined;
			if (record?.comment_id === null) record.held_at = clock();
		}
	}
	// The page drops an image that the user took away before the comment was added or saved. An image of a comment goes with an edit of it.
	function discardAttachment(review, id, body) {
		const { action } = only(body, ['action']);
		if (action !== 'discard') throw new ReviewError(400, 'Unknown action');
		const record = review.attachments.get(id);
		if (!record) return { discarded: false };
		if (record.comment_id !== null) throw new ReviewError(409, 'The image belongs to a comment; edit the comment to take it away', 'attachment_bound');
		forgetAttachment(review, record);
		return { discarded: true };
	}
	// The images that a request carries: IDs of images that the page uploaded for it, or that the comment holds already (kept by an edit), at
	// most REVIEW_LIMITS.attachments, each once. Undefined when the request names none. An image that is neither, such as a pending one that
	// gave way to later uploads, is refused with the code attachment_gone and the IDs (missing), which the page takes away from the form.
	function chosenAttachments(review, value, comment) {
		if (value === undefined || value === null) return undefined;
		if (!Array.isArray(value) || value.length > REVIEW_LIMITS.attachments) throw new ReviewError(400, `attachments lists at most ${REVIEW_LIMITS.attachments} images`);
		const ids = [];
		const missing = [];
		for (const id of value) {
			if (typeof id !== 'string' || !ATTACHMENT_ID.test(id)) throw new ReviewError(400, 'attachments lists the IDs of uploaded images');
			if (ids.includes(id)) continue;
			ids.push(id);
			const record = review.attachments.get(id);
			if (!record || (record.comment_id !== null && record.comment_id !== comment?.id)) missing.push(id);
		}
		if (missing.length) throw new ReviewError(409, `${missing.length} image(s) are no longer kept: attach them again`, 'attachment_gone', { missing });
		return ids;
	}
	// The images that a request carries now belong to its comment, in the order given; with --output-dir their files are written.
	function bindAttachments(review, comment, ids) {
		const images = ids.map(id => {
			const record = review.attachments.get(id);
			if (record.comment_id === null) {
				record.comment_id = comment.id;
				if (folder) review.unwritten.set(record.id, record);
			}
			return attachmentSummary(record);
		});
		syncImageFiles(review);
		return images;
	}
	// An image of a request, for the assistant: one that a comment holds. Those that the page uploaded for a comment not yet added are not
	// the assistant's.
	function heldAttachment(review, id) {
		const record = typeof id === 'string' ? review.attachments.get(id) : undefined;
		if (!record || record.comment_id === null) throw new ReviewError(404, `Unknown image ${clipped(id, 40)}; read the comments with list_review_comments`);
		return record;
	}
	// An image file whose path the user wrote in a request: a full path on this machine, never a network share, nor through a link to one
	// (localFile), of at most file_bytes, that holds a PNG, JPEG, GIF, WebP or SVG image by its content. The page decodes it and uploads it
	// as it does a dropped file.
	async function readImageFile(value) {
		if (typeof value !== 'string' || !value.trim() || value.length > REVIEW_LIMITS.path || value.includes('\0')) throw new ReviewError(400, 'path is the full path of an image file', 'file_unreadable');
		const path = value.trim().replace(/^"(.*)"$/, '$1');
		if (networkPath(path)) throw networkRefusal();
		if (!isAbsolute(path) || (process.platform === 'win32' && !/^[A-Za-z]:[\\/]/.test(path))) {
			throw new ReviewError(400, 'The path is not a full path: write it from the drive, as in C:\\Pictures\\logo.png', 'file_unreadable');
		}
		const failed = error => {
			if (error instanceof ReviewError) return error;
			if (['ENOENT', 'ENOTDIR'].includes(error?.code)) return new ReviewError(404, 'There is no file at this path', 'file_unreadable');
			if (['EACCES', 'EPERM'].includes(error?.code)) return new ReviewError(403, 'The file cannot be read: access is denied', 'file_unreadable');
			return new ReviewError(400, 'The file cannot be read', 'file_unreadable');
		};
		let file;
		try {
			const { path: local, entry } = await localFile(path);
			if (!entry.isFile()) throw new ReviewError(400, 'The path does not name a file', 'file_unreadable');
			const tooLarge = () => new ReviewError(413, `The file is larger than ${REVIEW_LIMITS.file_bytes / 1048576} MB`, 'file_unreadable');
			if (entry.size > BigInt(REVIEW_LIMITS.file_bytes)) throw tooLarge();
			// The file opened is the file checked: when a link has taken the place of a folder on the way, or of the file, meanwhile, the read
			// stops.
			file = await openFile(local, constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0));
			const opened = await file.stat({ bigint: true });
			if (opened.dev !== entry.dev || opened.ino !== entry.ino) throw new ReviewError(400, 'The file changed while it was read; try again', 'file_unreadable');
			const bytes = await file.readFile();
			if (bytes.length > REVIEW_LIMITS.file_bytes) throw tooLarge();
			const type = sniffImage(bytes);
			if (!type) throw new ReviewError(415, 'The file is not a PNG, JPEG, WebP, GIF or SVG image', 'file_unreadable');
			if (type === 'image/svg+xml' && bytes.length > REVIEW_LIMITS.attachment_svg_bytes) {
				throw new ReviewError(413, `An SVG image is at most ${REVIEW_LIMITS.attachment_svg_bytes / 1024} KiB`, 'file_unreadable');
			}
			return { bytes, mime_type: type, name: basename(local) };
		} catch (error) { throw failed(error); } finally { await file?.close(); }
	}

	// The user finished the review on the page (Finish review): they want no more changes. The finish holds while the deck shows the revision
	// that they finished it on. A new request takes it back (createComment, userAction), and any change of the deck makes it lapse, so that a
	// wait for the page waits again for the user to look at the new revision. Returns { at, revision }, or null. unsent_resolved names the
	// comments that the user resolved before their last request reached the assistant, unsent or sent and not read yet: the finish is not
	// the whole answer about them, and the assistant asks the user whether they still want those changes.
	function finishedNow(review, summary) {
		const { finished } = review;
		if (!finished || finished.revision !== summary.revision || finished.hash !== summary.hash) return null;
		const unsent = review.comments.filter(comment => comment.status === 'resolved' && comment.unsent_resolved).map(comment => comment.id);
		return { at: finished.at, revision: finished.revision, ...(unsent.length ? { unsent_resolved: unsent } : {}) };
	}

	function pageState(review, open) {
		const summary = open.summary();
		return {
			deck_id: review.deck_id, title: summary.title, revision: summary.revision, hash: summary.hash, width: summary.width, height: summary.height,
			slide_count: summary.slide_count, making: review.making, comments_version: review.version, counts: counts(review.comments), ai_waiting: review.waiters.size > 0,
			pending: Boolean(review.pending), finished: finishedNow(review, summary), saved_to: folder ? join(folder, `${review.deck_id}.json`) : null,
			save_error: review.save_error ?? review.image_error,
			// What the page scales and converts an image to before it uploads it.
			attachment_limits: { max: REVIEW_LIMITS.attachments, bytes: REVIEW_LIMITS.attachment_bytes, svg_bytes: REVIEW_LIMITS.attachment_svg_bytes,
				dimension: REVIEW_LIMITS.attachment_dimension, file_bytes: REVIEW_LIMITS.file_bytes },
			// The paths of image files that the server reads (readImageFile), and so the paths that the page reads in the text of a request: from
			// the drive on Windows, from the root elsewhere.
			path_style: process.platform === 'win32' ? 'windows' : 'posix',
		};
	}

	// What the assistant reads about a comment: where it is now, and the thread. The version names the request that an answer is for.
	// The path and the frame of an element are those of now, so that a group made since names it; an element that is gone keeps the path
	// it had when the user commented. Its type and label stay those that the user saw. A comment on the whole deck names no slide, and one
	// whose slide or element a rebuild of the deck left out names none either: another one may have the ID by now (settle).
	function forAssistant(comment, slides) {
		const deckWide = comment.slide_id === null;
		const slide = deckWide ? undefined : slides.get(comment.slide_id);
		const element = comment.element_id && slide ? elementIn(slide, comment.element_id, comment.element_layer) : undefined;
		const point = pointNow(comment, element);
		return {
			id: comment.id, number: comment.number, status: comment.status, version: comment.version,
			// A comment that the user resolved before its last request reached the assistant (finishedNow).
			...(comment.unsent_resolved ? { unsent_resolved: true } : {}),
			slide_id: comment.slide_id || null, slide_index: slide ? slide.index : null, slide_title: deckWide ? null : slide ? slide.title : comment.slide_title,
			slide_exists: deckWide ? null : Boolean(slide),
			target: deckWide ? 'deck' : comment.element_type ? 'element' : point ? 'point' : 'slide',
			...(comment.element_type ? { element: { id: comment.element_id || null, layer: comment.element_layer, path: element ? elementPath(slide, element) : comment.element_path, type: comment.element_type, label: comment.element_label,
				exists: Boolean(element), frame: element ? { x: element.x, y: element.y, width: element.width, height: element.height } : null } } : {}),
			...(point ? { point } : {}),
			// The presets of an entry name the part with the names that the catalog gives it; its images are named by attachment ID.
			thread: comment.thread.map(entry => (entry.parts || entry.suggestions || entry.attachments ? {
				...entry,
				...(entry.parts ? { parts: entry.parts.map(partSummary) } : {}),
				...(entry.suggestions ? { suggestions: entry.suggestions.map(({ preset_id, reason }) => ({ ...partSummary(preset_id), reason })) } : {}),
				...(entry.attachments ? { attachments: entry.attachments.map(({ id, ...image }) => ({ attachment_id: id, ...image })) } : {}),
			} : entry)),
			created_revision: comment.created_revision,
			...(comment.addressed_revision === null ? {} : { addressed_revision: comment.addressed_revision }),
		};
	}
	// take: the assistant reads the comments now (list_review_comments, wait_for_review). Open ones are then marked seen, and the comments
	// of a sending from the page that waited for the assistant count as delivered. A read returns the comments in order while they fit in
	// REVIEW_LIMITS.response_bytes, and at least one: a response over the budget of the tool would fail after the read had taken them.
	// more counts those that did not fit, and next_after, the number of the last comment returned, continues the read: comments are kept
	// in the order of their numbers, which are never used again, so the same read after it returns the rest, whatever their status.
	// A read takes only the comments it returns: the rest of a sending, whether on other slides or beyond the budget, waits for the next
	// read, and remaining counts it. The images of the first request of a comment that the read marks seen are named under
	// REVIEW_ATTACHMENTS, for the assistant to see with it, while the assistant has not answered the comment: an edit of the request makes it
	// unseen again, and so does a reply that reopens a comment that the assistant has not answered, such as one that the user resolved
	// before the assistant read it, whose images the assistant has not seen. Once it has answered, it saw them with the request.
	function listing(review, open, status, slideId, take, after) {
		const summary = open.summary();
		const snapshot = snapshotOf(review, open, summary);
		const slides = new Map(snapshot.layout.slides.map(slide => [slide.id, slide]));
		const selected = review.comments.filter(comment => (status === 'all' || comment.status === status) && (!slideId || comment.slide_id === slideId)
			&& (after === undefined || comment.number > after));
		const comments = [];
		let bytes = 0;
		for (const comment of selected) {
			const item = forAssistant(comment, slides);
			const size = Buffer.byteLength(JSON.stringify(item));
			if (comments.length && bytes + size > REVIEW_LIMITS.response_bytes) break;
			comments.push(item);
			bytes += size;
		}
		const returned = selected.slice(0, comments.length);
		const now = new Date().toISOString();
		let seen = false;
		const fresh = [];
		for (const comment of take ? returned : []) {
			if (comment.status === 'open' && !comment.seen_at) {
				comment.seen_at = now;
				seen = true;
				if (!comment.thread.some(entry => entry.author === 'assistant')) fresh.push(...(comment.thread[0].attachments ?? []).map(image => image.id));
			}
		}
		let submission = null;
		const { pending } = review;
		if (take && (status === 'open' || status === 'all') && pending) {
			const ids = new Set(returned.map(comment => comment.id));
			// A comment that the user resolved or deleted after sending it is not waited for.
			const remaining = pending.comment_ids.filter(id => !ids.has(id) && review.comments.some(comment => comment.id === id && comment.status === 'open'));
			submission = { id: pending.id, at: pending.at, comment_count: pending.comment_count, remaining: remaining.length };
			if (!remaining.length) { review.pending = null; seen = true; }
			else if (remaining.length < pending.comment_ids.length) { pending.comment_ids = remaining; seen = true; }
		}
		if (seen) changed(review);
		const finished = finishedNow(review, summary);
		return {
			deck_id: review.deck_id, revision: summary.revision, hash: summary.hash, counts: counts(review.comments),
			...(submission ? { submission } : {}),
			...(finished ? { finished } : {}),
			...(returned.length < selected.length ? { more: selected.length - returned.length, next_after: returned.at(-1).number } : {}),
			comments,
			...(fresh.length ? { [REVIEW_ATTACHMENTS]: fresh } : {}),
		};
	}

	function appendEntry(comment, entry) {
		comment.thread.push(entry);
		// The first request stays; the oldest replies after it give way.
		while (comment.thread.length > REVIEW_LIMITS.entries) comment.thread.splice(1, 1);
	}

	// A comment is on the whole deck (target "deck"), or on a slide: on one of its elements, at a point or on the slide as a whole. Its request
	// may carry part presets that the user picked (parts) and images that the page uploaded (attachments); the text says what to do with them.
	function createComment(review, open, body) {
		only(body, ['target', 'slide_id', 'slide_fingerprint', 'element_id', 'element_layer', 'point', 'text', 'parts', 'attachments']);
		if (review.comments.length >= REVIEW_LIMITS.comments) throw new ReviewError(409, `At most ${REVIEW_LIMITS.comments} comments per deck; delete finished ones first`);
		const text = reviewText(body.text);
		const chosen = chosenParts(body.parts);
		const images = chosenAttachments(review, body.attachments, null);
		if (body.target !== undefined && body.target !== 'deck') throw new ReviewError(400, 'target is "deck" for a comment on the whole deck, and left out for a comment on a slide');
		const summary = open.summary();
		let slide = null;
		let element = null;
		let point = null;
		if (body.target === 'deck') {
			// A comment on the whole deck asks for a change of the deck as a whole, such as a slide to add at the end. It names no slide, element
			// or point, so no slide has to be as the page showed it.
			const extra = ['slide_id', 'slide_fingerprint', 'element_id', 'element_layer', 'point'].filter(key => body[key] !== undefined && body[key] !== null);
			if (extra.length) throw new ReviewError(400, `A comment on the whole deck takes no ${extra.join(', ')}`);
		} else {
			if (![body.slide_id, body.slide_fingerprint].every(value => typeof value === 'string')) throw new ReviewError(400, 'slide_id and slide_fingerprint are required: those of the slide in the layout that the page showed when the target was chosen');
			const snapshot = snapshotOf(review, open, summary);
			slide = snapshot.layout.slides.find(item => item.id === body.slide_id);
			// The user chose the target on the slide as the page showed it then. A slide that has changed since may no longer show what the
			// comment is about, and it or its element may have another ID now or be gone: the comment is not added, and the page lets the user
			// check the target on the slide as it is now before adding it again.
			const refused = what => new ReviewError(409, `${what} after the target of the comment was chosen; check the target on the slide as it is now and add the comment again`, 'slide_changed');
			if (!slide) throw refused('Unknown slide: it was removed or got another ID');
			if (body.slide_fingerprint !== slide.fingerprint) throw refused('The slide changed');
			if (body.element_id !== undefined && body.element_id !== null) {
				element = elementIn(slide, body.element_id, body.element_layer ?? 'slide');
				if (!element) throw refused('Unknown element: it was removed or got another ID');
			}
			if (body.point !== undefined && body.point !== null) {
				const { x, y } = only(body.point, ['x', 'y']);
				if (![x, y].every(Number.isFinite) || x < 0 || y < 0 || x > snapshot.layout.width || y > snapshot.layout.height) throw new ReviewError(400, 'The point is outside the slide');
				point = { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 };
			}
		}
		const now = new Date().toISOString();
		const number = review.next_number;
		review.next_number += 1;
		const comment = {
			id: `c${number}`, number, status: 'open', version: 1, slide_id: slide?.id ?? null, slide_title: slide?.title ?? null,
			element_id: element?.id ?? null, element_layer: element?.layer ?? null, element_path: element ? elementPath(slide, element) : [], element_type: element?.type ?? null,
			element_label: element?.label ?? null, element_frame: element ? { x: element.x, y: element.y, width: element.width, height: element.height } : null,
			point, thread: [{ author: 'user', text, at: now, revision: summary.revision, ...(chosen?.length ? { parts: chosen } : {}) }],
			created_at: now, updated_at: now, created_revision: summary.revision, sent_at: null, seen_at: null, addressed_revision: null,
		};
		if (images?.length) comment.thread[0].attachments = bindAttachments(review, comment, images);
		review.comments.push(comment);
		if (slide) histories.get(review.deck_id).put(comment);
		// A new request takes back a finish of the review.
		review.finished = null;
		changed(review);
		return comment;
	}

	// A save of the user, an edit or a reply, names the version of the comment that it changes: the one that the page showed when the form
	// was opened, or that the last save of that form made. When the comment has another version now, another save came first, from another
	// tab or ahead of a save that was sent before it, and the save is refused with 409 and the code comment_changed: an older text that
	// comes late does not replace a newer one, and the page keeps the text of the refused save. A save that no longer fits the status of the
	// comment, which the assistant's answer and resolving change without a new version, is refused the same way: the edit of a request that
	// the assistant answered or that was resolved meanwhile, and the reply to a comment that is open again. The page then keeps the text in
	// the form that fits the comment now. A comment that is not there was deleted, from another tab for example: 404 with the code
	// comment_gone, and the page moves the text to a new comment.
	// Images go with the first request of a comment only: an edit changes them while the assistant has not answered the comment, and a reply
	// carries none. Deleting a comment deletes its images.
	function userAction(review, open, id, body) {
		const saves = body?.action === 'edit' || body?.action === 'reopen';
		only(body, saves ? ['action', 'text', 'version', 'parts', 'attachments'] : ['action', 'text']);
		const index = review.comments.findIndex(comment => comment.id === id);
		if (index < 0) throw new ReviewError(404, 'Unknown comment: it does not exist or was deleted', 'comment_gone');
		const comment = review.comments[index];
		if (saves) {
			if (!Number.isSafeInteger(body.version)) throw new ReviewError(400, 'version is required: the version of the comment that the form was opened on');
			if (body.version !== comment.version) throw new ReviewError(409, `The comment was saved again after its form was opened (version ${body.version}, now ${comment.version}); check it as it is now and save again`, 'comment_changed');
		}
		const now = new Date().toISOString();
		// An edit or a reply makes a new request: open, neither sent nor seen, and of a new version, so that an answer to the old request
		// does not close it. It takes back a finish of the review, as a new comment does.
		const reset = () => {
			comment.status = 'open'; comment.sent_at = null; comment.seen_at = null; comment.version += 1; review.finished = null;
			delete comment.unsent_resolved;
		};
		switch (body.action) {
			case 'edit': {
				if (comment.status !== 'open') throw new ReviewError(409, `The comment is ${comment.status} now: the assistant answered it, or it was resolved, after its form was opened; send the text as a reply, which opens it again`, 'comment_changed');
				const entry = { text: reviewText(body.text), at: now, revision: open.summary().revision };
				// parts, when given, replaces the presets of the request ([] takes them away); left out, they stay. attachments does the same for
				// the images of a first request; a later request has none to change.
				const chosen = chosenParts(body.parts);
				const images = chosenAttachments(review, body.attachments, comment);
				const first = comment.thread.length === 1;
				if (images?.length && !first) throw new ReviewError(400, 'Images go with the first request of a comment, before the assistant answers it; a later request carries none', 'attachments_closed');
				const last = comment.thread.at(-1);
				// The edited request is of this moment, deck revision included; created_revision keeps the revision of the first one.
				if (last.author === 'user') {
					Object.assign(last, entry);
					if (chosen?.length) last.parts = chosen;
					else if (chosen) delete last.parts;
					if (images && first) {
						for (const record of attachmentsOf(review, comment)) if (!images.includes(record.id)) forgetAttachment(review, record);
						if (images.length) last.attachments = bindAttachments(review, comment, images);
						else delete last.attachments;
					}
				} else {
					// A comment asked again without a reply ends with the answer of the assistant, which stays in the thread. The edit adds the
					// request anew after it, with the presets of the last request of the user unless it names others.
					const parts = chosen ?? [...comment.thread].reverse().find(item => item.author === 'user')?.parts ?? [];
					appendEntry(comment, { author: 'user', ...entry, ...(parts.length ? { parts: [...parts] } : {}) });
				}
				reset();
				break;
			}
			case 'reopen': {
				if (comment.status === 'open') throw new ReviewError(409, 'The comment is open again: it was reopened after its form was opened, from another tab for example; save the text as a change of the request instead', 'comment_changed');
				if (Array.isArray(body.attachments) ? body.attachments.length : body.attachments != null) {
					throw new ReviewError(400, 'A reply carries no images: images go with the first request of a comment', 'attachments_closed');
				}
				const chosen = chosenParts(body.parts);
				const replied = body.text !== undefined && body.text !== null && body.text !== '';
				// Presets come with a reply that says what to do with them.
				if (chosen?.length && !replied) throw new ReviewError(400, 'A reply that carries parts needs text: say what to do with them');
				if (replied) appendEntry(comment, { author: 'user', text: reviewText(body.text, 'Reply'), at: now, revision: open.summary().revision, ...(chosen?.length ? { parts: chosen } : {}) });
				reset();
				break;
			}
			case 'resolve':
				if (comment.status === 'resolved') throw new ReviewError(409, 'The comment is already resolved', 'comment_changed');
				// An open request that the assistant has not read, whether it was sent or not, does not reach it once resolved: a read lists
				// open comments, and a finish drops a sending that waits. The comment says so (unsent_resolved) until a new request reopens it.
				if (comment.status === 'open' && !comment.seen_at) comment.unsent_resolved = true;
				comment.status = 'resolved';
				break;
			case 'delete':
				review.comments.splice(index, 1);
				histories.get(review.deck_id).drop(id);
				for (const record of attachmentsOf(review, comment)) forgetAttachment(review, record);
				changed(review);
				return null;
			default:
				throw new ReviewError(400, 'Unknown action');
		}
		comment.updated_at = now;
		changed(review);
		return comment;
	}

	function deliver(review, open) {
		const result = listing(review, open, 'open', undefined, true);
		return { submitted: true, ...result };
	}
	function submit(review, open) {
		const opened = review.comments.filter(comment => comment.status === 'open');
		if (!opened.length) throw new ReviewError(409, 'There are no open comments to send');
		const now = new Date().toISOString();
		for (const comment of opened) comment.sent_at ??= now;
		review.submissions += 1;
		review.pending = { id: review.submissions, at: now, comment_count: opened.length, comment_ids: opened.map(comment => comment.id) };
		changed(review);
		const waiting = review.waiters.size > 0;
		if (waiting) {
			const result = deliver(review, open);
			for (const waiter of [...review.waiters]) waiter.done(result);
		}
		return { submission: { id: review.submissions, at: now, comment_count: opened.length }, delivered: waiting };
	}
	// What a wait for the page returns once the user has finished the review.
	function finishedResult(review, summary) {
		return { submitted: false, finished: finishedNow(review, summary), deck_id: review.deck_id, revision: summary.revision, hash: summary.hash, counts: counts(review.comments) };
	}
	// Finish review: the user wants no more changes to the revision that the page shows, and the page names it. A deck that has changed since,
	// by an edit of the assistant that the page has not loaded yet, shows a revision that the user has not seen: the finish is refused, and the
	// page loads the new revision before the user finishes again. Open comments are sent, resolved or deleted first, so a sending that still
	// waits holds nothing left to do, and it is dropped. A waiting wait_for_review returns the finish at once, and so does any later one while
	// the finish holds (finishedNow). Finishing again changes nothing.
	function finish(review, open, body) {
		const { revision, hash } = only(body, ['revision', 'hash']);
		if (!Number.isSafeInteger(revision) || typeof hash !== 'string') throw new ReviewError(400, 'revision and hash are required: those of the deck that the page shows');
		const opened = review.comments.filter(comment => comment.status === 'open').length;
		if (opened) throw new ReviewError(409, `${opened} comment(s) are open: send them to the AI, or resolve or delete them, before you finish the review`, 'open_comments');
		const summary = open.summary();
		if (revision !== summary.revision || hash !== summary.hash) {
			throw new ReviewError(409, 'The deck changed after the page showed it; look at the slides as they are now and finish the review again', 'deck_changed');
		}
		const already = finishedNow(review, summary);
		if (already) return { finished: already, delivered: false };
		review.finished = { at: new Date().toISOString(), revision: summary.revision, hash: summary.hash };
		review.pending = null;
		persist(review);
		const result = finishedResult(review, summary);
		const waiting = review.waiters.size > 0;
		for (const waiter of [...review.waiters]) waiter.done(result);
		return { finished: result.finished, delivered: waiting };
	}

	// A body over the limit is read to its end and dropped before the refusal goes out: a connection closed on unread data can lose the
	// answer. One far beyond the limit ends the connection. An upload of an image has a limit of its own.
	function readBody(request, limit = REVIEW_LIMITS.body_bytes) {
		return new Promise((resolve, reject) => {
			const chunks = [];
			let size = 0;
			request.on('data', chunk => {
				size += chunk.length;
				if (size > Math.max(limit * 2, REVIEW_LIMITS.body_bytes * 16)) { request.destroy(); return; }
				if (size <= limit) chunks.push(chunk);
			});
			request.on('end', () => {
				if (size > limit) { reject(new ReviewError(413, 'The request is too large')); return; }
				try { resolve(JSON.parse(Buffer.concat(chunks).toString('utf8') || '{}')); }
				catch { reject(new ReviewError(400, 'The request is not valid JSON')); }
			});
			request.on('error', reject);
			request.on('close', () => { if (!request.complete) reject(new ReviewError(400, 'The request ended early')); });
		});
	}
	function send(response, status, body, type) {
		response.writeHead(status, { ...SECURITY_HEADERS, 'Content-Type': type, 'Content-Length': body.length });
		response.end(body);
	}
	const sendJson = (response, status, value) => send(response, status, Buffer.from(JSON.stringify(value)), 'application/json; charset=utf-8');
	async function asset(name) {
		if (!assetCache.has(name)) assetCache.set(name, await readFile(new URL(name, assetDirectory)));
		return assetCache.get(name);
	}
	function authorized(request) {
		const value = request.headers[TOKEN_HEADER];
		const given = Buffer.from(typeof value === 'string' ? value : '');
		return given.length === tokenBytes.length && timingSafeEqual(given, tokenBytes);
	}

	async function api(request, response, url) {
		const match = /^\/api\/decks\/([^/]+)(\/.*)?$/.exec(url.pathname);
		if (!match || !DECK_ID.test(match[1])) throw new ReviewError(404, 'Not found');
		const deck_id = match[1].toLowerCase();
		const route = match[2] ?? '';
		if (request.method === 'POST') {
			if (request.headers.origin !== `http://127.0.0.1:${port}`) throw new ReviewError(403, 'Comments can be changed only from the review page');
			if (!/^application\/json(?:;|$)/i.test(request.headers['content-type'] ?? '')) throw new ReviewError(415, 'Expected application/json');
		}
		const review = reviewOf(deck_id);
		if (request.method === 'GET') {
			if (route === '') {
				holdAttachments(review, url.searchParams.get('holding'));
				return sendJson(response, 200, pageState(review, openDeck(deck_id)));
			}
			// The slides and the comments each say of which making they are (settle). A page that shows an earlier content of the deck gives the
			// hash of it (from), and gets the names that its slides and elements have now, or null when they are the same. It gives the hash of
			// each content that it knows names of: the one that it shows, and the one on which the user chose the target of a new comment.
			if (route === '/layout') {
				const open = openDeck(deck_id);
				const { layout } = snapshotOf(review, open, open.summary());
				const known = url.searchParams.getAll('from');
				return sendJson(response, 200, { ...layout, making: review.making, ...(known.length ? { names: Object.fromEntries(known.map(hash => [hash, histories.get(deck_id).names(hash)])) } : {}) });
			}
			if (route === '/comments') return sendJson(response, 200, { version: review.version, making: review.making, comments: review.comments });
			const page = /^\/pages\/(\d{1,5})$/.exec(route);
			if (page) {
				const image = await pageImage(deck_id, Number(page[1]), url.searchParams.get('hash'));
				return send(response, 200, image.bytes, image.mime_type);
			}
			if (route === '/parts') return sendJson(response, 200, await partList());
			const sample = /^\/parts\/(.+)$/.exec(route);
			if (sample && PART_ID.test(sample[1])) {
				const image = await partImage(sample[1]);
				return send(response, 200, image.bytes, image.mime_type);
			}
			// An image of a request, or one uploaded for a comment not yet added: a PNG or JPEG image, or the PNG preview of an SVG image. The
			// SVG image itself is never served to the page.
			const attachment = /^\/attachments\/([^/]+)$/.exec(route);
			if (attachment && ATTACHMENT_ID.test(attachment[1])) {
				const record = review.attachments.get(attachment[1]);
				if (!record) throw new ReviewError(404, 'Unknown image', 'attachment_gone');
				const image = record.preview ?? record;
				return send(response, 200, image.bytes, image.mime_type);
			}
		}
		if (request.method === 'POST') {
			const body = await readBody(request, route === '/attachments' ? REVIEW_LIMITS.attachment_body_bytes : REVIEW_LIMITS.body_bytes);
			// A request that carries part presets is checked against the catalog, which is read first.
			if (Array.isArray(body?.parts) && body.parts.length) await partCatalog();
			const open = openDeck(deck_id);
			// The deck may have been made anew while the request came in.
			settle(deck_id);
			// An answer carries the version of the list after its change, read once the change is made: the page holds what it saved only while
			// its own read of the list is older than that.
			if (route === '/comments') { const added = createComment(review, open, body); return sendJson(response, 201, { version: review.version, making: review.making, comment: added }); }
			const comment = /^\/comments\/([^/]+)$/.exec(route);
			if (comment && COMMENT_ID.test(comment[1])) { const saved = userAction(review, open, comment[1], body); return sendJson(response, 200, { version: review.version, making: review.making, comment: saved }); }
			if (route === '/submit') { only(body, []); const sent = submit(review, open); return sendJson(response, 200, { version: review.version, ...sent }); }
			if (route === '/finish') { const done = finish(review, open, body); return sendJson(response, 200, { version: review.version, ...done }); }
			if (route === '/attachments') return sendJson(response, 201, { attachment: addAttachment(review, body) });
			const attachment = /^\/attachments\/([^/]+)$/.exec(route);
			if (attachment && ATTACHMENT_ID.test(attachment[1])) return sendJson(response, 200, discardAttachment(review, attachment[1], body));
			// The bytes of an image file whose path the user wrote; the page converts them and uploads them as an image.
			if (route === '/files') {
				const { path } = only(body, ['path']);
				const file = await readImageFile(path);
				return send(response, 200, file.bytes, file.mime_type);
			}
		}
		throw new ReviewError(request.method === 'GET' || request.method === 'POST' ? 404 : 405, 'Not found');
	}

	async function handle(request, response) {
		try {
			if (request.headers.host !== `127.0.0.1:${port}`) throw new ReviewError(403, 'The review page is served at 127.0.0.1 only');
			const url = new URL(request.url, `http://127.0.0.1:${port}`);
			if (url.pathname.startsWith('/api/')) {
				const site = request.headers['sec-fetch-site'];
				if (site !== undefined && site !== 'same-origin') throw new ReviewError(403, 'Data is served to the review page only');
				if (!authorized(request)) throw new ReviewError(401, 'The review token is missing or wrong; open the URL the assistant gave');
				return await api(request, response, url);
			}
			if (request.method !== 'GET') throw new ReviewError(405, 'Method not allowed');
			const page = /^\/review\/([^/]+)$/.exec(url.pathname);
			if (page && DECK_ID.test(page[1])) return send(response, 200, await asset('page.html'), 'text/html; charset=utf-8');
			const file = /^\/review\/assets\/([a-z.]+)$/.exec(url.pathname);
			if (file && ASSETS.has(file[1])) return send(response, 200, await asset(file[1]), ASSETS.get(file[1]));
			throw new ReviewError(404, 'Not found');
		} catch (error) {
			const status = error instanceof ReviewError ? error.status : error?.name === 'BusyTimeoutError' ? 503 : 500;
			const message = error instanceof Error ? error.message : 'The request failed';
			if (!response.headersSent) sendJson(response, status, { error: message, ...(error instanceof ReviewError ? { ...(error.code ? { code: error.code } : {}), ...error.details } : {}) });
			else response.destroy();
		}
	}

	const stoppedError = () => new ReviewError(503, 'The review server has stopped: its MCP connection ended');
	function listen() {
		if (stopping.signal.aborted) return Promise.reject(stoppedError());
		listening ??= new Promise((resolve, reject) => outside(() => {
			const created = createServer((request, response) => { void handle(request, response); });
			server = created;
			created.requestTimeout = 60000;
			created.headersTimeout = 10000;
			// The page never keeps this process alive: it ends with its MCP connection.
			created.on('connection', socket => socket.unref());
			created.once('error', error => { listening = undefined; reject(error); });
			// A close while the server starts ends the wait for it; close() closes the server.
			stopping.signal.addEventListener('abort', () => reject(stoppedError()), { once: true });
			created.listen(0, '127.0.0.1', () => {
				created.unref();
				if (stopping.signal.aborted) return;
				port = created.address().port;
				resolve(port);
			});
		}));
		return listening;
	}

	function ensure(deck_id) {
		let review = reviews.get(deck_id);
		if (!review) {
			if (!histories.has(deck_id)) histories.set(deck_id, createMakings(deck(deck_id).summary().hash));
			settle(deck_id);
			review = { deck_id, title: '', comments: [], making: histories.get(deck_id).number, version: 0, next_number: 1, submissions: 0, pending: null, finished: null, waiters: new Set(),
				snapshot: null, images: new Map(), image_bytes: 0, renders: new Map(), saving: null, dirty: false, save_error: null,
				attachments: new Map(), attachment_bytes: 0, files: Promise.resolve(), files_queued: false, unwritten: new Map(), unremoved: new Map(), image_error: null };
			reviews.set(deck_id, review);
		}
		return review;
	}

	return {
		async open(deck_id) {
			// This answers the assistant, as other tools do for a deck that is not open.
			const unknown = () => new ReviewError(404, 'Unknown deck handle; use list_decks to find an open deck, or create one');
			if (!deck(deck_id)) throw unknown();
			await listen();
			// The deck may have been closed while the page server started: a review and its URL are only made for a deck that is open now.
			const open = deck(deck_id);
			if (!open) throw unknown();
			const created = !reviews.has(deck_id);
			const review = ensure(deck_id);
			const summary = open.summary();
			review.title = summary.title;
			if (created) persist(review);
			return { deck_id, url: `http://127.0.0.1:${port}/review/${deck_id}#token=${token}`, ...pageState(review, open) };
		},
		list(deck_id, { status = 'open', slide_id, after } = {}) {
			return listing(reviewOf(deck_id), openDeck(deck_id), status, slide_id, true, after);
		},
		// The images of requests as the assistant sees them: a PNG or JPEG image each, and for an SVG image its PNG preview
		// (source_mime_type names the SVG image).
		attachmentImages(deck_id, ids) {
			const review = reviewOf(deck_id);
			openDeck(deck_id);
			return ids.map(id => {
				const record = heldAttachment(review, id);
				const shown = record.preview ?? record;
				return { attachment_id: record.id, comment_id: record.comment_id, name: record.name, mime_type: shown.mime_type, width: shown.width, height: shown.height,
					bytes: shown.bytes, ...(record.preview ? { source_mime_type: record.mime_type } : {}) };
			});
		},
		// The images of requests as uploaded, to register as assets: a PNG or JPEG image, or an SVG image itself, with its PNG preview, which
		// takes its place where the deck cannot keep the SVG image (register_review_attachments).
		attachmentSources(deck_id, ids) {
			const review = reviewOf(deck_id);
			openDeck(deck_id);
			return ids.map(id => {
				const record = heldAttachment(review, id);
				return { attachment_id: record.id, comment_id: record.comment_id, name: record.name, mime_type: record.mime_type, width: record.width, height: record.height, bytes: record.bytes,
					...(record.preview ? { preview: { mime_type: record.preview.mime_type, width: record.preview.width, height: record.preview.height, bytes: record.preview.bytes } } : {}) };
			});
		},
		// An answer may suggest part presets (suggestions); they are checked against the catalog, which is read first, before anything is
		// checked or recorded. A call cancelled meanwhile (signal) records nothing, so that a retry records its answers once; the read of the
		// catalog, which the page may wait for too, goes on.
		async update(deck_id, updates, { signal } = {}) {
			reviewOf(deck_id);
			openDeck(deck_id);
			if (updates.some(update => update.suggestions !== undefined)) await partCatalog();
			if (signal?.aborted) throw new Error('Operation cancelled');
			const review = reviewOf(deck_id);
			const open = openDeck(deck_id);
			const ids = new Set();
			const targets = updates.map(update => {
				if (ids.has(update.comment_id)) throw new ReviewError(400, `Comment ${update.comment_id} appears twice`);
				ids.add(update.comment_id);
				const comment = review.comments.find(item => item.id === update.comment_id);
				if (!comment) throw new ReviewError(404, `Unknown comment ${update.comment_id}; read them with list_review_comments`);
				if (comment.status === 'resolved') throw new ReviewError(409, `Comment ${update.comment_id} is resolved; the user closed it`);
				if (update.version !== comment.version) {
					throw new ReviewError(409, `Comment ${update.comment_id} has changed since you read it (version ${update.version}, now ${comment.version}): the user edited it or replied. Read it again with list_review_comments; nothing was recorded`);
				}
				if (!['addressed', 'needs_user'].includes(update.status)) throw new ReviewError(400, 'status is addressed or needs_user');
				return { comment, status: update.status, note: reviewText(update.note, 'note'), suggestions: update.suggestions === undefined ? undefined : suggestedParts(update.suggestions) };
			});
			const { revision } = open.summary();
			const now = new Date().toISOString();
			for (const { comment, status, note, suggestions } of targets) {
				appendEntry(comment, { author: 'assistant', text: note, at: now, revision, ...(suggestions ? { suggestions } : {}) });
				comment.status = status;
				if (status === 'addressed') comment.addressed_revision = revision;
				comment.updated_at = now;
			}
			changed(review);
			// The answer names each comment and its state, not its thread: threads can be long, and the response must not fail once the
			// notes are recorded, or a retry would record them twice.
			return { deck_id, revision, updated: targets.length, counts: counts(review.comments), comments: targets.map(({ comment }) => ({
				id: comment.id, number: comment.number, status: comment.status, version: comment.version,
				...(comment.addressed_revision === null ? {} : { addressed_revision: comment.addressed_revision }),
			})) };
		},
		wait(deck_id, { timeoutMs, signal }) {
			const review = reviewOf(deck_id);
			const open = openDeck(deck_id);
			if (review.pending) return Promise.resolve(deliver(review, open));
			// A finished review has nothing more to send: the wait returns the finish at once.
			const summary = open.summary();
			if (finishedNow(review, summary)) return Promise.resolve(finishedResult(review, summary));
			if (signal?.aborted) return Promise.reject(new Error('Operation cancelled'));
			const started = performance.now();
			return new Promise((resolve, reject) => {
				let timer;
				const waiter = {
					done: result => { cleanup(); resolve(result); },
					fail: error => { cleanup(); reject(error); },
				};
				const onAbort = () => waiter.fail(new Error('Operation cancelled'));
				const cleanup = () => {
					clearTimeout(timer);
					signal?.removeEventListener('abort', onAbort);
					review.waiters.delete(waiter);
				};
				// Nothing in a timer may throw: an exception there would end the server.
				timer = setTimeout(() => {
					const current = deck(deck_id)?.summary();
					if (!current) { waiter.fail(new Error('The deck was closed')); return; }
					waiter.done({ submitted: false, timed_out: true, waited_seconds: Math.round((performance.now() - started) / 1000), deck_id, revision: current.revision, hash: current.hash, counts: counts(review.comments) });
				}, timeoutMs);
				// The connection keeps the process running while it lasts; a wait left when it ends does not.
				timer.unref?.();
				signal?.addEventListener('abort', onAbort, { once: true });
				review.waiters.add(waiter);
			});
		},
		forget(deck_id) {
			histories.delete(deck_id);
			const review = reviews.get(deck_id);
			if (!review) return;
			reviews.delete(deck_id);
			if (review.snapshot) {
				clearTimeout(review.snapshot.idle);
				review.snapshot.cancel.abort();
			}
			for (const waiter of [...review.waiters]) waiter.fail(new Error('The deck was closed'));
		},
		// Called at once when the slides of a deck were made anew from its report: before and after are the hashes of its content, and successors
		// tells what became of its slides and elements (review-makings.mjs).
		rebuilt(deck_id, before, after, successors) {
			if (!histories.has(deck_id)) histories.set(deck_id, createMakings(before));
			histories.get(deck_id).rebuilt(before, after, successors);
			settle(deck_id);
		},
		// Called at once after an undo or a redo, with the documents before and after it. A session that recover_session made has the undo history
		// of another one, whose rebuilds nobody told here: reports with other sections tell that slides may have been made anew between them. Whether
		// a report holds a picture or names it goes by what the slides show (report_pictures.rs), so a picture counts by its name here. An edit
		// can change the report alone, or some slides with it: a slide that shows the same under its name as before is the same one.
		restored(deck_id, before, after) {
			const sections = ({ report }) => JSON.parse(JSON.stringify(report.sections, (key, value) => (key === 'base64' && typeof value === 'string' ? pictureName(value) : value)));
			const reported = () => before.report && after.report && !isDeepStrictEqual(sections(before), sections(after));
			settle(deck_id, () => (reported() ? sameSlides(before.deck.slides, after.deck.slides) : null));
		},
		// Called after each call that may have changed the deck: the comments go where an undo or a redo has brought what they are about, and the
		// renders of a revision that the deck no longer shows are cancelled now, not when the page asks for the new revision.
		changed(deck_id) {
			settle(deck_id);
			const review = reviews.get(deck_id);
			if (review?.snapshot) stale(review, review.snapshot);
		},
		// Ends the page server, its connections and the renders under way. Comment files being written are finished.
		close() {
			if (stopping.signal.aborted) return;
			stopping.abort();
			server?.close();
			server?.closeAllConnections();
		},
	};
}
