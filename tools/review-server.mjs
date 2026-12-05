// Review mode (experimental). A page on 127.0.0.1 shows each slide of an open deck as the core renders it, outlines the element under the
// pointer, and keeps the comments the user leaves on a slide, an element or a point for the assistant: list_review_comments and
// wait_for_review hand them over, update_review_comments records what the assistant did. Comments live in this process and, with
// --output-dir, in one JSON file per deck under aislide-review/; they never enter the presentation.
//
// Only this machine reaches the page and its data. The server listens on 127.0.0.1 and answers only requests whose Host names that
// address and its port, so that a page elsewhere cannot rebind a name of its own to it. Data goes only to requests that carry the token of
// the review URL, which a page of another origin cannot read, and a request that changes comments must also come from the page (Origin).
import { createServer } from 'node:http';
import { randomBytes, randomUUID, timingSafeEqual } from 'node:crypto';
import { lstat, mkdir, readFile, rename, unlink, writeFile } from 'node:fs/promises';
import { join } from 'node:path';

export const REVIEW_LIMITS = Object.freeze({ comments: 200, entries: 20, text: 2000, body_bytes: 64 * 1024, image_cache_bytes: 48 * 1048576, wait_seconds: 600, elements: 600 });
export const REVIEW_STATUSES = Object.freeze(['open', 'addressed', 'needs_user', 'resolved']);
// Rendered at the canvas size, as preview_presentation does by default. The core renders a few pages per request; a batch whose images do
// not fit the output limit is split until each page goes alone.
export const REVIEW_PREVIEW = Object.freeze({ layout: 'pages', format: 'png', max_dimension: 1280, max_output_bytes: 2 * 1048576 });
const PAGE_BATCH = 4;
// The copy of the document that renders and frames come from is let go after this long without use; the frames stay.
const SNAPSHOT_IDLE_MS = 30000;
const DECK_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
const COMMENT_ID = /^c[1-9][0-9]{0,5}$/;
const TOKEN_HEADER = 'x-aislide-review-token';
const ASSETS = new Map([['page.mjs', 'text/javascript; charset=utf-8'], ['page.css', 'text/css; charset=utf-8']]);
const SECURITY_HEADERS = {
	'Content-Security-Policy': "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'",
	'X-Content-Type-Options': 'nosniff',
	'Referrer-Policy': 'no-referrer',
	'Cross-Origin-Opener-Policy': 'same-origin',
	'Cross-Origin-Resource-Policy': 'same-origin',
	'X-Frame-Options': 'DENY',
	'Cache-Control': 'no-store',
};

export class ReviewError extends Error {
	constructor(status, message) {
		super(message);
		this.name = 'ReviewError';
		this.status = status;
	}
}

// One to REVIEW_LIMITS.text Unicode scalars, without control characters other than line breaks and tabs.
export function reviewText(value, what = 'Comment text') {
	if (typeof value !== 'string') throw new ReviewError(400, `${what} is required`);
	const text = value.replace(/\r\n?/g, '\n').replace(/[\u0000-\u0008\u000B-\u001F\u007F-\u009F]/g, '').trim();
	const length = Array.from(text).length;
	if (!length) throw new ReviewError(400, `${what} is empty`);
	if (length > REVIEW_LIMITS.text) throw new ReviewError(400, `${what} exceeds ${REVIEW_LIMITS.text} characters`);
	return text;
}

function clipped(value, limit) {
	const scalars = Array.from(String(value ?? '').replace(/\s+/g, ' ').trim());
	return scalars.length > limit ? `${scalars.slice(0, limit - 1).join('')}…` : scalars.join('');
}

function elementLabel(element) {
	if (element.type === 'text' || element.type === 'shape') return clipped(element.text, 60);
	if (element.type === 'table') return clipped((element.rows?.[0] ?? []).join(' / '), 60);
	if (element.type === 'picture') return clipped(element.alt, 60);
	return typeof element.title === 'string' ? clipped(element.title, 60) : '';
}

const round = value => Math.round(value * 100) / 100;

// The elements of a slide in drawing order with frames in canvas pixels. A group draws its children in its own view, scaled to its frame.
// Frames are not rotated, and hidden elements are left out.
export function slideElements(elements, limit = REVIEW_LIMITS.elements) {
	const flat = [];
	let truncated = false;
	const visit = (list, parent_id, origin, depth) => {
		for (const element of list ?? []) {
			if (element?.visual?.hidden) continue;
			if (flat.length >= limit) { truncated = true; return; }
			const frame = { x: origin.x + element.x * origin.sx, y: origin.y + element.y * origin.sy, width: element.width * origin.sx, height: element.height * origin.sy };
			flat.push({ id: element.id, type: element.type, parent_id, depth, x: round(frame.x), y: round(frame.y), width: round(frame.width), height: round(frame.height), label: elementLabel(element) });
			if (element.type === 'group' && element.view_width > 0 && element.view_height > 0) {
				visit(element.children, element.id, { x: frame.x, y: frame.y, sx: frame.width / element.view_width, sy: frame.height / element.view_height }, depth + 1);
			}
		}
	};
	visit(elements, null, { x: 0, y: 0, sx: 1, sy: 1 }, 0);
	return { elements: flat, truncated };
}

function deckLayout(document) {
	const { deck } = document;
	return {
		revision: document.revision, hash: document.hash, title: deck.title, width: deck.width, height: deck.height,
		slides: deck.slides.map((slide, index) => ({ index, id: slide.id, title: slide.title, ...slideElements(slide.elements) })),
	};
}

function elementPath(slide, element) {
	const byId = new Map(slide.elements.map(item => [item.id, item]));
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

// deck(deck_id) returns { summary(), document() } for an open deck and undefined otherwise; summary() is cheap, document() a copy.
// render(document, page_indices) renders pages with REVIEW_PREVIEW through the core.
export function createReviewService({ outputDirectory, deck, render, assetDirectory = new URL('./review/', import.meta.url) }) {
	const token = randomBytes(24).toString('base64url');
	const tokenBytes = Buffer.from(token);
	const reviews = new Map();
	const assetCache = new Map();
	const folder = outputDirectory ? join(outputDirectory, 'aislide-review') : undefined;
	let listening;
	let port;

	const openDeck = deck_id => {
		const value = deck(deck_id);
		if (!value) throw new ReviewError(404, 'This deck is not open; ask the assistant for a new review URL');
		return value;
	};
	const reviewOf = deck_id => {
		const review = reviews.get(deck_id);
		if (!review) throw new ReviewError(404, 'No review is open for this deck; call open_review first');
		return review;
	};

	function persist(review) {
		if (!folder) return;
		review.dirty = true;
		if (review.saving) return;
		review.saving = (async () => {
			try {
				while (review.dirty) {
					review.dirty = false;
					const value = { format: 'aislide.review', version: 1, deck_id: review.deck_id, title: review.title, updated_at: new Date().toISOString(),
						note: 'Comments left on the AISlide review page and the assistant\'s replies. They are not part of the presentation.', comments: review.comments };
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
	function changed(review) {
		review.version += 1;
		persist(review);
	}

	function touch(review, snapshot) {
		clearTimeout(snapshot.idle);
		snapshot.idle = setTimeout(() => { if (!review.renders.size && review.snapshot === snapshot) snapshot.document = null; }, SNAPSHOT_IDLE_MS);
		snapshot.idle.unref?.();
	}
	// The frames and the renders of one revision come from one copy of the document. A new revision drops the images of the old one.
	function snapshotOf(review, open, summary) {
		const key = `${summary.revision}:${summary.hash}`;
		let snapshot = review.snapshot;
		if (snapshot?.key !== key) {
			if (snapshot) clearTimeout(snapshot.idle);
			const document = open.document();
			snapshot = review.snapshot = { key, document, layout: deckLayout(document) };
			review.title = snapshot.layout.title;
			for (const [cacheKey, image] of review.images) {
				if (cacheKey.startsWith(`${key}|`)) continue;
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
	async function renderPages(review, snapshot, document, pages) {
		let result;
		try { result = await render(document, pages); }
		catch (error) {
			if (pages.length > 1 && /byte limit/i.test(error instanceof Error ? error.message : '')) {
				const half = Math.ceil(pages.length / 2);
				await renderPages(review, snapshot, document, pages.slice(0, half));
				await renderPages(review, snapshot, document, pages.slice(half));
				return;
			}
			throw error;
		}
		if (review.snapshot !== snapshot) return;
		for (const page of result.pages) {
			const image = result.images[page.image_index];
			keepImage(review, `${snapshot.key}|${page.page_index}`, { bytes: Buffer.from(image.base64, 'base64'), mime_type: image.mime_type, width: image.width, height: image.height });
		}
	}
	async function pageImage(deck_id, index, hash) {
		const review = reviewOf(deck_id);
		const open = openDeck(deck_id);
		const summary = open.summary();
		if (hash !== summary.hash) throw new ReviewError(409, 'The deck has changed; reload its state');
		if (!Number.isSafeInteger(index) || index < 0 || index >= summary.slide_count) throw new ReviewError(404, 'No such slide');
		const snapshot = snapshotOf(review, open, summary);
		const key = `${snapshot.key}|${index}`;
		if (!review.images.has(key)) {
			const start = index - index % PAGE_BATCH;
			const batch = `${snapshot.key}|${start}`;
			let rendering = review.renders.get(batch);
			if (!rendering) {
				const pages = Array.from({ length: Math.min(PAGE_BATCH, summary.slide_count - start) }, (_unused, offset) => start + offset);
				rendering = renderPages(review, snapshot, snapshot.document, pages).finally(() => { review.renders.delete(batch); touch(review, snapshot); });
				review.renders.set(batch, rendering);
			}
			await rendering;
		}
		const image = review.images.get(key);
		if (!image) throw new ReviewError(409, 'The deck has changed; reload its state');
		return image;
	}

	function pageState(review, open) {
		const summary = open.summary();
		return {
			deck_id: review.deck_id, title: summary.title, revision: summary.revision, hash: summary.hash, width: summary.width, height: summary.height,
			slide_count: summary.slide_count, comments_version: review.version, counts: counts(review.comments), ai_waiting: review.waiters.size > 0,
			pending: Boolean(review.pending), saved_to: folder ? join(folder, `${review.deck_id}.json`) : null, save_error: review.save_error,
		};
	}

	// What the assistant reads about a comment: where it is now, and the thread.
	function forAssistant(comment, slides) {
		const slide = slides.get(comment.slide_id);
		const element = comment.element_id && slide ? slide.elements.find(item => item.id === comment.element_id) : undefined;
		return {
			id: comment.id, number: comment.number, status: comment.status,
			slide_id: comment.slide_id, slide_index: slide ? slide.index : null, slide_title: slide ? slide.title : comment.slide_title, slide_exists: Boolean(slide),
			target: comment.element_id ? 'element' : comment.point ? 'point' : 'slide',
			...(comment.element_id ? { element: { id: comment.element_id, path: comment.element_path, type: comment.element_type, label: comment.element_label, exists: Boolean(element),
				frame: element ? { x: element.x, y: element.y, width: element.width, height: element.height } : null } } : {}),
			...(comment.point ? { point: comment.point } : {}),
			thread: comment.thread,
			created_revision: comment.created_revision,
			...(comment.addressed_revision === null ? {} : { addressed_revision: comment.addressed_revision }),
		};
	}
	// take: the assistant reads the comments now (list_review_comments, wait_for_review). Open ones are then marked seen, and a sending
	// from the page that waited for the assistant counts as delivered.
	function listing(review, open, status, slideId, take) {
		const summary = open.summary();
		const snapshot = snapshotOf(review, open, summary);
		const slides = new Map(snapshot.layout.slides.map(slide => [slide.id, slide]));
		const selected = review.comments.filter(comment => (status === 'all' || comment.status === status) && (!slideId || comment.slide_id === slideId));
		const now = new Date().toISOString();
		let seen = false;
		for (const comment of take ? selected : []) {
			if (comment.status === 'open' && !comment.seen_at) { comment.seen_at = now; seen = true; }
		}
		let submission = null;
		if (take && (status === 'open' || status === 'all') && review.pending) {
			submission = { id: review.pending.id, at: review.pending.at, comment_count: review.pending.comment_ids.length };
			review.pending = null;
			seen = true;
		}
		if (seen) changed(review);
		return {
			deck_id: review.deck_id, revision: summary.revision, hash: summary.hash, counts: counts(review.comments),
			...(submission ? { submission } : {}),
			comments: selected.map(comment => forAssistant(comment, slides)),
		};
	}

	function appendEntry(comment, entry) {
		comment.thread.push(entry);
		// The first request stays; the oldest replies after it give way.
		while (comment.thread.length > REVIEW_LIMITS.entries) comment.thread.splice(1, 1);
	}

	function createComment(review, open, body) {
		only(body, ['slide_id', 'element_id', 'point', 'text']);
		if (review.comments.length >= REVIEW_LIMITS.comments) throw new ReviewError(409, `At most ${REVIEW_LIMITS.comments} comments per deck; delete finished ones first`);
		const text = reviewText(body.text);
		const summary = open.summary();
		const snapshot = snapshotOf(review, open, summary);
		const slide = snapshot.layout.slides.find(item => item.id === body.slide_id);
		if (!slide) throw new ReviewError(400, 'Unknown slide; reload the page');
		let element = null;
		if (body.element_id !== undefined && body.element_id !== null) {
			element = slide.elements.find(item => item.id === body.element_id);
			if (!element) throw new ReviewError(400, 'Unknown element; reload the page');
		}
		let point = null;
		if (body.point !== undefined && body.point !== null) {
			const { x, y } = only(body.point, ['x', 'y']);
			if (![x, y].every(Number.isFinite) || x < 0 || y < 0 || x > snapshot.layout.width || y > snapshot.layout.height) throw new ReviewError(400, 'The point is outside the slide');
			point = { x: Math.round(x * 10) / 10, y: Math.round(y * 10) / 10 };
		}
		const now = new Date().toISOString();
		const number = review.next_number;
		review.next_number += 1;
		const comment = {
			id: `c${number}`, number, status: 'open', slide_id: slide.id, slide_title: slide.title,
			element_id: element?.id ?? null, element_path: element ? elementPath(slide, element) : [], element_type: element?.type ?? null, element_label: element?.label ?? null,
			point, thread: [{ author: 'user', text, at: now, revision: summary.revision }],
			created_at: now, updated_at: now, created_revision: summary.revision, sent_at: null, seen_at: null, addressed_revision: null,
		};
		review.comments.push(comment);
		changed(review);
		return comment;
	}

	function userAction(review, open, id, body) {
		only(body, ['action', 'text']);
		const index = review.comments.findIndex(comment => comment.id === id);
		if (index < 0) throw new ReviewError(404, 'Unknown comment');
		const comment = review.comments[index];
		const now = new Date().toISOString();
		const reset = () => { comment.status = 'open'; comment.sent_at = null; comment.seen_at = null; };
		switch (body.action) {
			case 'edit': {
				if (comment.status !== 'open') throw new ReviewError(409, 'Only an open comment can be edited; reopen it with a reply instead');
				const text = reviewText(body.text);
				const last = comment.thread.at(-1);
				if (last.author === 'user') Object.assign(last, { text, at: now });
				else appendEntry(comment, { author: 'user', text, at: now, revision: open.summary().revision });
				reset();
				break;
			}
			case 'reopen': {
				if (comment.status === 'open') throw new ReviewError(409, 'The comment is already open');
				if (body.text !== undefined && body.text !== null && body.text !== '') appendEntry(comment, { author: 'user', text: reviewText(body.text, 'Reply'), at: now, revision: open.summary().revision });
				reset();
				break;
			}
			case 'resolve':
				if (comment.status === 'resolved') throw new ReviewError(409, 'The comment is already resolved');
				comment.status = 'resolved';
				break;
			case 'delete':
				review.comments.splice(index, 1);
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
		review.pending = { id: review.submissions, at: now, comment_ids: opened.map(comment => comment.id) };
		changed(review);
		const waiting = review.waiters.size > 0;
		if (waiting) {
			const result = deliver(review, open);
			for (const waiter of [...review.waiters]) waiter.done(result);
		}
		return { submission: { id: review.submissions, at: now, comment_count: opened.length }, delivered: waiting };
	}

	// A body over the limit is read to its end and dropped before the refusal goes out: a connection closed on unread data can lose the
	// answer. One far beyond the limit ends the connection.
	function readBody(request) {
		return new Promise((resolve, reject) => {
			const chunks = [];
			let size = 0;
			request.on('data', chunk => {
				size += chunk.length;
				if (size > REVIEW_LIMITS.body_bytes * 16) { request.destroy(); return; }
				if (size <= REVIEW_LIMITS.body_bytes) chunks.push(chunk);
			});
			request.on('end', () => {
				if (size > REVIEW_LIMITS.body_bytes) { reject(new ReviewError(413, 'The request is too large')); return; }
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
			if (route === '') return sendJson(response, 200, pageState(review, openDeck(deck_id)));
			if (route === '/layout') {
				const open = openDeck(deck_id);
				return sendJson(response, 200, snapshotOf(review, open, open.summary()).layout);
			}
			if (route === '/comments') return sendJson(response, 200, { version: review.version, comments: review.comments });
			const page = /^\/pages\/(\d{1,5})$/.exec(route);
			if (page) {
				const image = await pageImage(deck_id, Number(page[1]), url.searchParams.get('hash'));
				return send(response, 200, image.bytes, image.mime_type);
			}
		}
		if (request.method === 'POST') {
			const body = await readBody(request);
			const open = openDeck(deck_id);
			if (route === '/comments') return sendJson(response, 201, { version: review.version, comment: createComment(review, open, body) });
			const comment = /^\/comments\/([^/]+)$/.exec(route);
			if (comment && COMMENT_ID.test(comment[1])) return sendJson(response, 200, { version: review.version, comment: userAction(review, open, comment[1], body) });
			if (route === '/submit') { only(body, []); return sendJson(response, 200, { version: review.version, ...submit(review, open) }); }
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
			if (!response.headersSent) sendJson(response, status, { error: message });
			else response.destroy();
		}
	}

	function listen() {
		listening ??= new Promise((resolve, reject) => {
			const server = createServer((request, response) => { void handle(request, response); });
			server.requestTimeout = 60000;
			server.headersTimeout = 10000;
			// The page never keeps this process alive: it ends with its MCP connection.
			server.on('connection', socket => socket.unref());
			server.once('error', error => { listening = undefined; reject(error); });
			server.listen(0, '127.0.0.1', () => {
				server.unref();
				port = server.address().port;
				resolve(port);
			});
		});
		return listening;
	}

	function ensure(deck_id) {
		let review = reviews.get(deck_id);
		if (!review) {
			review = { deck_id, title: '', comments: [], version: 0, next_number: 1, submissions: 0, pending: null, waiters: new Set(),
				snapshot: null, images: new Map(), image_bytes: 0, renders: new Map(), saving: null, dirty: false, save_error: null };
			reviews.set(deck_id, review);
		}
		return review;
	}

	return {
		async open(deck_id) {
			const open = openDeck(deck_id);
			await listen();
			const created = !reviews.has(deck_id);
			const review = ensure(deck_id);
			const summary = open.summary();
			review.title = summary.title;
			if (created) persist(review);
			return { deck_id, url: `http://127.0.0.1:${port}/review/${deck_id}#token=${token}`, ...pageState(review, open) };
		},
		list(deck_id, { status = 'open', slide_id } = {}) {
			return listing(reviewOf(deck_id), openDeck(deck_id), status, slide_id, true);
		},
		update(deck_id, updates) {
			const review = reviewOf(deck_id);
			const open = openDeck(deck_id);
			const ids = new Set();
			const targets = updates.map(update => {
				if (ids.has(update.comment_id)) throw new ReviewError(400, `Comment ${update.comment_id} appears twice`);
				ids.add(update.comment_id);
				const comment = review.comments.find(item => item.id === update.comment_id);
				if (!comment) throw new ReviewError(404, `Unknown comment ${update.comment_id}; read them with list_review_comments`);
				if (comment.status === 'resolved') throw new ReviewError(409, `Comment ${update.comment_id} is resolved; the user closed it`);
				if (!['addressed', 'needs_user'].includes(update.status)) throw new ReviewError(400, 'status is addressed or needs_user');
				return { comment, status: update.status, note: reviewText(update.note, 'note') };
			});
			const { revision } = open.summary();
			const now = new Date().toISOString();
			for (const { comment, status, note } of targets) {
				appendEntry(comment, { author: 'assistant', text: note, at: now, revision });
				comment.status = status;
				if (status === 'addressed') comment.addressed_revision = revision;
				comment.updated_at = now;
			}
			changed(review);
			const result = listing(review, open, 'all', undefined, false);
			return { deck_id, revision, updated: targets.length, counts: result.counts, comments: result.comments.filter(comment => ids.has(comment.id)) };
		},
		wait(deck_id, { timeoutMs, signal }) {
			const review = reviewOf(deck_id);
			const open = openDeck(deck_id);
			if (review.pending) return Promise.resolve(deliver(review, open));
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
					const summary = deck(deck_id)?.summary();
					if (!summary) { waiter.fail(new Error('The deck was closed')); return; }
					waiter.done({ submitted: false, timed_out: true, waited_seconds: Math.round((performance.now() - started) / 1000), deck_id, revision: summary.revision, hash: summary.hash, counts: counts(review.comments) });
				}, timeoutMs);
				signal?.addEventListener('abort', onAbort, { once: true });
				review.waiters.add(waiter);
			});
		},
		forget(deck_id) {
			const review = reviews.get(deck_id);
			if (!review) return;
			reviews.delete(deck_id);
			if (review.snapshot) clearTimeout(review.snapshot.idle);
			for (const waiter of [...review.waiters]) waiter.fail(new Error('The deck was closed'));
		},
	};
}
