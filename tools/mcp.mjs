import { McpServer } from '@modelcontextprotocol/sdk/server/mcp.js';
import { StdioServerTransport } from '@modelcontextprotocol/sdk/server/stdio.js';
import { ErrorCode, ListToolsRequestSchema } from '@modelcontextprotocol/sdk/types.js';
import { z } from 'zod';
import { randomUUID, createHash } from 'node:crypto';
import { spawn } from 'node:child_process';
import { parseArgs } from 'node:util';
import { AsyncLocalStorage } from 'node:async_hooks';
import { mkdir, readFile, realpath, lstat } from 'node:fs/promises';
import { availableParallelism } from 'node:os';
import { basename, dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { requestCore as runCore, coreConcurrency, MAX_REQUEST_BYTES } from './core-client.mjs';
import { CAPACITY_PROFILES, FONT_LIMITS } from '../packages/client/index.mjs';
import { publishNewFile, publishNewBundle, BundlePublicationError, validatePlainFilename, validatePlainStem, normalizePlainFilename } from './atomic-output.mjs';
import { AislideClient } from '../packages/client/index.mjs';
import { McpAssets } from './mcp-assets.mjs';
import { searchLucideIcons, resolveLucideIcon } from './lucide-search.mjs';
import { changedGuidedInput, guidedChangeNames } from './guided-changes.mjs';
import { publishedSchema, seldom, askableNames, onRequest, help } from './tool-schemas.mjs';
import { createIconNames, iconSchemas, catalogIcon, catalogPicture, withExampleIcons, pictureOnly, guidedNotes, iconSvg, iconLabel } from './icon-names.mjs';
import { answerFor, removedTools } from './removed-tools.mjs';
import { createReviewService, ATTACHMENT_ID, REVIEW_ATTACHMENTS, REVIEW_LIMITS, REVIEW_PREVIEW, PART_SAMPLE_PREVIEW } from './review-server.mjs';

// The commit of this file's checkout, asked of git when the server starts and read where a delivery records it. The server does not
// wait for git before it answers its client (about 0.1 s of every start); the answer is of the same moment either way.
function resolveMcpGitCommit() {
	const envCommit = process.env.AISLIDE_GIT_COMMIT?.trim();
	if (envCommit && (/^[0-9a-fA-F]{7,40}$/.test(envCommit) || envCommit === 'unknown')) return Promise.resolve(envCommit.toLowerCase());
	return new Promise(done => {
		let out = '';
		const finish = commit => done(/^[0-9a-fA-F]{7,40}$/.test(commit) ? commit.toLowerCase() : 'unknown');
		try {
			// Nothing of the child touches the standard streams of the server, which carry the MCP messages.
			const child = spawn('git', ['rev-parse', '--short', 'HEAD'], { cwd: dirname(fileURLToPath(import.meta.url)), timeout: 2000, stdio: ['ignore', 'pipe', 'ignore'] });
			child.stdout.setEncoding('utf8');
			child.stdout.on('data', chunk => { if (out.length < 256) out += chunk; });
			child.once('error', () => finish(''));
			child.once('close', code => finish(code === 0 ? out.trim() : ''));
			// A server that ends first does not wait for git.
			child.unref();
			child.stdout.unref?.();
		} catch { finish(''); }
	});
}
const mcpGitCommitRead = resolveMcpGitCommit();
const MAX_EXPOSED_COMPACT_TOOLS = 4;
// Open decks stay in memory until close_deck; every tool that adds one checks the same limit through assertDeckCapacity.
const MAX_OPEN_DECKS = 8;
const serverInfo = { name: 'aislide', version: '0.1.0' };
const { values: args } = parseArgs({ options: { 'output-dir': { type: 'string' }, 'tool-profile': { type: 'string', default: 'compact' }, 'asset-dir': { type: 'string', multiple: true, default: [] }, 'layout-patterns': { type: 'string', default: 'off' }, 'busy-timeout-ms': { type: 'string', default: '30000' }, 'proposal-mode': { type: 'string', default: 'off' }, 'core-concurrency': { type: 'string', default: 'auto' }, 'review-mode': { type: 'string', default: 'off' } }, allowPositionals: false });
const toolProfile = z.enum(['compact', 'full']).parse(args['tool-profile']);
const busyTimeoutMs = z.coerce.number().int().min(0).max(300000).parse(args['busy-timeout-ms']);
// How many core processes run at once: calls for different decks, calls that address no deck, and the independent requests of one call.
// auto takes half of the processors, four at most; 1 runs one request at a time, as before the option existed.
const coreConcurrencyLimit = coreConcurrency(args['core-concurrency'] === 'auto' ? Math.max(1, Math.min(4, Math.floor(availableParallelism() / 2))) : z.coerce.number().int().min(1).max(8).parse(args['core-concurrency']));
const layoutPatternsAtStartup = z.enum(['on', 'off']).parse(args['layout-patterns']) === 'on';
// The flag only sets the initial state; set_layout_patterns changes it for this process until restart.
const layoutPatterns = { enabled: layoutPatternsAtStartup, source: 'startup' };
const layoutPatternInstruction = ' Before placing body content on a new slide, choose a pattern with layout_patterns by information relationship and use its resolved slot frames unchanged, unless the user asks for free placement, no layout patterns or an existing template.';
const proposalModeAtStartup = z.enum(['on', 'off']).parse(args['proposal-mode']) === 'on';
// The flag only sets the initial state; set_proposal_mode changes it for this process until restart.
const proposalMode = { enabled: proposalModeAtStartup, source: 'startup' };
const proposalModeInstruction = ' Proposal mode is on: before creating a new deck, write a brief from the user\'s instruction and call propose_presentation; show the user the outlines, the visual of each slide with its alternatives and the information to supply, and ask the questions marked for the user; then call accept_proposal with their choice and pass the plan_id it returns to the tool that creates the deck. Editing an existing deck needs no proposal. The user can turn the mode off.';
// While the mode is on these are part of the initial tool list, like the common tools.
const proposalModeTools = new Set(['propose_presentation', 'accept_proposal', 'set_proposal_mode']);
// Review mode (experimental) is set at startup only: it opens a page on 127.0.0.1 (tools/review-server.mjs), which is the operator's
// decision, not the assistant's.
const reviewModeAtStartup = z.enum(['on', 'off']).parse(args['review-mode']) === 'on';
const reviewModeInstruction = ' Review mode is on: after you build a deck or change it substantially, call open_review and give the user its URL; there the user comments on the whole deck, slides, elements or points. When the user asks you to apply the comments, call list_review_comments; when they will press Send to AI on the page instead, call wait_for_review, which returns finished once they press Finish review: then stop waiting. Edit the deck with the usual tools, then record each comment with update_review_comments. A request can carry images that the user attached: the read shows them once; register_review_attachments makes one an asset for the deck.';
// While the mode is on these are part of the initial tool list. They hold no deck lock: a wait for the page must not hold up edits.
const reviewModeTools = new Set(['open_review', 'list_review_comments', 'update_review_comments', 'wait_for_review', 'get_review_attachments', 'register_review_attachments']);
const visualSelectionInstruction = 'Prefer explanatory visuals by default: diagrams, charts, parts and meaningful icons; vary by relation, never force decoration. Explicit user exclusions override this default.';
// A client that defers its tools shows the first words of the initialization text only. So the tool that gives a whole deck one design comes
// first, after the choice of photos that it needs, then the default for the visuals with its relationship targets, and the rules of the calls after them.
const newDeckInstruction = 'New deck: first choose photos that fit it (preset_photos), own ones or none, then compile_report with a design_preset. ';
const refineInstruction = ' Then refine single slides with apply_operations: managed parts (part_catalog, add_part), native charts and tables, not drawings of them from rectangles; colors by theme name such as @accent1. Look at every slide with preview_presentation, act on its preflight and design_advice, then finalize_presentation.';
const visualDefaultInstruction = 'Prefer explanatory visuals by default; vary by relation, never force decoration. Relations, boundaries, handoffs: diagram/custom, flow/swimlane, correlation/c4-container (part_catalog), not lists. Explicit user exclusions override this default. Photos set a mood, prove nothing; fetch or generate one only with consent.';
const server = new McpServer(serverInfo, { instructions: newDeckInstruction + visualDefaultInstruction + refineInstruction + ' Serialize core-backed AISlide calls per deck (FIFO wait; no auto-retry). Use apply_operations for bounded cross-slide content, notes, table headers and accessibility edits under revision/hash guards. Discover advanced tools as needed. For layers, evidence readings or activity-to-outcome mappings use recommend_recipes, preview_recipe and apply_recipe with returned base/candidate hashes on new empty slides; recipes choose their own layout and do not verify facts. Register assets once; pass asset_id, icons by name, never model-generated base64. Resume with list_decks/get_deck_summary; at most ' + MAX_OPEN_DECKS + ' decks stay open. Check required images, page scope and exported files; disclose substitutions and unmet requirements. Existing slides and approved ledgers keep their scope.' + (layoutPatternsAtStartup ? layoutPatternInstruction : '') + (proposalModeAtStartup ? proposalModeInstruction : '') + (reviewModeAtStartup ? reviewModeInstruction : '') });
const assets = await McpAssets.create(args['asset-dir']);
let outputDirectory;
if (args['output-dir']) {
	await mkdir(resolve(args['output-dir']), { recursive: true });
	outputDirectory = await realpath(resolve(args['output-dir']));
}
const decks = new Map();
const deckActivity = new Map();
const sources = new Map();
const revisionCandidates = new Map();
const toolDefinitions = [];
// The tools that get_tool_schema has added to the list, oldest first, and whether with their complete schema.
const loadedTools = new Map();
const compactTools = new Set(['discover_tools', 'get_tool_schema', 'list_decks', 'get_deck_summary', 'compile_report', 'create_presentation', 'edit_slides', 'apply_operations', 'preview_presentation', 'finalize_presentation', 'register_asset']);
const availableTool = tool => tool.name !== 'layout_patterns' || layoutPatterns.enabled;
const alwaysPublished = name => compactTools.has(name) || (name === 'layout_patterns' && layoutPatterns.enabled) || (proposalMode.enabled && proposalModeTools.has(name)) || (reviewModeAtStartup && reviewModeTools.has(name));
const loadedNow = name => toolProfile === 'full' || alwaysPublished(name) || loadedTools.has(name);
const nestedAssetTools = new Set(['apply_operations', 'create_graph', 'transform_graph', 'layout_graph', 'apply_graph', 'create_part', 'create_guided_presentation', 'validate_guided_presentation', 'preview_slide_revision', 'preview_recipe', 'apply_recipe', 'compile_report']);
const candidateLifetimeMs = 10 * 60 * 1000;
const coreTimings = new AsyncLocalStorage();
// A tool call, as requestCore knows it: the time it spends in the core, and how its requests are named and ordered in the queues of the
// core lanes.
const callTiming = (tool, readOnly) => ({ tool, readOnly, started: performance.now(), core_calls: 0, core_roundtrip_ms: 0, slots: [], in_core: [] });
// The server reads a deck through the getters of its session that do not copy it (revision, hash, slideCount, getSummary and view, the
// session's own document), and its sessions answer a change with that document: a copy of a deck with pictures takes tens of
// milliseconds, and nothing here changes a document in place. `document`, the copying getter, is for code that does.
const client = new AislideClient(requestCore, { copyResults: false });
// The review page renders the document of the revision it shows through the same core lanes as the tools. It neither takes nor waits for a deck
// lock, so the assistant's edits never wait for the page; a page that asks during an edit sees the revision before it. Each render takes
// the lanes as a read-only call of its own, which a busy reply names review_page: it is never a request of the tool call that opened the
// review, nor waits for the other renders of the page as requests of one call do.
const review = reviewModeAtStartup ? createReviewService({
	outputDirectory,
	deck: deck_id => {
		const state = decks.get(deck_id);
		return state && { summary: () => state.getSummary({ limit: 0 }), document: () => state.view };
	},
	render: (document, page_indices, signal) => coreTimings.run(callTiming('review_page', true), () => requestCore({ op: 'preview_presentation', document, options: { ...REVIEW_PREVIEW, page_indices } }, { signal })),
	// The gallery of part presets that the user attaches to a request. A sample draws the synthetic example of a preset, one page each, on a
	// document of its own that no tool sees and that is dropped once drawn; like a page of the deck, it takes the lanes as review_page.
	parts: {
		catalog: signal => coreTimings.run(callTiming('review_page', true), () => client.partCatalog({ signal })),
		render: (presets, signal) => coreTimings.run(callTiming('review_page', true), async () => {
			const slides = presets.map((preset, index) => ({ id: `sample-${index + 1}`, title: preset.name, background: '@lt1', notes: '', elements: [] }));
			const session = await client.createDocument({ id: `review-samples-${randomUUID()}`, deck: { version: 1, title: 'Part samples', width: 1280, height: 720, slides } }, { signal });
			await session.applyOperations(presets.map((preset, index) => ({ op: 'add_part', slide_id: slides[index].id, id: 'part', spec: preset.example })), { signal });
			return requestCore({ op: 'preview_presentation', document: session.view, options: { ...PART_SAMPLE_PREVIEW, page_indices: slides.map((_, index) => index) } }, { signal });
		}),
	},
}) : undefined;
// The review ends with the connection. The stdio transport does not watch for the end of stdin, which is all that a client that goes
// away leaves; without this, a render under way, or a page that keeps asking for images, would keep this process running.
if (review) for (const event of ['end', 'close']) process.stdin.once(event, () => review.close());
const imageResult = Symbol('imageResult');
const MAX_QUEUED_CALLS = 32;
// Names that a client may still call though they are no tools of this server, and what it is told. A session switches layout_patterns on and off.
const layoutPatternsOff = 'Layout patterns are off for this session; call set_layout_patterns with mode on to enable them';
const insteadOf = name => name === 'layout_patterns' && !layoutPatterns.enabled ? layoutPatternsOff : notTools.get(name);
const notTools = new Map([...Object.keys(removedTools).map(name => [name, answerFor(name)]),
	...(reviewModeAtStartup ? [] : [...reviewModeTools].map(name => [name, `${name} belongs to review mode, which is off: the user has to start this server with --review-mode on.`]))]);
const LIGHTWEIGHT_NO_LOCK_TOOLS = new Set(['get_deck', 'get_deck_summary', 'list_decks', 'get_session_recovery', 'list_assets', 'discover_tools', 'get_tool_schema', 'capacity_profiles', 'layout_patterns', 'set_layout_patterns', 'set_proposal_mode', 'design_tokens', 'get_graph', ...[...reviewModeTools].filter(name => name !== 'register_review_attachments')]);
// register_review_attachments adds to the asset registry like register_asset, and holds no deck lock like the other review tools.
const ASSET_LOCK_TOOLS = new Set(['register_asset', 'register_assets', 'prepare_assets', 'close_asset', 'register_review_attachments']);

class BusyTimeoutError extends Error {
	constructor({ scope, deck_id, active_tool, active_read_only, queued_count, waited_ms }) {
		const subject = scope === 'assets' ? 'Asset registry' : scope.startsWith('core:') ? 'Core' : 'Document';
		super(`${subject} is busy`);
		this.name = 'BusyTimeoutError';
		this.subject = subject;
		this.scope = scope;
		this.deck_id = deck_id;
		this.active_tool = active_tool;
		this.active_read_only = active_read_only;
		this.queued_count = queued_count;
		this.waited_ms = waited_ms;
	}
}

// A scope admits calls in arrival order up to its capacity. A deck and the asset registry hold one call at a time. A core lane holds as
// many units as the core client runs requests at once: a request takes one unit, or all of them when it has to run alone.
// `active` is the holder that has held the scope longest; busy replies and deck summaries name it.
const scopeLocks = new Map();
function getScopeLock(key, capacity) {
	let lock = scopeLocks.get(key);
	if (!lock) { lock = { capacity, used: 0, holders: [], queue: [], get active() { return this.holders[0] ?? null; } }; scopeLocks.set(key, lock); }
	return lock;
}
function hasActiveMutation() {
	for (const lock of scopeLocks.values()) {
		if (lock.holders.some(holder => !holder.readOnly)) return true;
	}
	return [...reservedSlots.values()].some(count => count > 0);
}
// Starts the waiting calls that fit, from the head of the queue. The first one that does not fit stops the rest, so a call that needs
// the whole scope is not overtaken by smaller ones that arrived after it. A place given back (`released`) that would go to another
// request of the same call goes in the next turn of the event loop instead: a call that has failed has cancelled that request by then
// (sendTogether), and a cancelled request leaves the queue rather than starting work whose result nobody reads. Until then the queue
// waits, and a request that arrives meanwhile queues behind it.
function admitQueued(key, lock, released) {
	while (lock.queue.length && lock.used + lock.queue[0].holder.units <= lock.capacity) {
		if (released?.owner && lock.queue[0].holder.owner === released.owner) {
			setImmediate(() => { if (scopeLocks.get(key) === lock) admitQueued(key, lock); });
			return;
		}
		const next = lock.queue.shift();
		lock.holders.push(next.holder);
		lock.used += next.holder.units;
		next.wake();
	}
	if (!lock.holders.length && !lock.queue.length) scopeLocks.delete(key);
}
function releaseScopeLock(key, holder) {
	const lock = scopeLocks.get(key);
	const index = lock ? lock.holders.indexOf(holder) : -1;
	if (index < 0) return;
	lock.holders.splice(index, 1);
	lock.used -= holder.units;
	admitQueued(key, lock, holder);
}
// Whether a call that asks for the scope now starts at once: its units fit, and no call that arrived before it still waits.
function scopeHasRoom(key, units) {
	const lock = scopeLocks.get(key);
	return !lock || !lock.queue.length && lock.used + Math.min(units, lock.capacity) <= lock.capacity;
}
// `after`, for a request whose call already has requests in the scope, settles once they have ended (requestCore).
async function acquireScopeLock(key, { toolName, readOnly, signal, timeoutMs, owner, units = 1, capacity = 1, onQueued, after }) {
	if (signal?.aborted) throw new Error('Operation cancelled');
	const lock = getScopeLock(key, capacity);
	const holder = { toolName, readOnly, owner, units: Math.min(units, lock.capacity), startedAt: performance.now() };
	// A call that fits still waits behind the calls that arrived before it.
	if (scopeHasRoom(key, units)) {
		lock.holders.push(holder);
		lock.used += holder.units;
		return () => releaseScopeLock(key, holder);
	}
	const deck_id = key.startsWith('deck:') ? key.slice(5) : undefined;
	// While a place passes to the next request of the same call (admitQueued), the queue waits with no holder: the reply then names the
	// request that the place goes to.
	const busy = waited_ms => {
		const active = lock.active ?? lock.queue[0]?.holder;
		return new BusyTimeoutError({ scope: key, deck_id, active_tool: active?.toolName ?? 'unknown', active_read_only: active?.readOnly ?? false, queued_count: lock.queue.length, waited_ms });
	};
	// A request whose call has earlier requests in the scope is not refused because of them: it takes its place in the queue now, so
	// that calls arriving later do not overtake it, and its wait counts against the timeout only once they have ended. A server that
	// does not wait refuses it only if it has not started by then.
	if (lock.queue.length >= MAX_QUEUED_CALLS || timeoutMs <= 0 && !after) throw busy(0);
	// The caller hears that it has to wait before the wait begins, so that it can let go of what it need not hold meanwhile.
	onQueued?.();
	await new Promise((resolve, reject) => {
		let waiting = true;
		let started;
		let timer;
		const entry = {
			holder,
			wake: () => { cleanup(); resolve(); },
		};
		const remove = () => {
			const idx = lock.queue.indexOf(entry);
			if (idx < 0) return;
			lock.queue.splice(idx, 1);
			// A call that gave up at the head of the queue no longer holds back the calls behind it.
			admitQueued(key, lock);
		};
		const cleanup = () => {
			waiting = false;
			clearTimeout(timer);
			signal?.removeEventListener('abort', onAbort);
		};
		const onAbort = () => {
			cleanup();
			remove();
			reject(new Error('Operation cancelled'));
		};
		const expire = () => {
			cleanup();
			remove();
			reject(busy(Math.round(performance.now() - started)));
		};
		const startClock = () => {
			if (!waiting) return;
			started = performance.now();
			if (timeoutMs <= 0) { expire(); return; }
			timer = setTimeout(expire, timeoutMs);
			timer.unref?.();
		};
		signal?.addEventListener('abort', onAbort, { once: true });
		lock.queue.push(entry);
		// The clock of a request that waited for its own call starts in the next turn of the event loop, by when a place that the call gave
		// back has gone to the next request (admitQueued).
		if (after) after.then(() => setImmediate(startClock)); else startClock();
	});
	if (signal?.aborted) {
		releaseScopeLock(key, holder);
		throw new Error('Operation cancelled');
	}
	return () => releaseScopeLock(key, holder);
}
function lockKeysForTool(name, input) {
	if (LIGHTWEIGHT_NO_LOCK_TOOLS.has(name)) return [];
	if (ASSET_LOCK_TOOLS.has(name)) return ['assets'];
	const keys = [];
	if (typeof input?.deck_id === 'string' && input.deck_id) keys.push(`deck:${input.deck_id}`);
	if (name === 'import_slides' && typeof input?.source_deck_id === 'string' && input.source_deck_id) keys.push(`deck:${input.source_deck_id}`);
	return [...new Set(keys)].sort();
}
async function acquireToolLocks(name, input, { readOnly, signal, timeoutMs, owner }) {
	const keys = lockKeysForTool(name, input);
	const releases = [];
	try {
		for (const key of keys) {
			releases.push(await acquireScopeLock(key, { toolName: name, readOnly, signal, timeoutMs, owner }));
		}
	} catch (error) {
		for (const release of releases.reverse()) release();
		throw error;
	}
	return () => { for (const release of releases.reverse()) release(); };
}
const handle = z.string().uuid();
// Where a picture goes in, a preset photo of the core stands by its name in the place of a handle.
const PHOTO = 'photo:';
const PICTURE_HANDLE = /^(photo:[a-z0-9-]{1,48}|[0-9a-f-]{36})$/;
const pictureHandle = z.string().regex(PICTURE_HANDLE, 'An asset_id is a handle from register_asset, or a preset photo such as photo:meeting (preset_photos lists them)');
const shortText = z.string().max(120);
const detailSchema = z.enum(['summary', 'full']).describe('Response detail level; defaults to summary across all tool profiles.').optional();
const querySearchDescription = ' query splits on whitespace and matches items containing all terms as case-insensitive substrings in any order.';
const catalogPage = { query: z.string().max(160).describe('Whitespace-separated terms matched as case-insensitive substrings in any order.').optional(), offset: z.number().int().min(0).max(2048).optional(), limit: z.number().int().min(1).max(50).optional(), detail: detailSchema };
const fontBase64 = z.string().max(Math.ceil(FONT_LIMITS.face_bytes / 3) * 4);
const capacityProfileSchema = z.enum(['legacy', 'standard', 'large']);
const archiveBase64 = z.string().max(Math.ceil(CAPACITY_PROFILES.large.archive_bytes / 3) * 4);
const chartKinds = z.enum(['column', 'bar', 'line', 'pie', 'doughnut', 'area', 'scatter', 'stacked_column', 'stacked_bar', 'percent_stacked_column', 'percent_stacked_bar', 'combo', 'bubble', 'radar', 'radar_filled', 'column3d', 'bar3d', 'pie3d', 'funnel', 'waterfall', 'histogram', 'box_whisker', 'treemap', 'sunburst']);
const colorSchema = z.string().regex(/^(?:[0-9a-fA-F]{6}|@(dk1|lt1|dk2|lt2|accent[1-6]|hlink|folHlink))$/);
const numeric = z.number().min(-1e15).max(1e15);
const optional = (schema) => schema.nullable().optional();
const axisSchema = z.object({ min: optional(numeric), max: optional(numeric), major_unit: optional(numeric.positive()), minor_unit: optional(numeric.positive()), log_base: optional(z.number().min(2).max(1000)), reverse: z.boolean().optional().describe('Leave it out for the usual order, in which horizontal bars begin at the top; false begins them at the bottom'), number_format: optional(z.string().max(100)), label_position: optional(z.enum(['next_to', 'low', 'high', 'hidden']).describe('Tick label placement; low keeps bar category labels at the plot edge when values cross zero')) }).strict();
const labelsSchema = z.object({ show_value: z.boolean().optional(), show_category_name: z.boolean().optional(), show_series_name: z.boolean().optional(), show_percent: z.boolean().optional(), position: optional(z.enum(['center', 'inside_end', 'outside_end', 'best_fit'])), number_format: optional(z.string().max(100)) }).strict();
const histogramOptionsSchema = z.object({ samples: z.array(numeric).min(1).max(4096), binning: z.discriminatedUnion('rule', [z.object({ rule: z.literal('count'), count: z.number().int().min(1).max(128) }).strict(), z.object({ rule: z.literal('width'), width: numeric.positive() }).strict()]), interval_closed: z.enum(['left', 'right']), underflow: optional(numeric), overflow: optional(numeric) }).strict().meta(onRequest('The samples and bins of a histogram; get_tool_schema with only:["histogram"] shows them.', ['histogram']));
const boxWhiskerOptionsSchema = z.object({ samples: z.array(z.array(numeric).min(4).max(4096)).min(1).max(32).refine((groups) => groups.reduce((total, group) => total + group.length, 0) <= 4096, 'At most 4096 total samples'), quartile_method: z.enum(['inclusive', 'exclusive']), mean_line: z.boolean(), mean_marker: z.boolean(), nonoutliers: z.boolean(), outliers: z.boolean() }).strict().meta(onRequest('The samples of a box_whisker chart; get_tool_schema with only:["box_whisker"] shows them.', ['box_whisker']));
const hierarchyOptionsSchema = z.object({ paths: z.array(z.array(z.string().min(1).max(80)).min(2).max(4)).min(1).max(32), parent_labels: optional(z.enum(['none', 'banner', 'overlapping'])) }).strict().meta(onRequest('The levels of a treemap or sunburst chart; get_tool_schema with only:["hierarchy"] shows them.', ['hierarchy', 'treemap', 'sunburst']));
const chartStyleSchema = z.object({
	text_size: z.number().min(8).max(40).optional().describe('One size in pixels for axis, legend and data labels. Omit it for the caption size of the deck, smaller only in a small frame.'),
	text_color: optional(colorSchema).describe('Axis and legend text; omit it for the quiet text color of the theme.'),
	gridlines: optional(z.boolean()).describe('Omit it to draw gridlines as long as the value axis shows its labels.'),
	highlight: optional(z.array(z.number().int().min(0).max(31)).max(32)).describe('Zero-based categories that carry the message: they keep the series color and show their value, the others step back to a tint. One series of column, bar, line, pie, doughnut or their 3D forms only. An empty list in update_chart clears it.'),
	series_title: optional(z.boolean()).describe('The name of the only series stands above the plot in place of a legend, so name the series after what it measures, with the unit. Set false where a text beside the chart says the same.'),
	label_colors: optional(z.array(colorSchema).min(1).max(32)).describe('Filled in by the core for labels on bars and slices; leave it out.'),
	fall_color: optional(colorSchema).describe('Waterfall only: the steps that go down. Omit it for the accent that differs most from the first.'),
}).strict().describe('Designed look, filled in by the core for every new chart. Set it only to change the text size or to highlight categories. Waterfall, funnel, histogram, box_whisker, treemap and sunburst take no highlight and no series_title.');
const chartOptionsSchema = z.object({ primary_axis: axisSchema.optional(), secondary_axis: axisSchema.optional(), category_axis: axisSchema.optional(), legend: optional(z.enum(['bottom', 'top', 'left', 'right', 'top_right', 'hidden'])), data_labels: optional(labelsSchema), waterfall_totals: optional(z.array(z.number().int().min(0).max(31)).max(32).describe('Zero-based increasing category indices marked as total/subtotal bars in a waterfall chart, e.g. [0, 3]. Required for kind="waterfall".')), histogram: optional(histogramOptionsSchema), box_whisker: optional(boxWhiskerOptionsSchema), hierarchy: optional(hierarchyOptionsSchema), style: optional(chartStyleSchema) }).strict().describe('Chart options. A new chart needs none: it takes the deck\'s text size and colors, a legend only for several series, and an axis with quiet gridlines. Extended chartEx kinds (waterfall, funnel, histogram, box_whisker, treemap, sunburst) allow only one plain series and legend placement; primary_axis, secondary_axis, category_axis and data_labels are not supported on chartEx (for waterfall, pass options:{legend:"hidden", waterfall_totals:[0, 3]}).');
const trendlineSchema = z.object({ kind: z.enum(['linear', 'exponential', 'logarithmic', 'polynomial', 'power', 'moving_average']), order: optional(z.number().int().min(2).max(6)), period: optional(z.number().int().min(2).max(255)), intercept: optional(numeric), forward: optional(numeric.nonnegative()), backward: optional(numeric.nonnegative()), display_equation: z.boolean().optional(), display_r_squared: z.boolean().optional() }).strict().meta(onRequest('Its fields: get_tool_schema with only:["trendline"] shows them.', ['trendline']));
const errorBarsSchema = z.object({ kind: z.enum(['fixed_value', 'percentage', 'standard_deviation', 'standard_error', 'custom']), direction: z.enum(['x', 'y']).optional(), bar_type: z.enum(['both', 'plus', 'minus']).optional(), value: optional(numeric.nonnegative()), plus: optional(z.array(numeric.nonnegative()).max(32)), minus: optional(z.array(numeric.nonnegative()).max(32)) }).strict().meta(onRequest('Its fields: get_tool_schema with only:["error_bars"] shows them.', ['error_bars']));
// Of combo and bubble charts, and for statistics.
const rareSeries = seldom('axis', 'bubble_sizes', 'trendline', 'error_bars');
const chartSeriesSchema = z.object({ name: z.string().max(80), values: z.array(numeric).max(32), color: colorSchema.optional().describe('Omit it to take the next theme accent that no other series uses.'), kind: optional(chartKinds).meta(rareSeries), axis: optional(z.enum(['primary', 'secondary'])).meta(rareSeries), bubble_sizes: optional(z.array(numeric.positive()).min(1).max(32)).meta(rareSeries), trendline: optional(trendlineSchema).meta(rareSeries), error_bars: optional(errorBarsSchema).meta(rareSeries) }).strict();
const chartSchema = z.object({ kind: chartKinds, categories: z.array(z.string().max(80)).max(32), series: z.array(chartSeriesSchema).min(1).max(6), options: chartOptionsSchema.optional() }).strict();
const unsetFontState = z.enum(['empty', 'absent', 'written']);
const unsetFontsSchema = z.object({ latin: unsetFontState.optional(), east_asian: unsetFontState.optional(), complex_script: unsetFontState.optional(), script_fonts: z.record(z.string().regex(/^[A-Za-z0-9]{1,15}$/), z.string().min(1).max(100)).optional() }).strict();
const themeSchema = z.object({ name: z.string().max(80), colors: z.record(z.string().max(16), z.string().regex(/^[0-9a-fA-F]{6}$/)), fonts: z.object({ major: z.string().min(1).max(100), minor: z.string().min(1).max(100), east_asian: z.string().min(1).max(100), complex_script: z.string().min(1).max(100),
	unset: z.object({ major: unsetFontsSchema.optional(), minor: unsetFontsSchema.optional() }).strict().describe('Typeface slots the template leaves empty or omits (empty, absent), and the ones an edit has named since (written), as get_document returns them; the four names are then the fonts AISlide draws with, not the file\'s setting. Send it back unchanged to keep a slot unspecified. Changing a slot\'s font name, or leaving the entry out, specifies it (written), and the name is saved even when it equals the one shown. Not editable: script_fonts and the empty and absent states are read from the package.').meta(onRequest('Slots that a template leaves empty, as get_document returns them; get_tool_schema with only:["unset"] shows them.', ['unset'])).optional() }).strict() }).strict();
const runStyleSchema = z.object({ bold: optional(z.boolean()), italic: optional(z.boolean()), underline: optional(z.boolean()), font_size: optional(z.number().min(1).max(400)), color: optional(colorSchema), font_family: optional(z.string().min(1).max(100)), baseline: optional(z.number().int().min(-100000).max(100000)).meta(seldom('baseline', 'language')), highlight: optional(z.union([colorSchema, z.literal('none')])), language: optional(z.string().min(1).max(64).regex(/^[A-Za-z0-9-]+$/)).meta(seldom('baseline', 'language')), alternative_language: optional(z.string().min(1).max(64).regex(/^[A-Za-z0-9-]+$/)).meta(seldom('baseline', 'language')) }).strict();
const spacingSchema = z.discriminatedUnion('kind', [z.object({ kind: z.literal('percent'), value: z.number().int().min(0).max(1000000).describe('OOXML units of 1/1000 percent; 100000 = 100%, 120000 = 120%. For line_spacing 100% is a single line, 1.2 times the text size; without line_spacing the lines are 1.15 text sizes apart, which is 95833.') }).strict(), z.object({ kind: z.literal('points'), value: z.number().int().min(0).max(158400).describe('OOXML units of 1/100 pt; 1200 = 12 pt, not 1200 pt.') }).strict()]);
const paragraphPositionUnits = 'OOXML EMU, not points or pixels; 1 px = 9525 EMU, 1 pt = 12700 EMU, 228600 EMU = 0.25 inch.';
const fieldUuid = z.string().min(36).max(38).regex(/^(?:[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}|\{[0-9a-fA-F]{8}(?:-[0-9a-fA-F]{4}){3}-[0-9a-fA-F]{12}\})$/);
const fieldSchema = z.object({ id: fieldUuid, kind: z.string().min(1).max(128).refine(value => !/\p{Cc}/u.test(value), 'Field kinds cannot contain control characters') }).strict();
const paragraphSchema = z.object({
	runs: z.array(z.object({ text: z.string().max(4000), style: runStyleSchema.optional(), field: optional(fieldSchema) }).strict()).max(4096),
	alignment: optional(z.enum(['left', 'center', 'right', 'justify'])), bullet: optional(z.enum(['none', 'bullet', 'numbered'])), bullet_character: optional(z.string().min(1).max(2)), bullet_color: optional(colorSchema), numbering: optional(z.enum(['arabicPeriod', 'arabicParenR', 'arabicParenBoth', 'arabicPlain', 'alphaLcPeriod', 'alphaUcPeriod', 'alphaLcParenR', 'alphaUcParenR', 'romanLcPeriod', 'romanUcPeriod'])), number_start: optional(z.number().int().min(1).max(32767).describe('The number of the first item. Give each item of one list the same value.')), level: optional(z.number().int().min(0).max(8).describe('Moves the paragraph in; numbers of a deeper level count on their own.')), margin_left: optional(z.number().int().min(0).max(51206400).describe(paragraphPositionUnits)), indent: optional(z.number().int().min(-51206400).max(51206400).describe(`${paragraphPositionUnits} Negative values create hanging indentation.`)), line_spacing: optional(spacingSchema), space_before: optional(spacingSchema), space_after: optional(spacingSchema), tabs: z.array(z.object({ position: z.number().int().min(0).max(51206400).describe(paragraphPositionUnits), alignment: z.enum(['left', 'center', 'right', 'decimal']).optional() }).strict()).max(32).optional(),
	continued: z.boolean().optional().describe('A line of the paragraph before it, behind a line break (Shift+Enter in PowerPoint). Give it runs alone.'),
}).strict();
const paragraphsSchema = z.array(paragraphSchema).max(256);
// The same inside the format of a text, where most texts need none.
const formatParagraphsSchema = paragraphsSchema.meta(onRequest('Paragraphs and runs with a style of their own; get_tool_schema with only:["paragraphs"] shows them.', ['paragraphs']));
const notesParagraphsSchema = z.array(paragraphSchema.extend({ runs: z.array(z.object({ text: z.string().max(16000).refine(value => Array.from(value).length <= 8000, 'Notes exceed 8000 Unicode scalars'), style: runStyleSchema.optional(), field: optional(fieldSchema) }).strict()).max(4096) })).max(256);
const proofLanguageSchema = z.string().min(2).max(64).regex(/^[A-Za-z]{2,8}(?:-[A-Za-z0-9]{1,8})*$/);
const proofDictionarySchema = z.object({ language: proofLanguageSchema, words: z.array(z.string().min(1).max(128)).max(10000), synonyms: z.record(z.string().min(1).max(128), z.array(z.string().min(1).max(128)).max(16)).optional(), translations: z.record(proofLanguageSchema, z.record(z.string().min(1).max(128), z.string().min(1).max(128))).optional() }).strict();
const textPaddingSchema = z.object({ left: z.number().min(0).max(4096).optional(), right: z.number().min(0).max(4096).optional(), top: z.number().min(0).max(4096).optional(), bottom: z.number().min(0).max(4096).optional() }).strict();
const textAutofitSchema = z.object({ font_scale: z.number().int().min(1000).max(100000), line_reduction: z.number().int().min(0).max(90000).optional() }).strict();
// How a text follows its layout and what PowerPoint shrank: read more often than set.
const rareFormat = seldom('placeholder', 'inherit_layout', 'autofit');
const textFormatSchema = z.object({ italic: z.boolean().optional(), underline: z.boolean().optional(), alignment: z.enum(['left', 'center', 'right', 'justify']).optional(), vertical: z.enum(['top', 'middle', 'bottom']).optional(), bullet: z.enum(['none', 'bullet', 'numbered']).optional(), font_family: optional(z.string().min(1).max(100)), hyperlink: optional(z.string().max(2048)), placeholder: optional(z.object({ kind: z.enum(['title', 'body', 'subtitle', 'footer', 'date', 'slide_number', 'picture']), index: z.number().int().min(0).max(4294967295) }).strict()).meta(rareFormat), inherit_layout: z.boolean().optional().meta(rareFormat), paragraphs: formatParagraphsSchema.optional(), padding: optional(textPaddingSchema), autofit: optional(textAutofitSchema).meta(rareFormat) }).strict();
const dimensionsSchema = z.object({ unit: z.enum(['relative', 'absolute']), values: z.array(z.number().min(0.000001).max(1000000)).min(1).max(12) }).strict();
const rowIndex = z.number().int().min(0).max(11);
const columnIndex = z.number().int().min(0).max(7);
const mergeSchema = z.object({ row: rowIndex, column: columnIndex, row_span: z.number().int().min(1).max(12), col_span: z.number().int().min(1).max(8) }).strict();
const padding = z.number().min(0).max(4096);
const cellTextFormatPatchSchema = z.object({
	italic: optional(z.boolean()),
	underline: optional(z.boolean()),
	alignment: optional(z.enum(['left', 'center', 'right', 'justify'])),
	bullet: optional(z.enum(['none', 'bullet', 'numbered'])),
	font_family: optional(z.string().min(1).max(100)),
	paragraphs: optional(formatParagraphsSchema),
}).strict().describe('Table cell text format (supported properties only; set vertical alignment on cell style.vertical and padding on cell style.padding).');
const cellStyleSchema = z.object({ fill: optional(z.union([colorSchema, z.literal('none')])), outline: optional(z.object({ color: colorSchema, width: z.number().min(0).max(20) }).strict()), padding: optional(z.object({ left: padding, right: padding, top: padding, bottom: padding }).strict()), vertical: optional(z.enum(['top', 'middle', 'bottom'])), text_style: optional(runStyleSchema), text_format: optional(textFormatSchema) }).strict();
const cellStylePatchSchema = z.object({
	fill: optional(z.union([colorSchema, z.literal('none')])),
	outline: optional(z.object({ color: colorSchema, width: z.number().min(0).max(20) }).strict()),
	padding: optional(z.object({ left: padding, right: padding, top: padding, bottom: padding }).strict()),
	vertical: optional(z.enum(['top', 'middle', 'bottom'])),
	text_style: optional(runStyleSchema),
	text_format: optional(cellTextFormatPatchSchema),
}).strict().describe('Partial cell style update: omitted fields (including nested text_style/text_format fields) are preserved; pass null to clear a field.');
const tableFormatSchema = z.object({ column_widths: optional(dimensionsSchema), row_heights: optional(dimensionsSchema), merges: z.array(mergeSchema).max(96).optional(), cells: z.array(z.object({ row: rowIndex, column: columnIndex, style: cellStyleSchema }).strict()).max(96).optional() }).strict();
const tableFormatPatchSchema = z.object({ column_widths: optional(dimensionsSchema), row_heights: optional(dimensionsSchema), merges: z.array(mergeSchema).max(96).optional(), cells: z.array(z.object({ row: rowIndex, column: columnIndex, style: cellStylePatchSchema }).strict()).max(96).optional() }).strict();
const alpha = z.number().min(0).max(1);
const stopsSchema = z.array(z.object({ offset: alpha, color: colorSchema, opacity: alpha }).strict()).min(2).max(16);
const pointSchema = z.tuple([alpha, alpha]);
const pathSchema = z.object({ commands: z.array(z.discriminatedUnion('op', [
	z.object({ op: z.literal('move'), point: pointSchema }).strict(),
	z.object({ op: z.literal('line'), point: pointSchema }).strict(),
	z.object({ op: z.literal('quadratic'), control: pointSchema, point: pointSchema }).strict(),
	z.object({ op: z.literal('cubic'), control1: pointSchema, control2: pointSchema, point: pointSchema }).strict(),
	z.object({ op: z.literal('close') }).strict(),
])).min(3).max(256) }).strict().meta(onRequest('The commands of a free outline; get_tool_schema with only:["path"] shows them.', ['path']));
const rareVisual = seldom('text_warp', 'picture_mask', 'path', 'connection_sites');
const visualSchema = z.object({ rotation: optional(z.number().min(-360).max(360)), flip_h: z.boolean().optional(), flip_v: z.boolean().optional(), hidden: z.boolean().optional(), locked: z.boolean().optional(), opacity: optional(alpha), gradient: optional(z.discriminatedUnion('kind', [z.object({ kind: z.literal('linear'), angle: z.number().min(0).max(360), stops: stopsSchema }).strict(), z.object({ kind: z.literal('radial'), center: z.tuple([alpha, alpha]), stops: stopsSchema }).strict()])), shadow: optional(z.object({ color: colorSchema, opacity: alpha, blur: z.number().min(0).max(100), distance: z.number().min(0).max(200), angle: z.number().min(0).max(360) }).strict()), glow: optional(z.object({ color: colorSchema, opacity: alpha, radius: z.number().min(0).max(100) }).strict().meta(onRequest('Its fields: get_tool_schema with only:["glow"] shows them.', ['glow']))), soft_edge: optional(z.number().min(0).max(100)), reflection: optional(z.object({ blur: z.number().min(0).max(100), distance: z.number().min(0).max(200), start_opacity: alpha, end_opacity: alpha, end_position: alpha }).strict().meta(onRequest('Its fields: get_tool_schema with only:["reflection"] shows them.', ['reflection']))), text_warp: optional(z.enum(['arch_up', 'arch_down', 'wave1', 'wave2', 'inflate', 'deflate', 'slant_up', 'slant_down'])).meta(rareVisual), adjustments: z.array(z.object({ name: z.enum(['adj', 'adj1', 'adj2', 'adj3', 'hf', 'vf']), value: z.number().int().min(-10000000).max(10000000) }).strict()).max(6).optional(), picture_mask: optional(z.enum(['ellipse', 'round_rect', 'diamond', 'hexagon'])).meta(rareVisual) }).strict();
const currentVisualSchema = visualSchema.extend({ path: optional(pathSchema).meta(rareVisual), connection_sites: z.array(z.object({ x: alpha, y: alpha, angle: z.number().min(0).max(360) }).strict()).max(128).optional().meta(rareVisual) }).strict();
const paintEffectsSchema = visualSchema.pick({ shadow: true, glow: true, soft_edge: true, reflection: true }).strict();
const surfaceStyleSchema = z.object({ fill: z.union([colorSchema,z.literal('none')]), stroke: colorSchema.nullable(), stroke_width: z.number().min(0).max(20).nullable(), opacity: alpha.nullable(), gradient: visualSchema.shape.gradient }).strict();
const surfacePatchSchema = z.object({ fill: surfaceStyleSchema.shape.fill.optional(), stroke: colorSchema.optional(), stroke_width: z.number().min(0).max(20).optional(), opacity: visualSchema.shape.opacity, gradient: visualSchema.shape.gradient }).strict().refine(patch => Object.values(patch).some(value => value !== undefined), 'At least one surface property is required');
const effectsPatchSchema = paintEffectsSchema.refine(patch => Object.values(patch).some(value => value !== undefined), 'At least one effects property is required');
const paintedCellSchema = cellStyleSchema.extend({ text_style: optional(runStyleSchema.omit({ highlight: true, language: true, alternative_language: true })), text_format: optional(textFormatSchema.extend({ paragraphs: z.array(paragraphSchema.extend({ runs: z.array(z.never()).length(0) })).max(1).optional(), hyperlink: z.null().optional(), placeholder: z.null().optional(), inherit_layout: z.literal(false).optional(), autofit: z.null().optional() })) }).strict();
const formatSnapshotSchema = z.union([
	z.object({ run: runStyleSchema.omit({ highlight: true, language: true, alternative_language: true }), paragraph: paragraphSchema.extend({ runs: z.array(z.never()).length(0) }), vertical: z.enum(['top', 'middle', 'bottom']), surface: optional(surfaceStyleSchema), effects: optional(paintEffectsSchema), text_warp: visualSchema.shape.text_warp }).strict(),
	z.object({ kind: z.literal('filled'), surface: surfaceStyleSchema, effects: paintEffectsSchema }).strict(),
	z.object({ kind: z.literal('picture'), opacity: alpha.nullable(), effects: paintEffectsSchema }).strict(),
	z.object({ kind: z.literal('table'), font_size: z.number().min(8).max(120), rows: z.number().int().min(1).max(12), columns: z.number().int().min(1).max(8), cells: z.array(z.object({ row: rowIndex,column: columnIndex,style: paintedCellSchema }).strict()).max(96) }).strict(),
	z.object({ kind: z.literal('chart'), colors: z.array(colorSchema).min(1).max(6), legend: chartOptionsSchema.shape.legend, data_labels: optional(labelsSchema), axis_formats: z.tuple([z.string().max(100).nullable(),z.string().max(100).nullable(),z.string().max(100).nullable()]), style: optional(chartStyleSchema) }).strict(),
]);
const svgSchema = z.string().min(1).max(349528).regex(/^(?:[A-Za-z0-9+/]{4})*(?:[A-Za-z0-9+/]{2}==|[A-Za-z0-9+/]{3}=)?$/);
// The frame of a turned object stands upright. It may begin beyond the edge where the object itself lies on the page, which the core checks.
const place = z.number().min(-4096).max(4096);
const boundsSchema = { id: z.string().min(1).max(80), x: place, y: place, width: z.number().positive().max(4096), height: z.number().positive().max(4096) };
const textFields = { text: z.string().max(4000).describe('When format.paragraphs is present, concatenate runs within each paragraph and join paragraphs with newline (\\n). Use set_rich_text to derive text instead of supplying it twice.'), font_size: z.number().min(8).max(120), color: colorSchema, bold: z.boolean(), format: textFormatSchema.optional() };
const connectionSchema = z.object({ element_id: z.string().min(1).max(80), site: z.number().int().min(0).max(4294967295) }).strict();
const cropSchema = z.object({ left: alpha.optional(), right: alpha.optional(), top: alpha.optional(), bottom: alpha.optional() }).strict();
const connectorRoutingSchema = z.union([
	z.object({ points: z.array(pointSchema).min(2).max(4).describe('Native presets only. After flips start=[0,0], end is a different 0/1 corner. Examples: straight [[0,0],[1,0]]; bentConnector2 [[0,0],[1,0],[1,1]]; bentConnector3 [[0,0],[t,0],[t,1],[1,1]]; bentConnector4 [[0,0],[0,t],[1,t],[1,1]], t in 0..1 at 1/100000 precision. Use the route bounding box as the frame, or custom:true for an interior/freeform route.'), start_arrow: z.boolean().optional(), dashed: z.boolean().optional(), custom: z.literal(false).optional() }).strict(),
	z.object({ points: z.array(pointSchema).min(2).max(18), start_arrow: z.boolean().optional(), dashed: z.boolean().optional(), custom: z.literal(true) }).strict(),
]).meta(onRequest('Bends, a dashed line or an arrow at the start; get_tool_schema with only:["routing"] shows them.', ['routing']));
const frameSchema = z.object(boundsSchema).omit({ id: true }).strict();
const connectorSettingsSchema = z.object({ color: colorSchema, stroke_width: z.number().min(0).max(20), arrow: z.boolean(), flip_v: z.boolean().optional(), start: optional(connectionSchema), end: optional(connectionSchema), routing: optional(connectorRoutingSchema) }).strict();
const elementSchema = z.lazy(() => z.discriminatedUnion('type', [
	z.object({ type: z.literal('text'), ...boundsSchema, ...textFields, visual: optional(currentVisualSchema) }).strict(),
	z.object({ type: z.literal('rect'), ...boundsSchema, fill: colorSchema, visual: optional(currentVisualSchema) }).strict(),
	z.object({ type: z.literal('polygon'), ...boundsSchema, points: z.array(pointSchema).min(3).max(4096), fill: z.union([colorSchema, z.literal('none')]), stroke: colorSchema, stroke_width: z.number().min(0).max(20), visual: optional(currentVisualSchema) }).strict(),
	z.object({ type: z.literal('shape'), ...boundsSchema, ...textFields, preset: z.string().min(1).max(80), fill: z.union([colorSchema, z.literal('none')]), stroke: colorSchema, stroke_width: z.number().min(0).max(20), rotation: z.number().min(-360).max(360).optional(), visual: optional(currentVisualSchema) }).strict(),
	z.object({ type: z.literal('table'), ...boundsSchema, rows: z.array(z.array(z.string().max(200)).min(1).max(8)).min(1).max(12), font_size: z.number().min(8).max(120), format: tableFormatSchema.optional() }).strict(),
	z.object({ type: z.literal('chart'), ...boundsSchema, ...chartSchema.shape }).strict(),
	z.object({ type: z.literal('picture'), ...boundsSchema, base64: z.string().max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().max(500), crop: cropSchema.optional(), visual: optional(currentVisualSchema), svg: optional(svgSchema) }).strict(),
	z.object({ type: z.literal('connector'), ...boundsSchema, ...connectorSettingsSchema.shape, visual: optional(currentVisualSchema) }).strict(),
	z.object({ type: z.literal('group'), ...boundsSchema, view_width: z.number().positive().max(4096), view_height: z.number().positive().max(4096), children: z.array(elementSchema).min(1).max(256), visual: optional(currentVisualSchema) }).strict(),
]));
const designElements = z.array(elementSchema).max(256);
const designSchema = z.object({ theme: themeSchema, masters: z.array(z.object({ id: z.string().min(1).max(80), name: z.string().max(100), background: colorSchema, elements: designElements, theme: optional(themeSchema) }).strict()).min(1).max(8), layouts: z.array(z.object({ id: z.string().min(1).max(80), name: z.string().max(100), master_id: z.string().min(1).max(80), source_id: z.string().min(1).max(512).optional(), background: colorSchema.nullable().optional(), hide_master_graphics: optional(z.boolean()), elements: designElements }).strict()).min(1).max(48) }).strict();
const auxiliaryMasterSchema = z.object({ name: z.string().max(100), background: colorSchema, theme: themeSchema, elements: designElements }).strict();
const auxiliaryDesignSchema = z.object({ width: z.number().int().min(320).max(4096), height: z.number().int().min(320).max(4096), notes_master: optional(auxiliaryMasterSchema), handout_master: optional(auxiliaryMasterSchema) }).strict();
const plainFilename = (extensions, maxStemScalars, extraSuffixBytes, label) => z.string().min(1).max(320).superRefine((value, ctx) => {
	const error = validatePlainFilename(value, extensions, maxStemScalars, extraSuffixBytes);
	if (error) ctx.addIssue({ code: 'custom', message: error });
}).describe(label);
const filenameSchema = plainFilename(['pptx'], 80, 14, 'Plain .pptx filename (NFC-normalized Unicode letters/digits, _, -; 1-80 stem scalars; <=255 UTF-8 bytes including derived suffixes; no paths or reserved Windows names).');
const staticFilename = plainFilename(['pdf', 'png', 'jpg'], 80, 13, 'Plain .pdf/.png/.jpg filename (NFC-normalized Unicode letters/digits, _, -; 1-80 stem scalars; <=255 UTF-8 bytes including -page-NNN suffix).');
const staticOptions = z.object({
	format: z.enum(['pdf', 'png', 'jpeg']), page_indices: z.array(z.number().int().min(0).max(CAPACITY_PROFILES.large.slides - 1)).min(1).max(32).nullable().optional(),
	scale: z.number().min(0.01).max(16).optional(), transparent: z.boolean().optional(), jpeg_quality: z.number().int().min(1).max(100).optional(),
	jpeg_matte: z.tuple([z.number().int().min(0).max(255), z.number().int().min(0).max(255), z.number().int().min(0).max(255)]).optional(),
	max_output_bytes: z.number().int().min(1).max(33554432).optional(), deny_warnings: z.boolean().optional(),
}).strict();
const recoveryJson = z.string().min(2).max(48 * 1048576).refine(value => Buffer.byteLength(value) <= 48 * 1048576, 'Recovery snapshot exceeds 48 MiB');
const previewOptions = z.object({
	page_indices: z.array(z.number().int().min(0).max(CAPACITY_PROFILES.large.slides - 1)).min(1).max(8).nullable().optional().describe('Select zero-based pages under options.page_indices, e.g. options:{page_indices:[0]}; not a top-level field.'),
	max_dimension: z.number().int().min(160).max(1600).optional(), layout: z.enum(['pages', 'contact_sheet']).optional(),
	max_output_bytes: z.number().int().min(1).max(2 * 1048576).optional(),
	format: z.enum(['png', 'jpeg']).optional(), overflow: z.enum(['shrink', 'error']).optional(),
	preflight: z.boolean().optional().describe('Adds the preflight of the drawn pages; on by default unless detail is full.'),
}).strict();
const deliveryName = z.string().min(1).max(240).superRefine((value, ctx) => {
	const error = validatePlainStem(value, 60, 14);
	if (error) ctx.addIssue({ code: 'custom', message: error });
}).describe('Plain delivery base name without extension (NFC-normalized Unicode letters/digits, _, -; 1-60 scalars; <=255 UTF-8 bytes including .manifest.json; no paths or reserved Windows names).');
const deliveryOptions = z.object({
	page_indices: previewOptions.shape.page_indices, pdf: z.boolean().optional(), preview: z.enum(['none', 'pages', 'contact_sheet']).optional(),
	notes: z.boolean().optional(), source_report: z.boolean().optional(), preflight: z.boolean().optional(), preflight_scope: z.enum(['selected', 'all']).optional(),
	max_dimension: previewOptions.shape.max_dimension, min_font_size: z.number().min(8).max(48).optional(), max_output_bytes: z.number().int().min(1).max(32 * 1048576).optional(),
}).strict();
const slideId = z.string().min(1).max(80);
const recipeText = maximum => z.string().min(1).max(maximum * 2).refine(value => Array.from(value).length <= maximum && value.trim().length > 0 && !value.includes('\r'), `Use nonempty LF text within ${maximum} Unicode scalars`);
const recipeId = z.string().regex(/^[A-Za-z0-9_-]{1,24}$/);
const componentProfile = z.enum(['technical_briefing']);
const emphasisSchema = z.object({ style: z.enum(['auto', 'inline', 'rule', 'outline', 'tint', 'closing', 'solid']).optional(), strength: z.enum(['subtle', 'normal', 'strong']).optional(), relationship: z.enum(['supporting', 'standalone', 'contrast', 'conditional']).optional() }).strict();
const calloutRegionSchema = z.object({ x: z.number().min(0).max(1), y: z.number().min(0).max(1), width: z.number().gt(0).max(1), height: z.number().gt(0).max(1) }).strict().refine(region => region.x + region.width <= 1 && region.y + region.height <= 1, 'Target region must stay within the source image');
const calloutInsideRegion = value => !value.target_region || (value.x >= value.target_region.x && value.x <= value.target_region.x + value.target_region.width && value.y >= value.target_region.y && value.y <= value.target_region.y + value.target_region.height);
const recipeRelationship = z.enum(['layers', 'evidence_reading', 'activity_outcome', 'entity_instance', 'screenshot', 'comparison', 'peers', 'sequence', 'milestones', 'architecture']);
const recipeIntent = z.object({ relationship: recipeRelationship, item_count: z.number().int().min(1).max(12), has_source_image: z.boolean().optional(), has_measurement_conditions: z.boolean().optional(), actual_relationship: recipeRelationship.nullable().optional(), reader_goal: z.enum(['understand_relationship', 'trace_flow', 'locate_controls', 'compare_options', 'scan_peers', 'plan_actions', 'read_evidence']).nullable().optional(), source_dimensions: z.object({ width: z.number().int().min(1).max(16000), height: z.number().int().min(1).max(16000) }).strict().nullable().optional(), needs_exact_positions: z.boolean().optional() }).strict();
const recipeImage = withAssetReference(z.object({ base64: z.string().min(1).max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: recipeText(500) }, pictureOnly).strict());
const recipeReading = z.object({ label: recipeText(48), detail: z.string().max(240).refine(value => Array.from(value).length <= 120 && !value.includes('\r')) }).strict();
const recipeInput = z.object({ version: z.literal(1), title: recipeText(120), source_caption: recipeText(200), takeaway: recipeText(120), notes: z.string().max(16000).refine(value => Array.from(value).length <= 8000).optional(), component_profile: componentProfile.nullable().optional(), takeaway_emphasis: emphasisSchema.nullable().optional(), data: z.discriminatedUnion('kind', [
	z.object({ kind: z.literal('layer_role_map'), layer_heading: recipeText(24), role_heading: recipeText(24), layers: z.array(z.object({ id: recipeId, label: recipeText(48), role: recipeText(120) }).strict()).min(2).max(5).refine(layers => new Set(layers.map(layer => layer.id)).size === layers.length, 'Layer IDs must be distinct') }).strict(),
	z.object({ kind: z.literal('source_reading'), image: recipeImage, readings: z.array(z.object({ label: recipeText(48), detail: recipeText(120) }).strict()).min(2).max(3) }).strict(),
	z.object({ kind: z.literal('activity_outcome'), from_label: recipeText(24), to_label: recipeText(24), changes: z.array(z.object({ activity: recipeText(48), outcome: recipeText(48), definition: recipeText(160) }).strict()).min(2).max(3), measurement_conditions: recipeText(160) }).strict(),
	z.object({ kind: z.literal('entity_instance_map'), definition: recipeReading, instances: z.array(recipeReading).min(1).max(4), relation_label: recipeText(24) }).strict(),
	z.object({ kind: z.literal('screenshot_reading'), image: recipeImage, callouts: z.array(z.object({ x: z.number().min(0).max(1), y: z.number().min(0).max(1), target_region: calloutRegionSchema.nullable().optional(), label: recipeText(48), detail: z.string().max(400).refine(value => Array.from(value).length <= 200 && !value.includes('\r')) }).strict().refine(calloutInsideRegion, { message: 'Callout position must lie inside its target region', path: ['target_region'] })).min(1).max(6) }).strict(),
]) }).strict();
const recipeSelection = { deck_id: handle, slide_id: slideId, id: recipeId, input: recipeInput, variant: z.enum(['diagram-table', 'annotated-layers', 'visual-left', 'visual-right', 'visual-top', 'shift-rows', 'definition-instances', 'position-callouts', 'check-matrix', 'rated-matrix', 'milestone-axis', 'dated-schedule', 'swimlane', 'icon-rows', 'icon-cards', 'layered-stack', 'container-diagram']) };
const commentSchema = z.object({ id: slideId, author: z.string().min(1).max(256), initials: z.string().max(64), timestamp: z.string().min(19).max(35), text: z.string().max(8000), x: z.number().int().min(-2147483648).max(2147483647).optional(), y: z.number().int().min(-2147483648).max(2147483647).optional(), parent_id: optional(slideId), resolved: z.boolean().optional(), native_author_id: optional(z.number().int().min(0).max(4294967295)), native_index: optional(z.number().int().min(0).max(4294967295)) }).strict();
const localCommentSchema = commentSchema.omit({ parent_id: true, native_author_id: true, native_index: true }).strict();
const accessibilityFields = { title: optional(z.string().max(500)), description: optional(z.string().max(4000)), decorative: optional(z.boolean()) };
// What set_accessibility writes: the user's description, so it takes no generated.
const accessibilitySchema = z.object(accessibilityFields).strict();
// A description as get_deck returns it, for replace_deck. The core keeps generated only on a description that the call leaves as it was (crates/aislide-core/src/review.rs).
const storedAccessibilitySchema = z.object({ ...accessibilityFields, generated: z.boolean().optional().describe('Set by the core on a description that it wrote. Send it back unchanged; the core drops it from a description that the call changes.') }).strict();
const readingOrderSchema = z.array(slideId).max(256);
const modernGuid = z.string().regex(/^\{[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}\}$/);
const modernStatus = z.enum(['active', 'resolved', 'closed']);
const tableHeaders = z.enum(['unknown', 'none', 'first_row', 'first_column', 'both']);
const modernAuthor = z.object({ id: modernGuid, name: z.string().min(1).max(256), user_id: z.string().min(1).max(256), provider_id: z.string().min(1).max(256), initials: optional(z.string().max(64)) }).strict();
const modernAnchor = z.discriminatedUnion('kind', [z.object({ kind: z.literal('unknown') }).strict(), z.object({ kind: z.literal('preserved') }).strict(), z.object({ kind: z.literal('slide'), slide_id: z.number().int().nonnegative(), slide_creation_id: z.number().int().nonnegative() }).strict(), z.object({ kind: z.literal('shape'), slide_id: z.number().int().nonnegative(), slide_creation_id: z.number().int().nonnegative(), shape_id: z.number().int().nonnegative(), shape_creation_id: modernGuid }).strict(), z.object({ kind: z.literal('text_range'), slide_id: z.number().int().nonnegative(), shape_id: z.number().int().nonnegative(), start: z.number().int().nonnegative(), end: z.number().int().nonnegative() }).strict()]);
const modernReply = z.object({ id: modernGuid, author: modernAuthor, created: z.string().min(19).max(35), status: modernStatus, body: paragraphsSchema }).strict();
const modernThread = modernReply.extend({ anchor: modernAnchor, replies: z.array(modernReply).max(1024) }).strict();
const modernDraft = z.object({ author_name: z.string().min(1).max(256), initials: optional(z.string().max(64)), created: z.string().min(19).max(35), body: paragraphsSchema }).strict();
const modernOperation = z.discriminatedUnion('type', [
	z.object({ type: z.literal('create'), draft: modernDraft, anchor: z.object({ kind: z.literal('unknown') }).strict() }).strict(),
	z.object({ type: z.literal('reply'), thread_id: modernGuid, draft: modernDraft }).strict(),
	z.object({ type: z.literal('set_status'), comment_id: modernGuid, status: modernStatus }).strict(),
	z.object({ type: z.literal('update_body'), comment_id: modernGuid, body: paragraphsSchema }).strict(),
	z.object({ type: z.literal('remove'), comment_id: modernGuid }).strict(),
]);
const reviewSchema = z.object({ comments: z.array(commentSchema).max(512).optional(), modern_threads: optional(z.array(modernThread).max(512)), table_headers: z.record(slideId, tableHeaders).optional(), accessibility: z.record(slideId, storedAccessibilitySchema).optional(), reading_order: readingOrderSchema.optional() }).strict();
const slideSchema = z.object({ id: slideId, title: z.string().max(120), background: colorSchema, elements: designElements, notes: z.string().max(16000).refine(value => Array.from(value).length <= 8000), notes_paragraphs: notesParagraphsSchema.optional(), layout_id: optional(slideId), inherit_background: z.boolean().optional(), hide_master_graphics: z.boolean().optional(), native_source_id: optional(slideId), review: optional(reviewSchema) }).strict();
const embeddedFontSchema = z.object({ family: z.string().min(1).max(128), style: z.enum(['regular', 'bold', 'italic', 'bold_italic']), base64: fontBase64, license_acknowledged: z.boolean() }).strict();
const deckSchema = z.object({ version: z.literal(1), title: shortText, width: z.number().int().min(320).max(4096), height: z.number().int().min(320).max(4096), slides: z.array(slideSchema).min(1).max(CAPACITY_PROFILES.large.slides), design: optional(designSchema), auxiliary_design: optional(auxiliaryDesignSchema), embedded_fonts: z.array(embeddedFontSchema).max(8).optional() }).strict();
const inspectionCategory = z.enum(['definition', 'custom_xml', 'comments', 'notes', 'unused_media', 'off_slide', 'invisible']);
const cleanCategories = z.array(inspectionCategory).min(1).max(7).refine((categories) => new Set(categories).size === categories.length, 'Categories must be unique');
const slideOperations = z.array(z.discriminatedUnion('op', [
	z.object({ op: z.literal('insert'), id: slideId.optional().describe('Omit for a new ID, returned in added_slide_ids. The ID of a removed slide is refused.'), after: slideId.nullable().optional(), title: z.string().max(120), layout_id: z.string().min(1).max(100).nullable().optional().describe('Document layout id or unambiguous name from get_deck_summary; not an inspected package-part source_id.') }).strict(),
	z.object({ op: z.literal('duplicate'), slide_id: slideId, id: slideId.optional() }).strict(),
	z.object({ op: z.literal('remove'), slide_id: slideId }).strict(),
	z.object({ op: z.literal('move'), slide_id: slideId, index: z.number().int().min(0).max(CAPACITY_PROFILES.large.slides - 1) }).strict(),
	z.object({ op: z.literal('rename'), slide_id: slideId, title: z.string().max(120) }).strict(),
])).min(1).max(128);
const assetInput = { id: slideId, base64: z.string().max(1398104), mime_type: z.enum(['image/svg+xml', 'image/png', 'image/jpeg', 'image/emf', 'image/wmf']), alt: z.string().max(500), size: z.number().min(8).max(640) };
const elementOperations = z.array(z.discriminatedUnion('op', [
	z.object({ op: z.literal('duplicate'), id: slideId, new_id: z.string().min(1).max(40) }).strict(),
	z.object({ op: z.literal('remove'), id: slideId }).strict(),
	z.object({ op: z.literal('order'), id: slideId, index: z.number().int().min(0).max(255) }).strict(),
])).min(1).max(128);

const searchSchema = z.object({ query: z.string().min(1).max(8000), case_sensitive: z.boolean().optional(), whole_word: z.boolean().optional(), include_notes: z.boolean().optional(), include_masters: z.boolean().optional(), max_matches: z.number().int().min(1).max(1024).optional().describe('The most matches to list, in document order; default 100. Further matches are not listed and the response has truncated=true. replace_text with replace_all fails with a Limit error instead of replacing a prefix.') }).strict();
const matchSchema = z.object({ path: z.string().max(2048), start: z.number().int().min(0).max(8000), end: z.number().int().min(0).max(8000), expected: z.string().max(8000), snippet: z.string().max(320) }).strict();
const replaceSchema = z.object({
	search: searchSchema,
	replacement: z.string().max(8000),
	replace_all: z.boolean().optional(),
	selected: optional(z.array(matchSchema).max(1024)),
	on_overflow: z.enum(['warn', 'error']).optional().describe('When "warn" (default), TEXT_OVERFLOW on edited elements is reported in renderWarnings; when "error", the whole replacement is rejected atomically if any edited element overflows.'),
	skip_managed_parts: z.boolean().optional().describe('When true, matches inside managed parts are skipped so those parts do not become stale.'),
}).strict();
const selectedIds = z.array(slideId).min(1).max(256);
const clipboardFormat = z.literal('keep_source_formatting');
const selectionSchema = z.discriminatedUnion('op', [
	z.object({ op: z.literal('translate'), ids: selectedIds, dx: numeric, dy: numeric }).strict(),
	z.object({ op: z.literal('resize'), ids: selectedIds, x: place, y: place, width: padding.positive(), height: padding.positive() }).strict(),
	z.object({ op: z.literal('align'), ids: selectedIds, alignment: z.enum(['left', 'center', 'right', 'top', 'middle', 'bottom']), relative_to: z.enum(['selection', 'page']) }).strict(),
	z.object({ op: z.literal('distribute'), ids: selectedIds, axis: z.enum(['horizontal', 'vertical']), relative_to: z.enum(['selection', 'page']) }).strict(),
	z.object({ op: z.literal('group'), ids: selectedIds, group_id: slideId }).strict(),
	z.object({ op: z.literal('ungroup'), ids: selectedIds }).strict(),
	z.object({ op: z.literal('copy'), ids: selectedIds, format: clipboardFormat }).strict(),
	z.object({ op: z.literal('cut'), ids: selectedIds, format: clipboardFormat }).strict(),
	z.object({ op: z.literal('paste'), id_prefix: z.string().min(1).max(60), dx: numeric, dy: numeric }).strict(),
]);
const clipboardSourceSchema = z.object({ id: slideId, hash: z.string().regex(/^[0-9a-fA-F]{64}$/), origin_sha256: optional(z.string().regex(/^[0-9a-fA-F]{64}$/)) }).strict();
const clipboardSchema = z.object({ version: z.literal(1), format: clipboardFormat, source_slide_id: slideId, source_theme: themeSchema, elements: z.array(elementSchema).min(1).max(256), source_document: optional(clipboardSourceSchema) }).strict();
const tableOperationsSchema = z.array(z.discriminatedUnion('op', [
	z.object({ op: z.literal('update_format'), format: tableFormatPatchSchema.describe('Partial update: omitted tracks, cells and merges are preserved. Nonempty cells merges per-(row,column) patches while preserving other cells; [] clears all cells or merges; null clears a track.') }).strict(),
	z.object({ op: z.literal('replace_format'), format: tableFormatSchema.describe('Replace the complete table format; omitted fields are cleared and cleared cell properties are reported in renderWarnings.') }).strict(),
	z.object({ op: z.literal('set_cell_style'), row: rowIndex, column: columnIndex, style: cellStylePatchSchema }).strict(),
	z.object({ op: z.literal('replace_cell_style'), row: rowIndex, column: columnIndex, style: cellStylePatchSchema.describe('Replace the entire style of one cell; omitted fields are cleared and cleared properties are reported in renderWarnings.') }).strict(),
	z.object({ op: z.literal('set_cell_text'), row: rowIndex, column: columnIndex, text: z.string().max(200) }).strict(),
	z.object({ op: z.literal('merge'), region: mergeSchema }).strict(),
	z.object({ op: z.literal('split'), row: rowIndex, column: columnIndex }).strict(),
	z.object({ op: z.literal('insert_row'), index: z.number().int().min(0).max(12), values: z.array(z.string().max(200)).min(1).max(8) }).strict(),
	z.object({ op: z.literal('insert_column'), index: z.number().int().min(0).max(8), values: z.array(z.string().max(200)).min(1).max(12) }).strict(),
	z.object({ op: z.literal('remove_row'), index: rowIndex }).strict(),
	z.object({ op: z.literal('remove_column'), index: columnIndex }).strict(),
])).min(1).max(128);
const rgbSchema = z.tuple([z.number().int().min(0).max(255), z.number().int().min(0).max(255), z.number().int().min(0).max(255)]);
const imageParamsSchema = z.object({ brightness: z.number().min(-1).max(1).optional(), contrast: z.number().min(0).max(4).optional(), saturation: z.number().min(0).max(4).optional(), grayscale: z.boolean().optional(), background_key: optional(z.object({ color: rgbSchema, tolerance: z.number().min(0).max(255) }).strict()), resize_longest_side: optional(z.number().int().min(1).max(4096)), format: z.discriminatedUnion('kind', [z.object({ kind: z.literal('png') }).strict(), z.object({ kind: z.literal('jpeg'), quality: z.number().int().min(1).max(100), matte: optional(rgbSchema) }).strict()]).optional() }).strict();
const preparedImageSchema = z.object({ base64: z.string().max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), width: z.number().int().min(1).max(4096), height: z.number().int().min(1).max(4096) }).strict();
const mutationInput = { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER) };
const authoringIds = z.array(slideId).min(1).max(128).refine(ids => new Set(ids).size === ids.length, 'IDs must be distinct');
const pictureInput = { id: slideId, base64: z.string().max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().max(500), frame: optional(frameSchema), crop: cropSchema.optional(), fit: z.enum(['contain', 'cover', 'stretch']).optional().describe('Contain centers the image within the frame; cover crops to fill it. Omitted keeps legacy stretch. Source bytes stay unchanged.') };
const authoringVariants = [
	z.object({ op: z.literal('add_elements'), slide_id: slideId, elements: z.array(elementSchema).min(1).max(128) }).strict(),
	z.object({ op: z.literal('set_frame'), slide_id: slideId, id: slideId, frame: frameSchema }).strict(),
	z.object({ op: z.literal('set_text_style'), slide_id: slideId, ids: authoringIds, style: runStyleSchema.refine(style => Object.values(style).some(value => value != null), 'At least one style property is required') }).strict(),
	z.object({ op: z.literal('set_surface'), slide_id: slideId, ids: authoringIds, surface: surfacePatchSchema }).strict(),
	z.object({ op: z.literal('set_effects'), slide_id: slideId, ids: authoringIds, effects: effectsPatchSchema }).strict(),
	z.object({ op: z.literal('set_text_padding'), slide_id: slideId, ids: authoringIds, padding: textPaddingSchema.nullable() }).strict(),
	z.object({ op: z.literal('set_rich_text'), slide_id: slideId, id: slideId, paragraphs: paragraphsSchema }).strict(),
	z.object({ op: z.literal('compose_slide'), slide_id: slideId, id: z.string().regex(/^[A-Za-z0-9_-]{1,24}$/), spec: z.lazy(() => compositionSpec) }).strict(),
	z.object({ op: z.literal('set_slide_background'), slide_id: slideId, color: colorSchema }).strict(),
	z.object({ op: z.literal('update_notes'), slide_id: slideId, notes: z.string().max(16000).refine(value => Array.from(value).length <= 8000, 'Notes exceed 8000 Unicode scalars').meta({ maxLength: 8000 }) }).strict(),
	z.object({ op: z.literal('set_table_headers'), slide_id: slideId, element_id: slideId, policy: tableHeaders }).strict(),
	z.object({ op: z.literal('set_accessibility'), slide_id: slideId, element_id: slideId, metadata: accessibilitySchema.nullable() }).strict(),
	z.object({ op: z.literal('set_connector'), slide_id: slideId, id: slideId, connector: connectorSettingsSchema, frame: optional(frameSchema) }).strict(),
	z.object({ op: z.literal('set_picture_crop'), slide_id: slideId, id: slideId, crop: cropSchema }).strict(),
	z.object({ op: z.literal('set_hyperlink'), slide_id: slideId, id: slideId, link: z.string().max(2048).nullable() }).strict(),
	z.object({ op: z.literal('set_shape_adjustment'), slide_id: slideId, id: slideId, adjustment: visualSchema.shape.adjustments.unwrap().element }).strict(),
	z.object({ op: z.literal('add_picture'), slide_id: slideId, ...pictureInput }, pictureOnly).strict(),
	z.object({ op: z.literal('add_part'), slide_id: slideId, id: z.string().min(1).max(40), spec: z.lazy(() => partSpec) }).strict().describe('Managed part from part_catalog, chosen by relation: relationships, boundaries and handoffs use diagram/custom (data.kind "diagram"), flow/swimlane or correlation/c4-container rather than a list; more icons do not replace them, and an explicit no-diagram request wins.'),
	z.object({ op: z.literal('update_part'), slide_id: slideId, id: z.string().min(1).max(40), spec: z.lazy(() => partSpec) }).strict(),
	z.object({ op: z.literal('add_graph'), slide_id: slideId, id: z.string().min(1).max(40), spec: z.lazy(() => graphSpec), layout: optional(z.lazy(() => partLayout)) }).strict(),
	z.object({ op: z.literal('update_graph'), slide_id: slideId, id: z.string().min(1).max(40), spec: z.lazy(() => graphSpec) }).strict(),
	z.object({ op: z.literal('update_chart'), slide_id: slideId, id: slideId, kind: optional(chartKinds), categories: optional(z.array(z.string().max(80)).max(32)), series: optional(z.array(chartSeriesSchema).min(1).max(6)), options: optional(chartOptionsSchema), replace_options: optional(z.boolean()), frame: optional(frameSchema) }).strict(),
	z.object({ op: z.literal('remove_elements'), slide_id: slideId, ids: authoringIds }).strict(),
];
const iconNameDescription = ' Icon fields take an icon by name, such as {"name":"shield-check"}.';
// What discover_tools and get_tool_schema say about each operation. The first sentence says what it is for.
const operationTexts = {
	add_elements: 'Add 1-128 complete native elements at their final place: text, shapes, lines, connectors, pictures, tables, charts and groups. A chart needs only kind, categories and series with names and values: the core fills in series colors and the designed look (options.style), and charts[] in the answer shows what it stored. A table needs only rows and font_size: without format.cells the core sets column widths by content, padding, bold names and amounts at the right.',
	set_frame: 'Move or resize one element: its frame only, one operation for each element. Groups normalize child geometry and absolute table tracks scale; fonts and strokes remain unchanged. A managed part that only moves stays current; for another size give update_part a new layout.',
	set_text_style: 'Set font size, color, bold, italic and other RunStyle fields of whole texts on 1-128 distinct text/shape targets and their defaults. Retains unspecified paragraph/run attributes; in an opened deck they stay with the layout and master. Unlike apply_format, this is not format painting.',
	set_surface: 'Set fill, outline (stroke, stroke_width), opacity or gradient on 1-128 rect/shape/polygon targets. Omitted properties and rich text remain unchanged; null clears opacity/gradient. Outlines require shape/polygon.',
	set_effects: 'Set or clear shadow, glow, soft_edge and reflection on 1-128 visual targets. Omitted effects and rich text remain unchanged; null clears an effect. Retains geometry, z-order and reading order.',
	set_text_padding: 'Set inner text padding in slide pixels on 1-128 text/shape targets, or null for legacy defaults. Retains font sizes, rich runs, outer frames and native unknown content. Leaves a positive content area; validates locks and parent groups.',
	set_rich_text: 'Replace the paragraphs of a text or shape, with bullets, numbering, spacing and styled runs, from one source; core derives canonical plain text. Empty paragraphs clear the body. Keeps frame, padding and base text style, and in an opened deck the inherited style of each level. A text with dynamic fields, such as a page number, is refused: the tools refresh_fields and set_design_field change those.',
	compose_slide: 'Compose a designed page on a new empty slide of a generated document, from content without coordinates. Block mode stacks 1-3 coordinate-free blocks (cards, callout, rich text, steps, comparison, grid graph or a managed part) with a shared title/body/footer style and 24px default card padding. Pattern mode (pattern + slots) places blocks, including statement, quote, metric, label, image, table and chart, in the slots of a layout pattern resolved inside the deck design tokens: preset decks keep their master decorations, spacing, type scale and theme colors; runs are tagged ja-JP/en-US/ko-KR from their script. Cover, section, statement, quotation and closing patterns bring the art of the deck design and break headlines where a reader pauses; other slides show their number unless page_number is false. Graph blocks position nodes and retain managed metadata without returning coordinates for another call. Existing/native content is refused. Undersized slots and text overflow reject with the pattern fallback instead of shrinking text; managed parts keep their own layout rules. Use edit_slides to create empty targets, then batch compose_slide operations.' + iconNameDescription,
	set_slide_background: 'Set one slide background color and detach background inheritance.',
	update_notes: 'Set the speaker notes of one slide as plain text of up to 8000 Unicode scalars. Notes whose formatting this would flatten are refused; update_rich_notes edits those.',
	set_table_headers: 'Declare semantic table headers independently of first-row visual styling. Unknown/none/first_row/first_column/both. Merged associations require manual review; this is not PDF or WCAG certification.',
	set_accessibility: 'Set or remove the alternative text (alt text), title or decorative mark of an element for screen readers, after the element exists. Picture descriptions map to alt text; metadata is not nested in PartSpec/GraphSpec. Core budget is at least 65 seconds and size-aware up to 300 seconds for a batch; opt into progress and use a finite client deadline. Decorative is not accessibility certification.',
	set_connector: 'Replace all settings of a connector (line or arrow): color, width, ends and routing, optionally its frame. Omitted start/end/routing clear existing values; omitted flip_v becomes false. Visual properties remain unchanged.',
	set_picture_crop: 'Replace the crop of an existing picture. Omitted crop edges become zero; core validates the visible region.',
	set_hyperlink: 'Set or clear a text/shape hyperlink. Core validates allowed link targets without fetching them.',
	set_shape_adjustment: 'Set one named adjustment of a preset shape, such as the radius of its corners; the others stay. object_catalog lists the names and standard values of each shape. Core rejects other names and values outside the range.',
	add_picture: 'Add a picture (image, photo): embedded PNG/JPEG bytes with optional final frame/crop, from base64 or a registered asset_id, whose MIME type can be inferred. No linked images or execution.',
	add_part: 'Add a managed part from part_catalog, such as steps, a timeline, a matrix or a swimlane. Chosen by relation: relationships, boundaries and handoffs use diagram/custom (data.kind "diagram"), flow/swimlane or correlation/c4-container rather than a list; more icons do not replace them, and an explicit no-diagram request wins. Placement does not rearrange existing content.' + iconNameDescription,
	update_part: 'Update a managed part from its specification while retaining its placement. Give the entries of a list back with their ids. Rejects stale metadata after native edits; never restores a cached scene over external changes.' + iconNameDescription,
	add_graph: 'Add an architecture graph or another diagram of nodes and edges as native shapes and attached connectors. Does not rearrange existing slide objects.' + iconNameDescription,
	update_graph: 'Update a managed architecture graph from its specification. Preserves root placement and rejects stale metadata rather than overwriting external/manual changes.' + iconNameDescription,
	update_chart: 'Update an existing native chart element in place (kind, categories, series, options, optional replace_options and frame) without rebuilding the slide. Omitted fields are preserved (options merges non-empty fields by default, so a set value such as primary_axis.min stays until replace_options:true replaces/resets options; reverse:false turns an axis back); a series without a color keeps the one at its position. options.style.highlight:[2] makes the third category carry the message, [] clears it. A chart without a style keeps its plain look until the call sets one; replace_options keeps the size and color of a set look. Labels and axis settings that the look chose by itself follow a new kind or new data; yours stay where the new kind can have them, and CHART_SETTINGS_LEFT_OUT in renderWarnings names the others. chartEx constraints are re-validated. Data or style changes to an imported native chart are applied only when the chart and its workbook match what AISlide generates; otherwise the edit is rejected.',
	remove_elements: 'Remove (delete) 1-128 distinct top-level elements on one slide, cleaning up managed part records, bindings and review metadata. Elements that depend on them are removed too without being named: the children of a removed group and the connectors attached to a removed element. The response lists, per operation, the requested IDs and the cascaded IDs in removedElements; check cascaded before continuing and undo if it is not intended.',
};
const authoringOperations = z.array(z.discriminatedUnion('op', authoringVariants.map(variant => {
	const op = variant.shape.op.value;
	return (op === 'add_picture' ? withAssetReference(variant) : variant).meta(help(operationTexts[op]));
}))).min(1).max(128);
// What the tool list shows of apply_operations with its fields; the other operations and objects stand there by name.
const everydayEdits = [...authoringVariants.map(variant => variant.shape.op.value).filter(op => !['update_part', 'add_graph', 'update_graph', 'compose_slide', 'set_rich_text', 'update_chart'].includes(op)), 'text', 'rect', 'shape', 'connector'];
const objectInput = { id: slideId, kind: z.enum(['text', 'shape', 'table', 'chart', 'line', 'arrow']), preset: z.string().max(80).optional(), rows: z.number().int().min(1).max(12).optional(), columns: z.number().int().min(1).max(8).optional() };
const templateKind = z.enum(['potx', 'thmx']);
const templateSelectionSchema = z.object({ include_sample_slides: z.boolean().optional(), layout_ids: z.array(z.string().min(1).max(512)).max(32).optional(), layout_names: z.array(z.string().min(1).max(100)).max(32).optional(), master_ids: z.array(z.string().min(1).max(512)).max(8).optional(), master_names: z.array(z.string().min(1).max(100)).max(8).optional(), strip_sections: z.boolean().optional(), strip_transitions: z.boolean().describe('Remove slide transitions (p:transition) from the imported copy of the retained masters, layouts and sample slides. Default false; PowerPoint applies a master or layout transition to every slide that inherits it.').optional(), strip_animations: z.boolean().describe('Remove animations (p:timing) from the imported copy of the retained masters, layouts and sample slides. Default false.').optional(), source_sha256: z.string().regex(/^[0-9a-f]{64}$/).nullable().optional() }).strict()
	.refine(options => (options.layout_ids?.length ?? 0) + (options.layout_names?.length ?? 0) <= 32, 'Select at most 32 layouts')
	.refine(options => (options.master_ids?.length ?? 0) + (options.master_names?.length ?? 0) <= 8, 'Select at most eight masters');
const templateFilename = plainFilename(['potx', 'thmx'], 80, 5, 'Plain .potx/.thmx filename (NFC-normalized Unicode letters/digits, _, -; 1-80 stem scalars; <=255 UTF-8 bytes).');

const graphId = z.string().min(1).max(24).regex(/^[A-Za-z0-9_-]+$/, 'Use 1-24 ASCII letters, digits, - or _');
const graphPort = z.enum(['auto', 'top', 'left', 'bottom', 'right']);
const { graphIcon, graphPicture } = iconSchemas({ base64: z.string().min(1).max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().max(500), decorative: z.boolean().describe('true marks the picture decorative: alt must be empty. Drawing the part again keeps the mark. A prepared picture with neither is reported as image_alt_missing.'), asset_id: pictureHandle, color: colorSchema });
const graphLeftEdge = 'Left edge; x + width may not exceed the canvas width of 1152.';
const graphTopEdge = 'Top edge; at least 88 (the title band) unless show_title is false, and y + height may not exceed the canvas height of 512.';
const graphNode = z.object({ id: graphId, label: z.string().max(160), label_fit: z.enum(['wrap', 'shrink']).optional().describe('Default wrap is omitted: the label wraps at font_size, and one that is still too tall for the node is drawn smaller, down to 12px, with a GRAPH_NODE_LABEL_SHRUNK warning. Shrink prefers a single line down to 12px, preserves hard newlines, and may still wrap at the floor.'), detail: optional(z.string().max(480).refine(value => value.trim().length > 0 && Array.from(value).length <= 240, 'Detail requires 1-240 Unicode scalars and must not be blank').meta({ maxLength: 240 })), detail_font_size: optional(z.number().min(12).max(40)), detail_fit: z.enum(['wrap', 'shrink']).optional().describe('Default wrap is omitted and keeps the detail size, accepting a short last line. Shrink reduces the detail by 0.5px steps, down to 12px, to avoid a short last line and reports GRAPH_NODE_DETAIL_SHRUNK.'), text_align: optional(z.enum(['left', 'center', 'right'])), heading_bold: z.boolean().optional(), kind: z.enum(['rectangle', 'rounded_rectangle', 'ellipse', 'diamond', 'cylinder', 'cloud']).optional(), presentation: z.enum(['card', 'icon']).optional(), x: z.number().min(0).max(1088).describe(graphLeftEdge), y: z.number().min(0).max(472).describe(graphTopEdge), width: z.number().min(64).max(1152).optional(), height: z.number().min(40).max(512).optional(), fill: colorSchema.optional(), stroke: colorSchema.optional(), color: colorSchema.optional(), font_size: z.number().min(12).max(40).optional(), group: graphId.nullable().optional(), icon: graphIcon.nullable().optional() }).strict();
const graphLabelPlacement = z.object({ position: alpha, side: z.enum(['above', 'below']).optional(), offset: z.number().min(0).max(128).optional(), width: z.number().min(16).max(1152).optional().describe('The label wraps in this width.'), on_overlap: z.enum(['warn', 'error']).optional() }).strict();
const graphBadge = z.object({ number: z.number().int().min(1).max(99), position: alpha.optional(), size: z.number().min(16).max(64).optional(), font_size: z.number().min(8).max(32).optional(), fill: colorSchema.optional(), color: colorSchema.optional() }).strict();
const graphEdge = z.object({ id: graphId, source: graphId, target: graphId, source_port: graphPort.optional(), target_port: graphPort.optional(), label: z.string().max(64).optional(), route: z.enum(['straight', 'elbow', 'manual']).optional(), bend: optional(alpha).describe('Where an elbow between two opposite sides bends, as a share of its way; the middle by default.'), waypoints: z.array(z.tuple([z.number().min(0).max(1152), z.number().min(0).max(512)])).max(16).optional(), color: colorSchema.optional(), arrow: z.boolean().optional(), start_arrow: z.boolean().optional(), dashed: z.boolean().optional(), stroke_width: optional(z.number().min(0.5).max(12)), label_color: optional(colorSchema), label_font_size: optional(z.number().min(8).max(40)), source_offset: optional(z.number().min(-0.5).max(0.5)), target_offset: optional(z.number().min(-0.5).max(0.5)), label_placement: optional(graphLabelPlacement), badge: optional(graphBadge) }).strict();
const graphGroup = z.object({ id: graphId, label: z.string().max(64), x: z.number().min(0).max(1088).describe(graphLeftEdge), y: z.number().min(0).max(472).describe(graphTopEdge), width: z.number().min(64).max(1152), height: z.number().min(40).max(512), fill: colorSchema.optional(), stroke: colorSchema.optional(), parent: graphId.nullable().optional(), icon: graphIcon.nullable().optional(), padding: optional(z.number().min(0).max(64)), header_height: optional(z.number().min(20).max(128)), header_font_size: optional(z.number().min(8).max(32)), header_color: optional(colorSchema).describe('Header text RGB or theme color; omitted or null defaults to @dk1.') }).strict();
const graphSpec = z.object({ version: z.literal(1), title: z.string().max(80), subtitle: z.string().max(120).optional(), show_title: z.boolean().optional(), nodes: z.array(graphNode).min(1).max(48), edges: z.array(graphEdge).max(64).optional(), groups: z.array(graphGroup).max(16).optional(), arranged: z.boolean().optional().describe('Set by layout_graph and by the operation arrange.') }).strict().meta(onRequest('Nodes, edges and groups of a diagram; get_tool_schema with only:["graph"] shows them.', ['graph', 'diagram', 'add_graph', 'update_graph']));
const graphDirection = z.enum(['right', 'down']).optional().describe('Where the arrows lead; left out, the way that leaves the larger text');
const graphLayoutInput = graphSpec.omit({ nodes: true, groups: true, arranged: true }).extend({ nodes: z.array(graphNode.omit({ x: true, y: true, group: true }).extend({ group: graphId.optional().describe('The group that frames the node') })).min(1).max(48), groups: z.array(graphGroup.omit({ x: true, y: true, width: true, height: true })).max(16).optional().describe('Frames around the nodes that name them, at most four deep'), direction: graphDirection, columns: z.number().int().min(1).max(8).optional().describe('Only for a plain grid in input order, whatever the edges say') }).strict().meta(onRequest('Nodes, edges and groups without coordinates; get_tool_schema with only:["graph"] shows them.', ['graph']));
const graphSelection = z.array(graphId).min(1).max(120);
const graphOperations = z.array(z.discriminatedUnion('op', [
	z.object({ op: z.literal('put_node'), node: graphNode }).strict(),
	z.object({ op: z.literal('put_edge'), edge: graphEdge }).strict(),
	z.object({ op: z.literal('put_group'), group: graphGroup }).strict(),
	z.object({ op: z.literal('move'), ids: graphSelection, dx: z.number().min(-1152).max(1152), dy: z.number().min(-512).max(512) }).strict(),
	z.object({ op: z.literal('remove'), ids: graphSelection }).strict(),
	z.object({ op: z.literal('align'), ids: graphSelection, alignment: z.enum(['left', 'center', 'right', 'top', 'middle', 'bottom']) }).strict(),
	z.object({ op: z.literal('layout'), columns: z.number().int().min(1).max(8) }).strict(),
	z.object({ op: z.literal('arrange'), direction: graphDirection }).strict().describe('Arranges the whole graph anew along its edges; nodes keep their sizes, words and colors.'),
])).min(1).max(128);

const partValue = z.number().min(-1e15).max(1e15);
const partLabel = z.string().max(48);
const partItem = z.object({ label: partLabel, detail: z.string().max(120).optional(), value: partValue.nullable().optional() }).strict();
const comparisonPanel = z.object({
	label: z.string().min(1).max(128).refine(value => value.trim().length > 0 && Array.from(value).length <= 64, 'Panel label requires 1-64 Unicode scalars').meta({ maxLength: 64 }),
	items: z.array(z.object({ text: z.string().min(1).max(480).refine(value => value.trim().length > 0 && Array.from(value).length <= 240, 'Panel text requires 1-240 Unicode scalars').meta({ maxLength: 240 }), icon: optional(graphIcon) }).strict()).min(1).max(5),
	fill: optional(colorSchema), heading_fill: optional(colorSchema), heading_color: optional(colorSchema), accent: optional(colorSchema), icon_fill: optional(colorSchema), body_size: optional(z.number().min(16).max(28)),
}).strict();
// Rules on the shape of a text (its lines) or on how two arrays pair up. They are in the strict tree, which the tools that create or edit a
// document use and tools/list publishes. validate_guided_presentation accepts a violation and reports it as a diagnostic with its path
// (see lenientGuidedInput and ruleDiagnostics), so that tree is built without them.
const oneLinePattern = '^[^\\r\\n]*$';
const threeLinesPattern = '^[^\\r\\n]*(\\n[^\\r\\n]*){0,2}$';
const documentRule = (strict) => (schema, check, message, path) => strict ? schema.refine(check, { message, ...(path ? { path } : {}), params: { documentRule: true } }) : schema;
function buildPartSchemas(strict) {
const rule = documentRule(strict);
const briefingText = (maximum, name, required = false) => rule(z.string().max(maximum * 2).refine(value => Array.from(value).length <= maximum && (!required || value.trim().length > 0), required ? `${name} requires 1-${maximum} Unicode scalars` : `${name} exceeds ${maximum} Unicode scalars`), value => !value.includes('\r') && value.split('\n').length <= 3, `${name} allows at most three LF-separated lines`).meta({ ...(required ? { minLength: 1 } : {}), maxLength: maximum, pattern: threeLinesPattern });
const briefingPoints = z.array(briefingText(80, 'Point', true)).max(4);
const briefingBody = optional(z.number().min(14).max(22));
const briefingMessage = optional(z.object({ text: briefingText(120, 'Message text', true), detail: briefingText(160, 'Message detail').optional(), fill: optional(colorSchema), color: optional(colorSchema) }).strict());
// The entries of a list have IDs. The core checks their form.
const entryId = z.string().max(16).optional().describe('The name of this entry for later changes. Give it back with the entry; leave it out for a new one.');
const iconCard = z.object({ label: briefingText(48, 'Card label', true), caption: briefingText(64, 'Card caption').optional(), detail: briefingText(240, 'Card detail').optional(), points: briefingPoints.optional(), tag: briefingText(40, 'Card tag').optional(), icon: optional(graphIcon), accent: optional(colorSchema) }).strict();
const iconRow = z.object({ id: entryId, label: briefingText(60, 'Row label', true), detail: briefingText(200, 'Row detail').optional(), detail_emphasis: z.array(briefingText(200, 'Emphasized phrase', true)).max(4).optional().describe('Phrases of detail shown bold in the emphasis color; each must occur verbatim in detail and phrases may not overlap. Use it to fold a qualifier into the row it limits.'), icon: optional(graphIcon), accent: optional(colorSchema) }).strict();
const shiftRow = z.object({ from: briefingText(48, 'Shift from', true), to: briefingText(48, 'Shift to', true), caption: briefingText(64, 'Shift caption').optional(), detail: briefingText(200, 'Shift detail').optional() }).strict();
const stepCard = z.object({ label: briefingText(48, 'Step label', true), detail: briefingText(240, 'Step detail').optional(), points: briefingPoints.optional(), outcome: briefingText(64, 'Step outcome').optional(), image: optional(graphPicture), icon: optional(graphIcon) }).strict();
const agendaItem = z.object({ id: entryId, label: briefingText(60, 'Agenda label', true), detail: briefingText(120, 'Agenda detail').optional(), meta: rule(z.string().max(32).refine(value => Array.from(value).length <= 16, 'Agenda meta exceeds 16 Unicode scalars'), value => !/[\r\n]/.test(value), 'Agenda meta must be one line').meta({ maxLength: 16, pattern: oneLinePattern }).optional() }).strict();
const callout = z.object({ x: z.number().min(0).max(1).describe('0-1 fraction of the source image width from its left edge'), y: z.number().min(0).max(1).describe('0-1 fraction of the source image height from its top edge'), target_region: calloutRegionSchema.nullable().optional().describe('Exact source-relative UI rectangle supplied from the original, not an inferred crop extent'), label: briefingText(48, 'Callout label', true), detail: briefingText(200, 'Callout detail').optional() }).strict().refine(calloutInsideRegion, { message: 'Callout position must lie inside its target region', path: ['target_region'] });
const chartLine = (maximum, name) => rule(z.string().max(maximum), value => !/[\r\n]/.test(value), `${name} must be one line`).meta({ pattern: oneLinePattern });
const briefingLine = (maximum, name, required = false) => rule(briefingText(maximum, name, required), value => !value.includes('\n'), `${name} must be one line`).meta({ pattern: oneLinePattern });
const editorialStep = z.object({ id: entryId, label: briefingText(48, 'Open step label', true), detail: briefingText(160, 'Open step detail').optional() }).strict();
const roadmapPhase = z.object({ period: briefingLine(24, 'Roadmap period', true), label: briefingText(48, 'Roadmap label', true), detail: briefingText(160, 'Roadmap detail').optional(), points: briefingPoints.optional(), outcome: briefingText(64, 'Roadmap outcome').optional() }).strict();
const iconColumn = iconRow.omit({ id: true, detail_emphasis: true }).extend({
	label: briefingText(48, 'Icon column label', true),
	detail: briefingText(200, 'Icon column detail').optional(),
}).strict();
const factColumn = z.object({ value: briefingLine(24, 'Fact value', true).describe('Supplied verbatim text, never normalized or compared by area'), label: briefingText(48, 'Fact label', true), unit: briefingLine(12, 'Fact unit').optional(), detail: briefingText(160, 'Fact detail').optional(), qualifier: briefingText(100, 'Fact qualifier').optional() }).strict();
const imageColumn = z.object({ image: graphPicture, label: briefingText(48, 'Image column label', true), detail: briefingText(160, 'Image column detail').optional(), caption: briefingText(80, 'Image caption').optional() }).strict();
const partId = z.string().min(1).max(24).regex(/^[A-Za-z0-9_-]+$/, 'Use 1-24 ASCII letters, digits, - or _');
const kpiCard = z.object({ label: briefingText(48, 'KPI label', true), value: briefingLine(16, 'KPI value', true), unit: briefingLine(12, 'KPI unit').optional(), delta: briefingText(40, 'KPI delta').optional(), status: z.enum(['neutral', 'good', 'bad']).optional(), accent: optional(colorSchema), comparison: briefingText(60, 'KPI comparison').optional() }).strict();
const bulletRow = z.object({ label: briefingText(40, 'Bullet label', true), actual: z.number().min(0).max(1e15), target: z.number().min(0).max(1e15), ranges: z.array(z.number().gt(0).max(1e15)).min(1).max(3).describe('Ascending qualitative limits; the last is the axis maximum'), unit: briefingLine(8, 'Bullet unit').optional(), note: briefingText(80, 'Bullet note').optional(), lower_is_better: z.boolean().optional() }).strict();
const riskItem = z.object({ id: briefingLine(3, 'Risk id', true), label: briefingLine(48, 'Risk label', true), likelihood: z.number().int().min(1).max(5), impact: z.number().int().min(1).max(5), action: briefingText(80, 'Risk action').optional() }).strict();
const fishboneCategory = z.object({ label: briefingLine(20, 'Fishbone category', true), causes: z.array(z.object({ text: briefingLine(28, 'Fishbone cause', true), focus: z.boolean().optional() }).strict()).min(1).max(3) }).strict();
const swimlaneStep = z.object({ id: partId, label: briefingText(40, 'Swimlane step', true), lane: z.number().int().min(0).max(4), shape: z.enum(['task', 'decision', 'event']).optional(), column: optional(z.number().int().min(0).max(6)) }).strict();
const swimlaneFlow = z.object({ from: partId, to: partId, label: briefingLine(16, 'Swimlane flow label').optional(), exception: z.boolean().optional().describe('Return or rework flow: dashed, routed through lane channels and column gutters and excluded from column ordering') }).strict();
const sequenceParticipant = z.object({ id: partId, label: briefingLine(24, 'Sequence participant label', true) }).strict();
const sequenceMessage = z.object({ from: partId, to: partId, label: briefingLine(40, 'Sequence message label', true), reply: z.boolean().optional().describe('Return message: dashed arrow') }).strict().describe('from and to are participant ids; the same id in both draws a loop beside that lifeline');
const architectureElement = z.object({ id: partId, label: briefingLine(32, 'Architecture label', true), kind: z.enum(['person', 'container', 'database', 'external']), detail: briefingLine(48, 'Architecture detail').optional() }).strict();
const businessData = [
	z.object({ kind: z.literal('kpi_cards'), cards: z.array(kpiCard).min(1).max(8), columns: optional(z.number().int().min(1).max(4)), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('bullet_graphs'), rows: z.array(bulletRow).min(1).max(6), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('variance'), rows: z.array(z.object({ label: briefingLine(32, 'Variance label', true), plan: partValue, actual: partValue }).strict()).min(2).max(10), unit: briefingLine(8, 'Variance unit').optional(), plan_label: briefingLine(16, 'plan_label').optional(), actual_label: briefingLine(16, 'actual_label').optional(), variance_label: briefingLine(16, 'variance_label').optional(), total_label: briefingLine(24, 'total_label').optional(), lower_is_better: z.boolean().optional(), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('harvey_matrix'), columns: z.array(briefingText(24, 'Harvey column', true)).min(2).max(6), rows: z.array(z.object({ label: briefingLine(40, 'Harvey row', true), levels: z.array(z.number().int().min(0).max(4)).min(2).max(6) }).strict()).min(2).max(8), legend: z.array(briefingLine(20, 'Harvey legend', true)).length(5).optional(), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('heatmap'), columns: z.array(briefingLine(16, 'Heatmap column', true)).min(2).max(12), rows: z.array(z.object({ label: briefingLine(32, 'Heatmap row', true), values: z.array(partValue).min(2).max(12) }).strict()).min(2).max(10), unit: briefingLine(4, 'Heatmap unit').optional(), midpoint: optional(partValue), lower_is_better: z.boolean().optional(), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('raci'), roles: z.array(briefingText(20, 'RACI role', true)).min(2).max(8), tasks: z.array(z.object({ label: briefingLine(48, 'RACI task', true), assignments: z.array(z.enum(['', 'R', 'A', 'C', 'I', 'A/R'])).min(2).max(8) }).strict()).min(2).max(10), legend: z.array(briefingLine(24, 'RACI legend', true)).length(4).optional(), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('risk_matrix'), risks: z.array(riskItem).min(1).max(10), likelihood_label: briefingLine(24, 'likelihood_label').optional(), impact_label: briefingLine(24, 'impact_label').optional(), zone_labels: z.array(briefingLine(16, 'Zone label', true)).length(4).optional(), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('pareto'), items: z.array(z.object({ label: briefingLine(24, 'Pareto label', true), value: z.number().min(0).max(1e15) }).strict()).min(3).max(12), value_label: briefingLine(24, 'value_label').optional(), cumulative_label: briefingLine(24, 'cumulative_label').optional(), threshold: optional(z.number().gt(0).lt(1)), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('control_chart'), labels: z.array(briefingLine(12, 'Control chart label', true)).min(5).max(32), values: z.array(partValue).min(5).max(32), series_label: briefingLine(24, 'series_label').optional(), center: optional(partValue), upper: optional(partValue), lower: optional(partValue), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('fishbone'), effect: briefingText(60, 'Fishbone effect', true), categories: z.array(fishboneCategory).min(2).max(6), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('swimlane'), lanes: z.array(briefingLine(24, 'Swimlane lane', true)).min(2).max(5), steps: z.array(swimlaneStep).min(2).max(16), flows: z.array(swimlaneFlow).min(1).max(24) }).strict(),
	z.object({ kind: z.literal('sequence'), participants: z.array(sequenceParticipant).min(2).max(6), messages: z.array(sequenceMessage).min(1).max(12) }).strict(),
	z.object({ kind: z.literal('sankey'), nodes: z.array(z.object({ id: partId, label: briefingLine(24, 'Sankey label', true), color: optional(colorSchema) }).strict()).min(2).max(16), links: z.array(z.object({ from: partId, to: partId, value: z.number().gt(0).max(1e15) }).strict()).min(1).max(32), unit: briefingLine(8, 'Sankey unit').optional(), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('journey'), stages: z.array(briefingLine(20, 'Journey stage', true)).min(2).max(6), rows: z.array(z.object({ label: briefingLine(16, 'Journey row', true), cells: z.array(briefingText(60, 'Journey cell')).min(2).max(6), boxed: z.boolean().optional() }).strict()).min(1).max(4), emotions: z.array(z.number().int().min(-2).max(2)).max(6).optional(), emotion_label: briefingLine(16, 'emotion_label').optional(), emotion_notes: z.array(briefingText(32, 'Journey emotion note')).max(6).optional(), highlight: optional(z.number().int().min(0).max(5)), message: briefingMessage }).strict(),
	z.object({ kind: z.literal('architecture'), system: briefingLine(40, 'Architecture system', true), elements: z.array(architectureElement).min(2).max(12), relations: z.array(z.object({ from: partId, to: partId, label: briefingLine(24, 'Architecture relation label').optional() }).strict()).min(1).max(16) }).strict(),
];
const share = z.number().min(0).max(1);
const day = (required = false) => required ? z.string().regex(/^\d{4}-\d{2}-\d{2}$/, 'Use YYYY-MM-DD') : z.string().regex(/^(\d{4}-\d{2}-\d{2})?$/, 'Use YYYY-MM-DD').optional();
const ownWords = (maximum, names, limits = {}) => optional(z.object(Object.fromEntries(names.map(name => [name, briefingLine(limits[name] ?? maximum, name).optional()]))).strict());
const stackItem = z.object({ label: briefingLine(28, 'Component', true), emphasis: z.boolean().optional() }).strict();
const codeLine = z.number().int().min(1).max(18);
const figureData = [
	z.object({ kind: z.literal('schedule'), start: day(), end: day(), scale: optional(z.enum(['week', 'month', 'quarter'])), today: day(),
		tasks: z.array(z.object({ label: briefingLine(40, 'Task', true), start: day(true), end: day(true), group: briefingLine(32, 'Task group').optional(), status: z.enum(['planned', 'active', 'done', 'late']).optional(), progress: optional(share), owner: briefingLine(12, 'Task owner').optional() }).strict()).min(1).max(10),
		milestones: z.array(z.object({ label: briefingLine(24, 'Milestone', true), date: day(true), task: briefingLine(40, 'Milestone task').optional() }).strict()).max(6).optional(),
		legend: optional(z.boolean()), words: ownWords(16, ['planned', 'active', 'done', 'late', 'today', 'milestones']) }).strict(),
	z.object({ kind: z.literal('milestones'), events: z.array(z.object({ id: entryId, date: briefingLine(16, 'Event date', true), label: briefingLine(40, 'Event', true), detail: briefingText(100, 'Event detail').optional(), emphasis: z.boolean().optional() }).strict()).min(2).max(8), spacing: z.enum(['equal', 'proportional']).optional() }).strict(),
	z.object({ kind: z.literal('checks'), columns: z.array(z.object({ label: briefingLine(24, 'Check column', true), highlight: z.boolean().optional() }).strict()).min(2).max(5),
		rows: z.array(z.object({ label: briefingLine(48, 'Check row', true), cells: z.array(briefingLine(12, 'Cell', true)).min(2).max(5).describe('One per column: yes, partial, no or na draws a mark, other text is shown') }).strict()).min(2).max(8),
		corner_label: briefingLine(24, 'corner_label').optional(), legend: optional(z.boolean()), note: briefingLine(120, 'Note').optional(), words: ownWords(20, ['yes', 'partial', 'no', 'na']) }).strict(),
	z.object({ kind: z.literal('quadrant'), ...Object.fromEntries(['x_axis', 'y_axis'].map(name => [name, z.object({ label: briefingLine(24, 'Axis label', true), low: briefingLine(12, 'Axis low').optional(), high: briefingLine(12, 'Axis high').optional() }).strict()])),
		quadrants: z.array(briefingLine(24, 'Quadrant name')).max(4).optional().describe('None or four: top left, top right, bottom left, bottom right'), highlight: optional(z.enum(['top_left', 'top_right', 'bottom_left', 'bottom_right'])),
		items: z.array(z.object({ label: briefingLine(32, 'Quadrant item', true), x: share, y: share, detail: briefingText(80, 'Item detail').optional(), emphasis: z.boolean().optional() }).strict()).min(1).max(8) }).strict(),
	z.object({ kind: z.literal('swot'), panels: z.array(z.object({ heading: briefingLine(24, 'Panel heading').optional(), points: z.array(briefingText(80, 'Point', true)).min(1).max(4), emphasis: z.boolean().optional() }).strict()).length(4), columns: z.array(briefingLine(16, 'Column name', true)).max(2).optional(), rows: z.array(briefingLine(16, 'Row name', true)).max(2).optional() }).strict(),
	z.object({ kind: z.literal('pros_cons'), pros: z.array(briefingText(100, 'Pro', true)).min(1).max(6), cons: z.array(briefingText(100, 'Con', true)).min(1).max(6), pros_label: briefingLine(24, 'pros_label').optional(), cons_label: briefingLine(24, 'cons_label').optional(), verdict: briefingText(120, 'Verdict').optional() }).strict(),
	z.object({ kind: z.literal('checklist'), items: z.array(z.object({ label: briefingLine(60, 'Checklist item', true), detail: briefingText(100, 'Item detail').optional(), status: z.enum(['open', 'done', 'blocked', 'na']).optional(), owner: briefingLine(16, 'Item owner').optional(), due: briefingLine(12, 'Due date').optional() }).strict()).min(2).max(8), legend: optional(z.boolean()), words: ownWords(20, ['done', 'open', 'blocked', 'na', 'owner', 'due'], { owner: 12, due: 12 }) }).strict(),
	z.object({ kind: z.literal('stack'), layers: z.array(z.object({ label: briefingLine(24, 'Layer', true), detail: briefingText(80, 'Layer detail').optional(), items: z.array(stackItem).max(5).optional(), emphasis: z.boolean().optional(), icon: optional(graphIcon) }).strict()).min(2).max(6), side: optional(z.object({ label: briefingLine(24, 'Pillar', true), items: z.array(stackItem).max(4).optional(), position: z.enum(['right', 'left']).optional(), emphasis: z.boolean().optional() }).strict()) }).strict(),
	z.object({ kind: z.literal('org_chart'), nodes: z.array(z.object({ id: partId, parent: optional(partId), name: briefingLine(32, 'Name', true), role: briefingLine(48, 'Role').optional(), emphasis: z.boolean().optional(), assistant: z.boolean().optional() }).strict()).min(2).max(15) }).strict(),
	z.object({ kind: z.literal('code'), code: z.string().min(1).max(1458).describe('At most 18 lines of 80 columns; a full-width character is two'), language: briefingLine(16, 'Language').optional(), caption: briefingLine(80, 'Caption').optional(), style: z.enum(['code', 'terminal']).optional(), line_numbers: z.boolean().optional(), highlight: z.array(z.object({ from: codeLine, to: codeLine }).strict()).max(4).optional(), callouts: z.array(z.object({ line: codeLine, text: briefingText(100, 'Callout text', true) }).strict()).max(4).optional() }).strict(),
];
// A recipe that shows one of these figures takes its data in the words of the figure (crates/aislide-core/src/recipe_figures.rs).
const dataOf = kind => [...businessData, ...figureData].find(({ shape }) => shape.kind.value === kind).shape;
const recipeFigures = [
	z.object({ kind: z.literal('option_comparison'), criterion_heading: dataOf('checks').corner_label, options: z.array(dataOf('checks').columns.element).min(2).max(8),
		criteria: z.array(dataOf('checks').rows.element.extend({ cells: z.array(briefingLine(12, 'Cell', true)).min(2).max(8).describe('One per option: yes, partial, no, na or a short fact for check-matrix, a level from 0 to 4 for rated-matrix') })).min(2).max(8),
		scale: z.array(briefingLine(20, 'Scale word', true)).max(5).optional().describe('rated-matrix only: the five words for levels 0 to 4') }).strict(),
	z.object({ kind: z.literal('milestone_plan'), events: z.array(dataOf('milestones').events.element).min(1).max(8), tasks: z.array(dataOf('schedule').tasks.element).max(10).optional().describe('dated-schedule only, which takes every date as YYYY-MM-DD'), today: day() }).strict(),
	z.object({ kind: z.literal('process_handoff'), lanes: dataOf('swimlane').lanes, steps: z.array(swimlaneStep).min(2).max(12), flows: z.array(swimlaneFlow).max(24).optional().describe('Omit when each step passes on to the next one') }).strict(),
	z.object({ kind: z.literal('peer_concepts'), peers: z.array(iconCard).min(2).max(6) }).strict(),
	z.object({ kind: z.literal('architecture_overview'), layers: z.array(dataOf('stack').layers.element).max(6).optional().describe('layered-stack only, as side'), side: dataOf('stack').side,
		system: briefingLine(40, 'Architecture system').optional().describe('container-diagram only, as elements and relations'), elements: z.array(architectureElement).max(12).optional(), relations: z.array(dataOf('architecture').relations.element).max(16).optional() }).strict(),
];
const interactiveId = z.string().min(1).max(32).regex(/^[A-Za-z0-9_-]+$/);
const interactiveState = z.object({
	selected_id: interactiveId, group_id: optional(interactiveId), dimension: z.number().int().min(0).max(3).optional(),
	scale: z.enum(['linear', 'logarithmic']).optional(),
}).strict();
const interactiveSpec = z.object({
	version: z.literal(1), template: z.enum(['summary', 'dashboard', 'timeline', 'comparison', 'map']),
	appearance: z.enum(['plain', 'showcase']).optional(),
	source: z.string().min(1).max(240), groups: z.array(z.object({ id: interactiveId, label: z.string().min(1).max(32) }).strict()).max(4).optional(),
	dimensions: z.array(z.string().min(1).max(32)).max(4).optional(),
	items: z.array(z.object({
		id: interactiveId, label: z.string().min(1).max(48), detail: z.string().min(1).max(300), action: z.string().max(160).optional(),
		group_id: optional(interactiveId), value: optional(z.number().finite().min(0).max(1e15)), unit: z.string().max(16).optional(),
		values: z.array(z.string().min(1).max(96)).max(4).optional(),
		metrics: z.array(z.object({ label: z.string().min(1).max(32), value: z.string().min(1).max(24), qualifier: z.string().min(1).max(80) }).strict()).max(3).optional(),
	}).strict()).min(2).max(8), initial_state: interactiveState,
}).strict();
const partData = z.discriminatedUnion('kind', [
	z.object({ kind: z.literal('interactive'), spec: interactiveSpec }).strict(),
	rule(z.object({ kind: z.literal('comparison_panels'), panels: z.array(comparisonPanel).length(2).describe('Exactly two panels. Both panels must have the same number of items.'), transition: z.boolean().optional() }).strict(), value => value.panels.length === 2 && value.panels[0].items.length === value.panels[1].items.length, 'Comparison panels require paired row counts', ['panels', 1, 'items']),
	z.object({ kind: z.literal('icon_cards'), cards: z.array(iconCard).min(2).max(6), columns: optional(z.number().int().min(2).max(4)), numbered: z.boolean().optional(), body_size: briefingBody, message: briefingMessage }).strict()
		.refine(value => { const columns = value.columns ?? (value.cards.length <= 4 ? value.cards.length : 3); return columns <= value.cards.length && Math.ceil(value.cards.length / columns) <= 2; }, { message: 'Icon cards require at most the card count in columns and at most two rows', path: ['columns'] }),
	z.object({ kind: z.literal('icon_rows'), rows: z.array(iconRow).min(2).max(6), boxed: z.boolean().optional(), body_size: briefingBody, message: briefingMessage }).strict(),
	z.object({ kind: z.literal('shift_rows'), from_label: briefingText(24, 'from_label').optional(), to_label: briefingText(24, 'to_label').optional(), rows: z.array(shiftRow).min(2).max(5), accent: optional(colorSchema), body_size: briefingBody, message: briefingMessage }).strict(),
	z.object({ kind: z.literal('step_cards'), steps: z.array(stepCard).min(2).max(4), step_label: z.string().max(24).refine(value => Array.from(value).length <= 12 && !/[\r\n]/.test(value), 'step_label requires one line of at most 12 Unicode scalars').meta({ maxLength: 12 }).optional(), accent: optional(colorSchema), body_size: briefingBody, message: briefingMessage }).strict(),
	z.object({ kind: z.literal('agenda'), items: z.array(agendaItem).min(2).max(7), accent: optional(colorSchema), body_size: briefingBody }).strict(),
	z.object({ kind: z.literal('screenshot_callouts'), image: graphPicture, callouts: z.array(callout).min(1).max(6), detail_views: z.boolean().optional().describe('Keep the complete original plus readable cropped details for 1-3 supplied locations; markers stay outside the original. Overflow requires splitting pages.'), accent: optional(colorSchema), body_size: briefingBody, message: briefingMessage }).strict(),
	z.object({ kind: z.literal('open_steps'), steps: z.array(editorialStep).min(2).max(5), accent: optional(colorSchema) }).strict(),
	z.object({ kind: z.literal('rail_steps'), steps: z.array(editorialStep).min(2).max(5), accent: optional(colorSchema), body_size: briefingBody }).strict(),
	z.object({ kind: z.literal('roadmap'), phases: z.array(roadmapPhase).min(2).max(4), accent: optional(colorSchema) }).strict(),
	z.object({ kind: z.literal('icon_columns'), items: z.array(iconColumn).min(2).max(4) }).strict(),
	z.object({ kind: z.literal('fact_columns'), items: z.array(factColumn).min(2).max(6), columns: optional(z.number().int().min(2).max(3)), accent: optional(colorSchema), body_size: briefingBody }).strict()
		.refine(value => { const count = value.items.length; const columns = value.columns ?? (count <= 3 ? count : count === 4 ? 2 : 3); return columns <= count && Math.ceil(count / columns) <= 2; }, { message: 'Fact columns require at most two rows', path: ['columns'] }),
	z.object({ kind: z.literal('image_columns'), items: z.array(imageColumn).min(2).max(4) }).strict(),
	...businessData,
	...figureData,
	z.object({ kind: z.literal('chart'), categories: z.array(chartLine(32, 'Chart category')).min(1).max(32).describe('1-32 categories; all points are retained and crowded axis labels may be thinned during preview.'), series: z.array(z.object({ name: chartLine(32, 'Chart series name'), values: z.array(partValue).min(1).max(32) }).strict()).min(1).max(4), x_axis: chartLine(60, 'x_axis').optional(), y_axis: chartLine(60, 'y_axis').optional() }).strict(),
	z.object({ kind: z.literal('items'), items: z.array(partItem).min(2).max(12), center: partLabel.optional() }).strict(),
	z.object({ kind: z.literal('tree'), nodes: z.array(z.object({ id: z.string().min(1).max(32), label: z.string().max(40), parent: z.string().max(32).nullable().optional() }).strict()).min(2).max(12) }).strict(),
	z.object({ kind: z.literal('network'), nodes: z.array(partItem).min(2).max(6), edges: z.array(z.object({ from: z.number().int().min(0).max(5), to: z.number().int().min(0).max(5), label: z.string().max(24).optional() }).strict()).min(1).max(12) }).strict(),
	z.object({ kind: z.literal('matrix'), corner_label: z.string().max(96).refine(value => Array.from(value).length <= 48, 'Corner label exceeds 48 Unicode scalars').meta({ maxLength: 48 }).optional().describe('At most 48 Unicode scalars. Omitted defaults to empty; core omits empty labels from serialization.'), rows: z.array(partLabel).min(2).max(4), columns: z.array(partLabel).min(2).max(4), cells: z.array(z.array(partLabel).min(2).max(4)).min(2).max(4) }).strict(),
	z.object({ kind: z.literal('groups'), groups: z.array(z.object({ label: z.string().max(32), items: z.array(z.string().max(40)).min(1).max(5) }).strict()).min(2).max(6) }).strict(),
	z.object({ kind: z.literal('timeline'), periods: z.array(z.string().max(16)).min(2).max(12), tasks: z.array(z.object({ label: z.string().max(32), start: z.number().int().min(0).max(11), end: z.number().int().min(1).max(12), progress: z.number().min(0).max(1).optional() }).strict()).min(1).max(8) }).strict(),
	z.object({ kind: z.literal('waterfall'), steps: z.array(z.object({ label: z.string().max(32), value: partValue, total: z.boolean().optional() }).strict()).min(2).max(10), unit: z.string().max(24).optional() }).strict(),
	z.object({ kind: z.literal('map'), points: z.array(z.object({ label: z.string().max(32), longitude: z.number().min(-180).max(180), latitude: z.number().min(-85).max(85), value: z.number().min(0).max(1e15).nullable().optional() }).strict()).min(1).max(8) }).strict(),
	z.object({ kind: z.literal('diagram'), graph: graphSpec }).strict(),
]).meta(onRequest('Depends on kind: part_catalog({preset_id}) returns an example of it and its limits (data_schema).', undefined, { brief: true }));
const partLayout = frameSchema.extend({ x: padding, y: padding, show_title: z.boolean().optional().describe('Default true: the part draws its own title band and needs a nonempty spec.title. Set false where the slide has a title: the body then takes the band, and spec.title is kept.'), fit: z.enum(['stretch', 'contain']).optional().describe('stretch (default) scales each axis to the frame; contain scales uniformly and centers, keeping circles round') }).strict();
const partSpec = z.object({ version: z.literal(1), preset: z.string().min(1).max(100), title: z.string().max(80), subtitle: z.string().max(120).optional(), data: partData, layout: optional(partLayout) }).strict();
return { partLayout, partData, partSpec, interactiveState, recipeFigures };
}
const { partLayout, partData, partSpec, interactiveState, recipeFigures } = buildPartSchemas(true);
recipeSelection.input = recipeInput.extend({ data: z.discriminatedUnion('kind', [...recipeInput.shape.data.options, ...recipeFigures]) });
const { partSpec: lenientPartSpec } = buildPartSchemas(false);

// The outline of compile_report. The core checks what each layout takes and names the field, so this schema holds the forms and the lengths.
const reportText = (maximum, name) => z.string().max(maximum * 2).refine(value => Array.from(value).length <= maximum, `${name} exceeds ${maximum} Unicode scalars`).meta({ maxLength: maximum });
const reportIcon = optional(graphIcon.meta(onRequest('{"name":"shield-check"}, an icon by name (lucide_icons finds names), or the asset_id of a prepared one; get_tool_schema with only:["icon"] shows the other fields.', ['icon'])));
const reportId = z.string().max(16).optional();
const pictureFocus = optional(z.tuple([z.number().min(0).max(1), z.number().min(0).max(1)])).describe('The point that stays in view when the picture is cut to its frame, as parts of width and height; default [0.5,0.5]');
const reportSection = z.object({
	id: reportId,
	title: z.string().max(100),
	layout: z.enum(['cover', 'agenda', 'section', 'columns', 'process', 'timeline', 'metrics', 'table', 'chart', 'image', 'diagram', 'quote', 'statement', 'closing']).describe('cover: subtitle and period of the report, one line of body. agenda: items, or without them the titles of the section slides. section: divider between chapters. columns: 2-6 items side by side. process: 2-6 items in order. timeline: 2-8 items with their date. metrics: 1-4, with a chart below 2-4 of them if there is one. table: rows, the first is the header. chart: with 1-4 items as findings. image: with body or 1-4 items beside it. diagram: part or graph. quote: body holds the words and then who said them. statement: one sentence. closing: 2-4 items as next steps under the title, with body as the line between them, or thanks in body.'),
	body: z.array(reportText(240, 'Body text')).max(4).default([]).describe('With items or a table one sentence below them, else the text of the slide'),
	items: z.array(z.object({ id: reportId, label: reportText(80, 'Item label'), detail: reportText(240, 'Item detail').optional(), date: reportText(16, 'Item date').optional().describe('Only timeline (2027-04, 2027-04-01 or a short text), agenda and closing'), icon: reportIcon }).strict()).max(8).optional(),
	metrics: z.array(z.object({ id: reportId, label: z.string().max(48), value: z.string().max(20).describe('With its unit'), detail: reportText(120, 'Metric detail').optional().describe('What it is compared with'), icon: reportIcon }).strict()).max(4).default([]),
	rows: z.array(z.array(z.string().max(200)).min(1).max(8)).max(12).default([]),
	chart: chartSchema.extend({ series: z.array(chartSeriesSchema.extend({ color: colorSchema.optional().describe('A theme slot such as @accent3; without it the design chooses') }).strict()).min(1).max(6), options: chartOptionsSchema.meta(onRequest('Rarely needed, but a waterfall takes {"waterfall_totals":[0,4]}, the categories that are totals; get_tool_schema with only:["chart"] shows the rest.', ['chart'])).optional() }).optional(),
	highlight: optional(z.number().int().min(0).max(31)).describe('What the slide is about, counted from 0: a column of the table, a category of the chart or an item of the timeline'),
	part: optional(z.object({ preset: z.string().min(1).max(100).describe('From part_catalog, such as flow/swimlane, gantt-chart/schedule, matrix/swot, tree/org-chart or flow/sankey'), data: partData }).strict()),
	graph: optional(graphLayoutInput.pick({ nodes: true, edges: true, groups: true, direction: true, columns: true }).meta(onRequest('{"nodes":[{"id","label","group"}],"edges":[{"id","source","target","label"}],"groups":[{"id","label"}]}, arranged along its arrows; get_tool_schema with only:["graph"] shows all fields.', ['graph']))),
	image: optional(withAssetReference(z.object({ base64: z.string().min(1).max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().max(500), caption: z.string().max(200).optional(), arrangement: optional(z.enum(['half', 'full', 'band'])).describe('Cover, section, statement, quote and closing only'), focus: pictureFocus }, pictureOnly).strict()).meta(onRequest('{"asset_id","alt","caption"}: a picture from register_asset. A cover, section, statement, quote or closing takes one too, or a preset photo, {"asset_id":"photo:meeting","alt":""}: meeting, team, desk, office, city, technology, finance, logistics, factory, construction, shop, cafe, energy, health, sky, stars, sea, mountain, forest, morning, road, books, community, food (preset_photos describes them); with arrangement (half beside the words, full under them, band above), no caption. get_tool_schema with only:["image"] shows all fields.', ['image']))),
	source: reportText(180, 'Source').optional().describe('Shown at the foot of the slide'),
	notes: z.string().max(4000).optional().describe('Speaker notes; without them the body'),
}).strict().superRefine((value, context) => {
	if (value.layout !== 'process' || value.items?.length) return;
	if (value.body.length < 2) context.addIssue({ code: 'custom', path: [value.body.length ? 'body' : 'items'], message: `Process requires 2-6 items, or 2-4 steps in body; actual=${value.body.length}` });
	for (const [index, text] of value.body.entries()) {
		const count = Array.from(text).length;
		if (count > 80) context.addIssue({ code: 'custom', path: ['body', index], message: `Process step text: actual=${count} Unicode scalars, limit=80` });
	}
}).meta({ allOf: [{ if: { properties: { layout: { const: 'process' } }, required: ['layout'], not: { required: ['items'] } }, then: { required: ['body'], properties: { body: { minItems: 2, maxItems: 4, items: { maxLength: 80 } } } } }] });
const reportSchema = z.object({ title: shortText, subtitle: z.string().max(200), period: z.string().max(80), source: z.string().max(1200).describe('For the notes of every slide'), sections: z.array(reportSection).min(1).max(CAPACITY_PROFILES.large.slides) }).strict();
const compositionBlocks = [
	z.object({ kind: z.literal('cards'), items: z.array(z.object({ label: z.string().max(80), detail: z.string().max(400).optional(), icon: optional(graphIcon).describe('Pattern mode only. All cards of a row, or none, read best with one') }).strict()).min(1).max(6), columns: z.number().int().min(1).max(3).optional() }).strict(),
	z.object({ kind: z.literal('callout'), text: z.string().max(400) }).strict(),
	z.object({ kind: z.literal('text'), paragraphs: paragraphsSchema }).strict(),
	z.object({ kind: z.literal('steps'), items: z.array(partItem).min(2).max(12) }).strict(),
	z.object({ kind: z.literal('comparison'), rows: z.array(partLabel).min(2).max(4), columns: z.array(partLabel).min(2).max(4), cells: z.array(z.array(partLabel).min(2).max(4)).min(2).max(4), corner_label: partLabel.optional() }).strict(),
	z.object({ kind: z.literal('part'), spec: partSpec.omit({ layout: true }), show_title: z.boolean().optional().describe('Set false to omit the internal part title band (88px; 80px for interactive parts) when the slide already has a title; spec.title is still kept in the part metadata. Defaults to false for a blank title, otherwise true; true with a blank title is rejected, as by add_part and create_part. A blank title of diagram/custom takes that of data.graph first.') }).strict(),
	z.object({ kind: z.literal('graph'), input: graphLayoutInput }).strict(),
];
const patternBlocks = [
	z.object({ kind: z.literal('emphasis'), paragraphs: paragraphsSchema, emphasis: emphasisSchema.optional().describe('Select inline, rule, outline, tint, closing or solid by supplied strength and relationship; explicit style overrides auto, and closing and solid are never chosen automatically. component_styles lists use_when and avoid_when for each style and message_placements for lead, bottom, fold_into_body and none. The lead-message slot accepts only inline or rule. No semantic inference.') }).strict(),
	z.object({ kind: z.literal('statement'), text: z.string().min(1).max(400) }).strict(),
	z.object({ kind: z.literal('quote'), text: z.string().min(1).max(400), attribution: z.string().max(200).optional().describe('Fills the pattern attribution slot when it exists, otherwise renders below the quote. Quotations require an attribution here or in that slot; no quotation marks are added.') }).strict(),
	z.object({ kind: z.literal('metric'), value: z.string().min(1).max(40), label: z.string().min(1).max(120), detail: z.string().max(240).optional(), icon: optional(graphIcon) }).strict(),
	z.object({ kind: z.literal('label'), text: z.string().min(1).max(200) }).strict(),
	withAssetReference(z.object({ kind: z.literal('image'), base64: z.string().min(1).max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().min(1).max(500), fit: z.enum(['auto', 'contain', 'cover']).optional().describe('auto (default) fills the slot with a photo (JPEG) that loses at most 15% on each side by it, else shows the whole image; contain always keeps the whole image centered; cover crops symmetrically to fill the slot'), caption: z.string().max(200).optional().describe('Shown below the image; patterns with a caption slot take it there instead') }, pictureOnly).strict()),
	withAssetReference(z.object({ kind: z.literal('picture'), base64: z.string().min(1).max(1398104), mime_type: z.enum(['image/png', 'image/jpeg']), alt: z.string().max(500).optional().describe('Empty for a picture that is there for the mood alone'), arrangement: optional(z.enum(['half', 'full', 'band'])).describe('half: beside the words (default). full: under them, with a veil that keeps them readable (default of structure/closing). band: above them'), focus: pictureFocus }, pictureOnly).strict()).describe('Only slot picture of structure/cover, structure/section, focus/statement, text/quote and structure/closing'),
	z.object({ kind: z.literal('table'), rows: z.array(z.array(z.string().max(200)).min(1).max(8)).min(1).max(12), highlight: optional(z.number().int().min(1).max(7)).describe('The column the table is about, counted from 0; the others step back') }).strict(),
	z.object({ kind: z.literal('chart'), chart: chartSchema }).strict(),
];
const designPresetId = z.enum(['public', 'minimal', 'stylish', 'pop', 'dynamic', 'trust', 'luxury']);
const compositionSpec = z.object({
	title: z.string().max(120), subtitle: z.string().max(160).optional(), footer: z.string().max(200).optional(),
	component_profile: componentProfile.nullable().optional().describe('Pattern mode only, for dense technical decks: one small text size and fixed places for title, body, takeaway and source on every slide (frames for manual elements: component_styles). Leave it out to let the design size text and boxes to the content.'),
	style: z.object({ title_size: z.number().min(24).max(64).optional(), body_size: z.number().min(16).max(40).optional(), footer_size: z.number().min(10).max(24).optional(), padding: z.number().min(8).max(64).optional(), card_fill: colorSchema.optional(), accent: colorSchema.optional() }).strict().optional(),
	blocks: z.array(z.discriminatedUnion('kind', compositionBlocks)).min(1).max(3).optional().describe('Block mode: 1-3 blocks stacked full width with style sizes. Omit when pattern is set.'),
	pattern: z.object({ id: z.string().min(1).max(64).describe('Layout pattern ID, e.g. columns/3, split/2-1, focus/kpi-hero, text/quote, sequence/steps-h'), count: z.number().int().min(1).max(8).optional().describe('Repeat count for variable patterns; inferred from the supplied slot IDs when omitted'), mirror: z.boolean().optional(), message_band: z.boolean().optional().describe('Adds a message slot (callout or label) under the pattern'), lead: z.boolean().optional().describe('Adds a lead-message slot (emphasis, text, callout or label) directly under the title for the claim or conclusion that should be read first; it takes 56px plus one gap from the body. Unavailable on full-page patterns. Choose lead, bottom closing or solid, a folded phrase or no summary with component_styles message_placements.') }).strict().optional()
		.describe('Pattern mode: slot frames, type sizes, spacing and colors come from the deck design tokens (design_tokens). Open, divide and close a deck with structure/cover, structure/section, focus/statement, text/quote and structure/closing: they bring the grounds and the display type of the deck design, and a picture in the slot picture. Preset decks keep master decorations. Subtitle and style are not accepted.'),
	slots: z.record(z.string().regex(/^[a-z][a-z0-9-]{0,47}$/), z.union([...compositionBlocks, ...patternBlocks])).optional()
		.describe('Pattern mode: one block per non-marker slot ID (column-1, primary, message, ...). Leave out a slot marked optional when there is nothing to say: meta on a cover; number and subtitle on a section; picture on both, on a statement, a quotation and a closing slide. Marker slots (connectors, numbers, axes) are drawn automatically. Card slots hold one card; text is never shrunk.'),
	page_number: optional(z.boolean()).describe('Pattern mode: whether the slide shows its number. By default content slides do with the current preset templates and in a deck without a preset; cover and section slides never do.'),
}).strict().refine(spec => spec.pattern ? spec.slots !== undefined && spec.blocks === undefined : spec.blocks !== undefined && spec.slots === undefined, 'Use blocks without pattern, or pattern with slots')
	.refine(spec => spec.component_profile == null || spec.pattern !== undefined, 'component_profile requires pattern mode')
	.meta(onRequest('Title, and either blocks or a layout pattern with its slots; get_tool_schema with only:["compose_slide"] shows them.', ['compose_slide']));
const contentHash = z.string().regex(/^[a-f0-9]{64}$/);
const expectedHash = z.string({ error: ({ input }) => input === undefined ? 'Required: the hash that the last edit or get_deck_summary gave with this revision' : undefined }).regex(/^[a-f0-9]{64}$/);
const masterSourceSchema = z.object({ kind: z.enum(['pptx', 'potx']), base64: archiveBase64.min(1) }).strict();
const masterImportSchema = masterSourceSchema.extend({
	source_sha256: contentHash, mode: z.enum(['masters', 'slides']),
	ids: z.array(z.string().min(1).max(80).refine(value => value.trim().length > 0, 'Source IDs must not be blank')).min(1).max(8).refine(ids => new Set(ids).size === ids.length, 'Source IDs must be distinct'),
	prefix: z.string().regex(/^[A-Za-z0-9_-]{1,32}$/), name: z.string().min(1).max(60).refine(value => value.trim().length > 0, 'Master import name is required'),
}).strict();
const revisionIds = z.array(slideId).min(1).max(32);
const revisionEdits = z.array(z.discriminatedUnion('op', [
	z.object({ op: z.literal('translate'), ids: revisionIds, dx: z.number().min(-4096).max(4096), dy: z.number().min(-4096).max(4096) }).strict(),
	z.object({ op: z.literal('align'), ids: revisionIds, alignment: z.enum(['left', 'center', 'right', 'top', 'middle', 'bottom']), relative_to: z.enum(['selection', 'page']) }).strict(),
	z.object({ op: z.literal('set_text_frame'), id: slideId, x: padding, y: padding, width: padding.positive(), height: padding.positive() }).strict(),
	z.object({ op: z.literal('replace_text'), id: slideId, text: z.string().max(4000) }).strict(),
	z.object({ op: z.literal('update_part'), id: slideId, spec: partSpec }).strict(),
	z.object({ op: z.literal('update_graph'), id: slideId, spec: graphSpec }).strict(),
])).min(1).max(16).refine(edits => Buffer.byteLength(JSON.stringify(edits)) <= 128 * 1024, 'Revision edits exceed 128 KiB (an icon by name counts as the picture drawn from it, about 6 KB)');
const authoringProfiles = ['consulting-decision', 'technical-explainer', 'event-talk', 'status-report'];
const authoringProfile = z.enum(authoringProfiles);
const evidenceId = z.string().min(1).max(40);
// The fields of a guided input besides its evidence and its slides. Each call makes its own schemas: one that stands in two places of a tool is
// published there as a reference, and these are read more easily where they stand.
const guidedFields = () => ({
	profile_id: z.enum(authoringProfiles), title: z.string().min(1).max(120), audience: z.string().min(1).max(240), purpose: z.string().min(1).max(600), governing_message: z.string().min(1).max(600), language: z.enum(['en', 'ja']), brand_color: z.string().regex(/^[0-9a-fA-F]{6}$/).nullable().optional(),
	authoring: optional(z.object({ context: optional(z.enum(['reading', 'projection'])), density: optional(z.enum(['comfortable', 'compact'])), spacing: optional(z.enum(['standard', 'relaxed'])), body_font_min: optional(z.number().min(12).max(40)), headline_font_size: optional(z.number().min(28).max(64)), font_family: optional(z.string().trim().min(1).max(100)), headline_style: optional(z.enum(['sentence', 'keyword'])), slide_limit: optional(z.number().int().min(32).max(128)), ledger_notes: optional(z.enum(['full', 'summary', 'none'])) }).strict()),
	issues: z.array(z.object({ id: z.string().min(1).max(32), question: z.string().min(1).max(100), requested_decision: z.string().min(1).max(120), criterion: z.string().min(1).max(120), owner: z.string().min(1).max(48), due: z.string().min(1).max(48), evidence_ids: z.array(evidenceId).min(1).max(8), analysis_slide_ids: z.array(slideId).min(1).max(12) }).strict()).max(6).optional(),
});
// The same input for both trees: with the rules (guidedInput) or without them (lenientGuidedInput, see buildPartSchemas).
const guidedInputSchema = (part, strict) => z.object({
	version: z.literal(1), ...guidedFields(),
	evidence: z.array(z.object({ id: evidenceId, kind: z.enum(['source', 'assumption', 'unknown']), reference: z.string().min(1).max(600), statement: z.string().min(1).max(1200),
		label: optional(documentRule(strict)(z.string().min(1).max(120).refine(value => value.trim().length > 0 && Array.from(value).length <= 60, 'Evidence label requires 1-60 Unicode scalars'), value => !/[\r\n]/.test(value), 'Evidence label must be one line').meta({ minLength: 1, maxLength: 60, pattern: oneLinePattern })).describe('Short text for the source line at the foot of each slide that cites this evidence, such as a document name. One line of at most 60 Unicode scalars. Without it the source line shows reference, and when that does not fit the line lists only the evidence IDs and points to the notes (a SOURCE_LINE_SHORTENED warning). The notes keep the full reference.') }).strict()).max(64),
	slides: z.array(z.object({ id: slideId, section: z.string().min(1).max(80), headline: z.string().min(1).max(240), sentence_form: z.enum(['causal', 'conditional', 'contrast', 'causal-focus', 'evaluation', 'proposal', 'explanation', 'comparison', 'outcome']), pattern_id: z.string().min(1).max(80), question: z.string().min(1).max(240), parent_message: z.string().min(1).max(80), transition: z.string().min(1).max(80), parallel_basis: z.string().min(1).max(80), part: part.nullable().optional(), speaker_notes: optional(z.string().max(8000).refine(value => Array.from(value).length <= 4000, 'Speaker notes exceed 4000 Unicode scalars')), support: z.array(z.object({ clause: z.string().min(1).max(240), body_paths: z.array(z.string().min(1).max(512)).min(1).max(16), evidence_ids: z.array(evidenceId).min(1).max(16) }).strict()).max(8), numbers: z.array(z.object({ path: z.string().min(1).max(512), value: z.union([partValue, z.string().max(120), z.boolean(), z.null()]), evidence_id: evidenceId }).strict()).max(256).optional() }).strict()).min(1).max(128),
}).strict();
const guidedInput = guidedInputSchema(partSpec, true);
// What validate_guided_presentation accepts: every rule of the strict input that core checks as well is left out, and core or ruleDiagnostics reports it.
const lenientGuidedInput = guidedInputSchema(lenientPartSpec, false);

// validate_guided_presentation keeps the inputs it has checked, newest last, so that a correction or the creation names one by input_id instead
// of receiving the whole deck again. Beside each it keeps the outline, the same input with its icons by name. The id is the first 16 hex digits
// of the SHA-256 of the outline's JSON.
const MAX_GUIDED_INPUTS = 4;
const MAX_GUIDED_INPUT_BYTES = 8 * 1048576;
const guidedInputs = new Map();
const guidedInputReference = z.string().regex(/^gi-[0-9a-f]{16}$/, 'Use the input_id that validate_guided_presentation returned');
const strictGuidedCall = z.object({ input: guidedInput }).strict();
function rememberGuidedInput(input, outline) {
	const json = JSON.stringify(input);
	if (Buffer.byteLength(json) > MAX_GUIDED_INPUT_BYTES) return undefined;
	const id = `gi-${createHash('sha256').update(outline === input ? json : JSON.stringify(outline)).digest('hex').slice(0, 16)}`;
	guidedInputs.delete(id);
	guidedInputs.set(id, { input, outline });
	if (guidedInputs.size > MAX_GUIDED_INPUTS) guidedInputs.delete(guidedInputs.keys().next().value);
	return id;
}
function storedGuidedInput(input_id) {
	const stored = guidedInputs.get(input_id);
	if (!stored) throw new Error(`Unknown input_id: the server keeps the ${MAX_GUIDED_INPUTS} inputs validated last, until it restarts. Send the input again.`);
	return stored;
}
// The input a guided tool was given: sent whole, or stored by an earlier validation.
function guidedInputArgument(input, input_id) {
	if ((input === undefined) === (input_id === undefined)) throw new Error('Pass exactly one of input and input_id');
	return input ?? storedGuidedInput(input_id).input;
}
// A stored input for creation. Validation accepts an input that breaks document rules and reports them; creation does not.
function creatableGuidedInput(input_id) {
	const stored = storedGuidedInput(input_id).input;
	const issues = documentRuleIssues(strictGuidedCall, { input: stored });
	if (issues.length) throw new Error(`The stored input breaks ${issues.length === 1 ? 'a document rule' : `${issues.length} document rules`} that validate_guided_presentation listed as PART_INVALID (${issues[0].path.slice(1).join('/')}: ${issues[0].message}). Correct those slides with validate_guided_presentation (input_id and replace_slides), then create from the input_id it returns.`);
	return stored;
}

// Proposal mode. The core compiles a proposal from a brief (crates/aislide-core/src/proposal.rs). This server keeps the briefs it proposed for and
// the plans the user accepted, so that later calls name them by id instead of sending the brief again. An id is the first 16 hex digits of the
// core's hash: the same brief, and the same brief with the same selection, always get the same id.
const MAX_PROPOSALS = 16;
const proposals = new Map();
const plans = new Map();
const proposalReference = z.string().regex(/^pr-[0-9a-f]{16}$/, 'Use the proposal_id that propose_presentation returned');
const planReference = z.string().regex(/^pl-[0-9a-f]{16}$/, 'Use the plan_id that accept_proposal returned');
const planArgument = planReference.describe('The plan_id that accept_proposal returned for the plan the user chose. Required while proposal mode is on; optional otherwise.').optional();
const proposalRelations = ['peers', 'sequence', 'handoff', 'comparison', 'change', 'hierarchy', 'layers', 'architecture', 'concept', 'cycle', 'cause', 'timeline', 'magnitude', 'trend', 'composition', 'facts', 'risks', 'roles', 'image', 'statement'];
// The core counts the texts of a brief in Unicode scalars. The limit is checked on the scalars here too, as for the other texts of this file,
// and the published schema states it.
const proposalText = (maximum, name) => z.string().min(1).max(maximum * 2).refine(value => Array.from(value).length <= maximum, `${name} exceeds ${maximum} Unicode scalars`).meta({ maxLength: maximum });
const proposalBrief = z.object({
	version: z.literal(1),
	instruction: proposalText(2000, 'instruction').describe('The request in the user\'s own words, verbatim. It is recorded with the proposal and not interpreted.'),
	language: z.enum(['ja', 'en']).describe('Language of the deck and of the wording of the proposal.'),
	goal: z.enum(['decision', 'explanation', 'training', 'status', 'talk']).describe('What the deck is for: decision (the audience approves or chooses), explanation (understands how or why), training (can do it themselves afterwards), status (learns the current state and what is asked), talk (leaves with a viewpoint or a next action). It selects the outlines and the guided profile. Omit it when the instruction does not tell: the proposal then asks before it proposes outlines.').optional(),
	audience: proposalText(240, 'audience').describe('Who reads or hears the deck and what they already know.').optional(),
	purpose: proposalText(600, 'purpose').describe('What the audience should decide, understand or do afterwards.').optional(),
	delivery: z.enum(['live', 'read_alone', 'hands_on', 'recorded']).describe('How the deck reaches its audience: a speaker presents it, it is read alone, participants work along, or a recorded talk.').optional(),
	minutes: z.number().int().min(1).max(480).describe('Speaking time in minutes. With a speaker (delivery live, recorded or not stated) it sets the length by a rule of thumb; for read_alone and hands_on it is not converted into a number of slides.').optional(),
	slide_count: z.number().int().min(1).max(128).describe('The number of slides the user asked for.').optional(),
	points: z.array(z.object({
		id: z.string().regex(/^[A-Za-z0-9][A-Za-z0-9_-]{0,39}$/, 'Use 1-40 ASCII letters, digits, _ or -, starting with a letter or digit'),
		label: proposalText(120, 'label').regex(/^[^\r\n]*$/, 'Use one line').describe('What this part of the deck is about, on one line.'),
		relation: z.enum(proposalRelations).describe('How the things in this point relate, as the content states it; it selects the visual. peers (equal items), sequence (ordered steps), handoff (between roles or systems), comparison (options on shared criteria), change (one state to another), hierarchy (parent and child), layers, architecture (components, boundaries, connections), concept (a concept and its relations), cycle (a loop), cause (an effect and its causes), timeline (phases over time), magnitude (values across categories), trend (values over time), composition (parts of a whole, in numbers), facts (a few headline numbers), risks (risks and responses), roles (who does what), image (how to read a real screen or source figure), statement (one message with nothing to draw). Omit it when the content does not say: the proposal then asks.').optional(),
		items: z.number().int().min(1).max(64).describe('How many things are related: steps, options, components, values. A visual that does not hold this many on one slide is held back, with the count as the reason.').optional(),
		evidence: z.enum(['source', 'assumption', 'unknown']).describe('What supports the point: a source, an assumption, or nothing yet. Omit it when this was not checked.').optional(),
		quantities: z.boolean().describe('True only when the measured values are at hand with their unit, period and denominator. A chart waits for it.').optional(),
		image: z.boolean().describe('True only when an approved image (screenshot, source figure) exists for this point.').optional(),
	}).strict()).max(24).describe('What the deck has to cover, in the order it should appear.').optional(),
	keep_order: z.boolean().describe('True when the user gave the order of the points: outlines then add slides around the points and move none of them. A slide an outline adds stays even when a point elsewhere has its relation, and names that point in overlaps_point.').optional(),
	exclusions: z.object({ visuals: z.boolean().optional(), diagrams: z.boolean().optional(), charts: z.boolean().optional(), icons: z.boolean().optional(), images: z.boolean().optional() }).strict().describe('What the user asked to leave out; visuals means text only. An exclusion removes candidates and never adds a requirement.').optional(),
}).strict();
function rememberProposal(store, id, value) {
	store.delete(id);
	store.set(id, value);
	if (store.size > MAX_PROPOSALS) store.delete(store.keys().next().value);
}
function storedPlan(plan_id) {
	const stored = plans.get(plan_id);
	if (!stored) throw new Error(`Unknown plan_id: the server keeps the ${MAX_PROPOSALS} plans accepted last, until it restarts. Call propose_presentation with the brief and accept_proposal with the user's choice again; the same brief and choice return the same plan_id.`);
	return stored;
}
// While proposal mode is on, a tool that starts a new deck needs the plan the user chose. Returns that plan, or nothing when none is named and the mode is off.
function planFor(plan_id, tool) {
	if (plan_id !== undefined) return storedPlan(plan_id);
	if (proposalMode.enabled) throw new Error(`Proposal mode is on: ${tool} needs the plan_id of a plan the user chose. Write a brief from the user's instruction, call propose_presentation, show the user the outlines, the visual of each slide with its alternatives and the information to supply, then call accept_proposal with their choice and pass the plan_id it returns. When the user asks to create without a proposal, call set_proposal_mode with mode off.`);
	return undefined;
}
// What a creation tool reports about the plan it was given.
const planReceipt = (plan_id, stored) => stored ? { plan: { plan_id, plan_hash: stored.plan.plan_hash, outline_id: stored.plan.outline_id } } : {};
// What validate_guided_presentation accepts, with the document rules (guidedInput) or without them (lenientGuidedInput).
const guidedValidationShape = whole => ({
	input: whole.optional(),
	input_id: guidedInputReference.describe('The input_id of an earlier validation: checks that input again, with the changes below where there are any. What they do not name stays as stored.').optional(),
	replace_slides: z.array(whole.shape.slides.element).min(1).max(32).describe('Whole slides, each in the place of the stored slide that has the same id.').optional(),
	add_slides: z.array(whole.shape.slides.element).min(1).max(32).describe('New slides, at the end or where add_after says.').optional(),
	add_after: slideId.nullable().describe('The slide that add_slides follow; null puts them first.').optional(),
	remove_slides: z.array(slideId).min(1).max(128).optional(),
	slide_order: z.array(slideId).min(1).max(128).describe('The ids of all slides, those of add_slides included, in their new order.').optional(),
	put_evidence: z.array(whole.shape.evidence.element).min(1).max(64).describe('Evidence entries: each replaces the stored entry that has the same id, or is added.').optional(),
	remove_evidence: z.array(evidenceId).min(1).max(64).optional(),
	set: z.object(guidedFields()).strict().partial().describe('Other fields, each replaced whole; of authoring only the options named here.').optional(),
	plan_id: planReference.describe('The plan_id that accept_proposal returned: adds plan_alignment to the response.').optional(),
});

// What the strict schema rejects in a value that the lenient schema accepted: violations of document rules only. A tool registered with a
// lenient shape receives them as options.documentRules.
function documentRuleIssues(strictSchema, value) {
	const parsed = strictSchema.safeParse(value);
	if (parsed.success) return [];
	if (!parsed.error.issues.every(issue => issue.params?.documentRule === true)) throw parsed.error;
	return parsed.error.issues;
}

const MAX_RULE_DIAGNOSTICS = 200;
const jsonPointer = segments => segments.map(segment => `/${String(segment).replaceAll('~', '~0').replaceAll('/', '~1')}`).join('');
const diagnosticSentence = diagnostic => `${diagnostic.slide_id}${diagnostic.path ? ` / ${diagnostic.path}` : diagnostic.field ? ` / ${diagnostic.field}` : ''}: ${diagnostic.message}`;
// How core words the same four rules when it meets them in a part (parts/briefing.rs, parts/business.rs, parts.rs).
const coreRuleMessage = /must use LF line breaks|allows at most three lines|must be one line|require paired row counts/;

// The violations of document rules in the slides of a guided input, as the diagnostics core gives such a problem: PART_INVALID with the
// input's slide ID, plus the path into the slide's part (a JSON Pointer such as /data/panels/1/items). A violation outside a part, such as an
// evidence label, is left to core, which checks it too.
function ruleDiagnostics(input, issues) {
	const found = [];
	for (const issue of issues) {
		const [, group, index, key, ...rest] = issue.path;
		const slide = group === 'slides' && key === 'part' ? input.slides[index] : undefined;
		if (slide?.part) found.push({ code: 'PART_INVALID', slide_id: slide.id, preset: slide.part.preset, path: jsonPointer(rest), message: issue.message });
	}
	return found;
}

const omittedProblems = /^(\d+) more problems in the slides are not listed/;

// validate_guided_presentation: core checks these rules as well, but names neither the field nor all of them (it stops at the first problem of a
// part), so the review lists every violation with its path. Core's own diagnostic for the same problem is dropped, the problems of the slides are
// listed again in the order of the slides, as many as core lists at most, and a review that was ready cannot stay ready.
function withRuleDiagnostics(review, input, documentRules) {
	const found = ruleDiagnostics(input, documentRules);
	if (found.length === 0) return review;
	const slides = new Set(found.map(diagnostic => diagnostic.slide_id));
	const places = new Set(found.map(diagnostic => `${diagnostic.slide_id} ${diagnostic.path}`));
	const repeated = diagnostic => diagnostic.code === 'PART_INVALID' && coreRuleMessage.test(diagnostic.message)
		&& (diagnostic.path ? places.has(`${diagnostic.slide_id} ${diagnostic.path}`) : slides.has(diagnostic.slide_id));
	const own = review.diagnostics ?? [];
	const order = new Map(input.slides.map((slide, index) => [slide.id, index]));
	const diagnostics = [...own.filter(diagnostic => !repeated(diagnostic)), ...found]
		.map((diagnostic, position) => ({ diagnostic, position }))
		.sort((left, right) => (order.get(left.diagnostic.slide_id) ?? Infinity) - (order.get(right.diagnostic.slide_id) ?? Infinity) || left.position - right.position)
		.map(({ diagnostic }) => diagnostic);
	const listed = diagnostics.slice(0, MAX_RULE_DIAGNOSTICS);
	// An issue is either a check of the input or the sentence of a diagnostic; core's note that it cut its own list is replaced by one that counts both.
	const sentences = new Set(own.map(diagnosticSentence));
	const coreOmitted = review.issues.reduce((total, sentence) => total + Number(omittedProblems.exec(sentence)?.[1] ?? 0), 0);
	const issues = [...review.issues.filter(sentence => !sentences.has(sentence) && !omittedProblems.test(sentence)), ...listed.map(diagnosticSentence)];
	const omitted = coreOmitted + diagnostics.length - listed.length;
	if (omitted > 0) issues.push(`${omitted} more problems in the slides are not listed; fix the listed ones and validate again`);
	return { ...review, ready: false, issues, diagnostics: listed };
}

// The core client runs a bounded number of requests per lane and rejects one beyond that. Calls for different decks hold different deck
// locks, and one call can send independent requests together, so core requests meet here: each takes its place in the lane in arrival
// order, waiting up to the busy timeout, instead of failing with "Core is busy". The core client says how much of the lane a request takes.
// A request that has to wait says so (`queued`), and the core client lets go of its encoded form until its turn: up to 32 requests can
// wait, and their payloads would otherwise stay in memory together.
//
// A call is not refused because of its own request. When a call already has requests in a lane and a further one cannot start at once,
// that one takes its place in the queue on arrival like any other request, so that a call arriving later does not overtake it, but its
// wait counts against the busy timeout only once those requests have ended: the place it needs may be the one they hold (a lane with
// one place, a request that takes the whole lane, a lane that other calls fill). A server that does not wait refuses it only if it has
// not started by then.
async function requestCore(request, options) {
	const call = coreTimings.getStore();
	let waited = 0;
	let mine;
	const admit = async ({ lane, units, capacity }, queued) => {
		const asked = performance.now();
		const key = `core:${lane}`;
		try {
			let after;
			if (call) {
				const earlier = call.in_core.filter(other => other.key === key).map(other => other.ended);
				mine = { key };
				mine.ended = new Promise(resolve => { mine.end = resolve; });
				call.in_core.push(mine);
				if (earlier.length) after = Promise.all(earlier);
			}
			return await acquireScopeLock(key, { toolName: call?.tool ?? 'resource', readOnly: call?.readOnly ?? true, signal: options?.signal, timeoutMs: busyTimeoutMs, owner: call, units, capacity, onQueued: queued, after });
		}
		// A request that got no place did not reach the core.
		catch (error) { if (call) call.core_calls -= 1; throw error; }
		finally { waited = performance.now() - asked; }
	};
	if (!call) return runCore(request, { ...options, admit });
	const started = performance.now();
	call.core_calls += 1;
	try { return await runCore(request, { ...options, admit }); }
	finally {
		// The requests of this call that wait for this one now count their wait against the timeout. The place this one gave back passes
		// to them in the next turn of the event loop (admitQueued): after a failure, the call has cancelled them by then.
		if (mine) { call.in_core.splice(call.in_core.indexOf(mine), 1); mine.end(); }
		// The round trip is the time in the core client without the wait for the lane. Requests that ran side by side each count in full.
		call.core_roundtrip_ms += performance.now() - started - waited;
	}
}

// The requests that one call sends together end together. When one of them fails, nobody reads what the others return: they are
// cancelled, and the call reports the failure, the first one, once every request has left the core. A request left to run would keep
// its place in the lane after its call has answered: the next call would wait for it or, on a server that does not wait, be refused as
// busy. `send` gets the signal that each of its requests has to take, and returns the requests in the order in which it sent them.
async function sendTogether(signal, send) {
	const others = new AbortController();
	let failure;
	const results = await Promise.allSettled(send(AbortSignal.any([signal, others.signal])).map(async sent => {
		try { return await sent; }
		catch (error) { failure ??= { error }; others.abort(); throw error; }
	}));
	if (failure) throw failure.error;
	return results.map(result => result.value);
}

// Icons by name (tools/icon-names.mjs) become pictures where a call expands its asset handles.
// The theme colors of the design presets, which stay the same while the server runs. A deck of that design keeps its own, which may be those of
// a brand: its master still names the preset, as the core reads it.
const presetThemes = new Map();
async function presetColors(preset_id, options, deck) {
	if (!presetThemes.size) for (const { id, design } of await client.designPresets(options)) presetThemes.set(id, { name: design.masters[0].name, colors: design.theme.colors });
	const { name, colors } = presetThemes.get(preset_id) ?? {};
	return deck?.design?.masters.some(master => master.id === 'preset-master' && master.name === name) ? undefined : colors;
}
const iconNames = createIconNames({ library: lucide, draw: (svg, options) => client.createGraphIcon({ ...svg, alt: '' }, options), together: sendTogether, concurrency: coreConcurrencyLimit, document: deck_id => getDeck(deck_id).view, guidedInput: guidedInputArgument, presetColors, designTokens: (deck, options) => client.designTokens(deck, options) });

function withAssetReference(schema) {
	const hasMime = Boolean(schema.shape.mime_type);
	return schema.safeExtend({ base64: schema.shape.base64.optional(), asset_id: (hasMime ? pictureHandle : handle).optional(), ...(hasMime ? { mime_type: schema.shape.mime_type.optional() } : {}) })
		.refine(value => value.base64 === undefined ? value.asset_id !== undefined : value.asset_id === undefined && (!hasMime || value.mime_type !== undefined), 'Supply either base64 (with mime_type where applicable) or asset_id, never both')
		.meta({ oneOf: [{ required: hasMime ? ['base64', 'mime_type'] : ['base64'], not: { required: ['asset_id'] } }, { required: ['asset_id'], not: { required: ['base64'] } }] });
}

// Core's catalogs describe the inline GraphIcon only. This server also accepts a prepared handle, which expandAssetReferences
// resolves before any core call, and in the icon fields an icon by name, so the catalog schemas it republishes offer these forms.
function withAssetHandleSchema(payload) {
	const visit = node => {
		if (Array.isArray(node)) return node.forEach(visit);
		if (!node || typeof node !== 'object') return;
		for (const key of ['$defs', 'definitions']) {
			const icon = node[key]?.GraphIcon;
			if (!icon) continue;
			const { required: _required, ...inline } = icon;
			node[key].GraphIcon = catalogIcon({
				...inline,
				description: 'Prepared PNG or JPEG: inline {base64, mime_type, alt?}, or the {asset_id, mime_type?, alt?} handle returned by lucide_icon_assets, architecture_icon_assets, create_graph_icon or register_asset, or a preset photo such as photo:meeting. This server resolves a handle to inline data before calling core, which accepts only the inline form.',
				properties: { ...icon.properties, asset_id: { type: 'string', pattern: PICTURE_HANDLE.source, description: 'Process-local asset handle or preset photo; supply it instead of base64.' } },
			}, colorSchema);
		}
		if (node.properties) catalogPicture(node.properties);
		Object.values(node).forEach(visit);
	};
	visit(payload);
	return payload;
}

function expandAssetReferences(input, name, rootMime, budget) {
	let size = Buffer.byteLength(JSON.stringify(input));
	if (size > budget) throw new Error('Expanded asset input exceeds selected capacity profile');
	const expand = (value, root = false) => {
		if (!value || typeof value !== 'object') return value;
		if (Array.isArray(value)) return value.map(item => expand(item));
		if (Object.hasOwn(value, 'asset_id')) {
			// The core puts the bytes of a preset photo in, so that it takes none of the places for assets.
			const asset = String(value.asset_id).startsWith(PHOTO) ? { format: 'jpeg', mime_type: 'image/jpeg', base64: value.asset_id } : assets.get(value.asset_id);
			const { asset_id: _assetId, ...fields } = value;
			if (fields.base64 !== undefined) throw new Error('Supply base64 or asset_id, not both');
			const expectedFormat = root && (['open_pptx', 'inspect_pptx_fonts'].includes(name) ? 'pptx' : name === 'ingest_source' ? fields.format : ['import_template', 'inspect_template', 'inspect_master_source'].includes(name) ? fields.kind : undefined);
			if (expectedFormat && asset.format !== expectedFormat) throw new Error('Asset format does not match the requested input');
			if (root && ['inspect_font', 'embed_font'].includes(name) && !['ttf', 'otf'].includes(asset.format)) throw new Error('Expected a registered TTF/OTF asset');
			if (fields.mime_type !== undefined && fields.mime_type !== asset.mime_type) throw new Error('Asset MIME type mismatch');
			size += asset.base64.length + 128;
			if (size > budget) throw new Error('Expanded asset input exceeds selected capacity profile');
			return { ...fields, base64: asset.base64, ...(!root || rootMime ? { mime_type: asset.mime_type } : {}) };
		}
		return Object.fromEntries(Object.entries(value).map(([key, item]) => [key, expand(item)]));
	};
	return expand(input, true);
}

function getDeck(id) {
	const state = decks.get(id);
	if (!state) throw new Error('Unknown deck handle; use list_decks to find an open deck, or create one');
	return state;
}

// Tools that add a deck or a source hold no deck lock, so their calls can overlap. Each call takes its slot at the limit check and keeps it
// until it stores the handle or ends; otherwise overlapping calls would all pass the check before any of them stores a handle.
const reservedSlots = new Map([[decks, 0], [sources, 0]]);
function reserveSlot(handles) {
	const call = coreTimings.getStore();
	if (!call) return;
	call.slots.push(handles);
	reservedSlots.set(handles, reservedSlots.get(handles) + 1);
}
function releaseSlots(call) {
	for (const handles of call.slots.splice(0)) reservedSlots.set(handles, reservedSlots.get(handles) - 1);
}
function storeHandle(handles, id, value) {
	handles.set(id, value);
	const slots = coreTimings.getStore()?.slots;
	const index = slots ? slots.indexOf(handles) : -1;
	if (index < 0) return;
	slots.splice(index, 1);
	reservedSlots.set(handles, reservedSlots.get(handles) - 1);
}

function assertDeckCapacity() {
	const opening = reservedSlots.get(decks);
	if (decks.size + opening >= MAX_OPEN_DECKS) throw new Error(`At most ${MAX_OPEN_DECKS} open decks per session (${decks.size} open${opening ? `, ${opening} opening` : ''}). Use list_decks to find handles you no longer need and close_deck to release one; export unsaved work first.`);
	reserveSlot(decks);
}

function releaseDeck(deck_id) {
	decks.delete(deck_id);
	review?.forget(deck_id);
	deckActivity.delete(deck_id);
	expireCandidates();
}

function deckSummary(deck_id, options = { limit: 0 }) {
	const lock = scopeLocks.get(`deck:${deck_id}`);
	// The call that holds the lock (set_references returns this summary) is not itself a reason the deck is busy.
	const busy = lock?.active && lock.active.owner !== coreTimings.getStore();
	return {
		deck_id, ...getDeck(deck_id).getSummary(options), ...deckActivity.get(deck_id),
		...(busy ? { busy: true, active_tool: lock.active.toolName, queued_calls: lock.queue.length } : {}),
	};
}

function compactResponse(detail) { return detail !== 'full'; }

function normalizeQueryTerms(query) {
	return [...new Set((query ?? '').toLowerCase().split(/\s+/).filter(Boolean))];
}

// How far a term of a search is from the subject of a tool or an operation: it is the name, a word of the name, begins a word of the name, of the
// first sentence of the description or of the rest, or stands inside a word, as "move" does in "remove".
function distance({ name, description }, term) {
	const begins = text => text.toLowerCase().split(/[^\p{L}\p{N}_]+/u).some(word => word.startsWith(term));
	if (name === term) return 0;
	if (`_${name}_`.includes(`_${term}_`)) return 1;
	if (`_${name}`.includes(`_${term}`)) return 2;
	return begins(description.split('. ', 1)[0]) ? 3 : begins(description) ? 4 : 5;
}

function filterByQueryTerms(candidates, query, getHaystack, getSummary = item => ({ id: item.id ?? item.name, name: item.name })) {
	const terms = normalizeQueryTerms(query);
	if (!terms.length) return { matching: candidates, diagnostics: {} };
	const scored = candidates.map(item => {
		const haystack = getHaystack(item).toLowerCase();
		const matched_terms = terms.filter(term => haystack.includes(term));
		return { item, matched_terms };
	});
	const matching = scored.filter(entry => entry.matched_terms.length === terms.length).map(entry => entry.item);
	if (matching.length) return { matching, diagnostics: {} };
	const unmatched_terms = terms.filter(term => !scored.some(entry => entry.matched_terms.includes(term)));
	const partial_matches = scored
		.filter(entry => entry.matched_terms.length > 0)
		.sort((left, right) => right.matched_terms.length - left.matched_terms.length)
		.slice(0, 5)
		.map(entry => ({ ...getSummary(entry.item), matched_terms: entry.matched_terms }));
	return { matching: [], diagnostics: { match_mode: 'all_terms', terms, unmatched_terms, partial_matches } };
}

function previewSelection(total, options) {
	return options?.page_indices ?? Array.from({ length: Math.min(total, 8) }, (_unused, index) => index);
}

// The pages a delivery rendered or inspected: what the core recorded for static rendering and preflight, with the pages of the
// files rendered from pages (PDF, preview images). The PPTX, notes and source report always hold the whole deck, so they say
// nothing about which pages were looked at; the selection that was asked for is not evidence either.
function deliveryPageScope(total, result) {
	const checks = result.manifest.checks ?? {};
	const drawn = new Set([...(checks.static_render_page_indices ?? []), ...result.files.filter(file => ['pdf', 'preview'].includes(file.kind)).flatMap(file => file.page_indices ?? [])]);
	const pages = new Set([...drawn, ...(checks.preflight_page_indices ?? [])]);
	return { total, selected: pages.size, unselected: total - pages.size, ...(drawn.size < pages.size ? { drawn: drawn.size } : {}) };
}

const PAGE_SELECTION_ERROR_FRAGMENT = 'requires 1-8 unique existing page indices';

async function withFullDetailPageGuidance(detail, options, total, operation) {
	try {
		return await operation();
	} catch (error) {
		if (!compactResponse(detail) && options?.page_indices == null && total > 8 && error instanceof Error && error.message.includes(PAGE_SELECTION_ERROR_FRAGMENT)) {
			throw new Error(`${error.message}; omit detail or set detail:"summary" for the first 8 pages, or pass options.page_indices`, { cause: error });
		}
		throw error;
	}
}

function retainedImages(images) {
	const retained = assets.retainMany(images.map(image => {
		if (!['image/png', 'image/jpeg'].includes(image.mime_type)) throw new Error('Expected a core-prepared PNG/JPEG');
		return { bytes: Buffer.from(image.base64, 'base64'), format: image.mime_type === 'image/png' ? 'png' : 'jpeg', name: image.id ?? 'generated-image' };
	}));
	return images.map(({ base64: _base64, ...image }, index) => ({ ...image, asset_id: retained[index].asset_id }));
}

function previewResult(result, includeImages = true) {
	return {
		[imageResult]: true,
		metadata: {
			...result,
			...(result.downscaled_from_canvas ? { scale_note: `Preview is rendered at ${result.canvas_scale}x of the ${result.canvas_width}x${result.canvas_height} canvas; read font_size (px) from get_deck_summary or preflight_presentation, not from preview image pixels.` } : {}),
			images: result.images.map(({ base64: _base64, ...metadata }) => metadata),
		},
		images: includeImages ? result.images.map(image => ({ type: 'image', data: image.base64, mimeType: image.mime_type })) : [],
	};
}

// What a preview and a delivery say of the preflight of their pages: how many errors and warnings there are, each rule once per page with the
// elements it names, and the advice about the design. The whole report is what preflight_presentation returns and the manifest holds.
const SHORT_REPORT_ENTRIES = 12;
const SHORT_REPORT_IDS = 6;
function shortReport({ unavailable, findings, findings_left_out = 0, design_advice }) {
	if (unavailable !== undefined) return { unavailable };
	const counted = severity => findings.filter(finding => finding.severity === severity).length;
	const entries = new Map();
	for (const { code, severity, page_index, element_ids, part_ids = [], message, suggestions } of findings) {
		if (severity === 'info') continue;
		const key = [severity, code, page_index].join(' ');
		if (!entries.has(key)) entries.set(key, { code, severity, page_index, count: 0, element_ids: new Set(), part_ids: new Set(), message, suggestion: suggestions[0] });
		const entry = entries.get(key);
		entry.count++;
		for (const id of element_ids) entry.element_ids.add(id);
		for (const id of part_ids) entry.part_ids.add(id);
	}
	const ids = values => [...values].slice(0, SHORT_REPORT_IDS);
	const listed = [...entries.values()].sort((left, right) => (right.severity === 'error') - (left.severity === 'error')).slice(0, SHORT_REPORT_ENTRIES)
		.map(({ element_ids, part_ids, ...entry }) => ({ ...entry, element_ids: ids(element_ids), ...(part_ids.size ? { part_ids: ids(part_ids) } : {}) }));
	const advice = design_advice.slice(0, SHORT_REPORT_ENTRIES).map(({ code, page_indices, element_ids, message, suggestions }) => ({ code, page_indices, element_ids: ids(element_ids), message, suggestion: suggestions[0] }));
	const more = entries.size - listed.length + design_advice.length - advice.length + findings_left_out;
	return {
		errors: counted('error'), warnings: counted('warning'), findings: listed, design_advice: advice,
		...(more ? { more: `${more} more in preflight_presentation` } : {}),
		...(listed.length || advice.length ? { next_action: 'Correct the errors and warnings, take up the advice that serves the content, and preview the changed pages again.' } : {}),
	};
}

function expireCandidates() {
	for (const [id, candidate] of revisionCandidates) {
		const state = decks.get(candidate.deck_id);
		if (performance.now() >= candidate.expires || !state || state.revision !== candidate.expected_revision) revisionCandidates.delete(id);
	}
}

// The full profile repeats the metadata of a response as structuredContent while its text is at most this many bytes.
const STRUCTURED_CONTENT_BYTES = 65536;
// The message of a core error that refuses the input itself (Error::Invalid, Unsupported and Limit in crates/aislide-core/src/lib.rs, and
// Xml, for a document that the core cannot read as XML or that declares a document type), as opposed to a cancellation, a busy core or a
// failure of its process.
const CORE_REFUSAL = /^(?:Invalid input|Unsupported|Resource limit exceeded|XML): /;
// The most that one answer may carry. A client built on the MCP SDK reads at most 10 MiB of one message
// (STDIO_DEFAULT_MAX_BUFFER_SIZE) and ends the connection above that; this server then exits, and every open deck is lost with it. A
// larger answer is therefore replaced by an error. The margin is for the JSON-RPC envelope and for what the client still holds of
// earlier messages.
const MAX_ANSWER_BYTES = 8 * 1048576;
// What a message may repeat of its request word for word: an answer repeats the id of the request, and a progress notification the token.
// The client finds its call by them, so neither is ever cut. The largest answer with an id of this size stays below what the client reads.
const MAX_REPEATED_BYTES = 1048576;
// What an id or a token takes in a message. A number takes next to nothing.
const repeatedBytes = value => typeof value === 'string' ? Buffer.byteLength(JSON.stringify(value)) : 0;
// What to ask for when the answer of a tool is too large. A tool without an entry gets the general advice.
const SMALLER_ANSWER = {
	get_document: ({ omitted }) => omitted
		? 'What is left without the base64 payloads is text. Call get_deck with binary:"omit" to read the slides without the sources and the part definitions, or get_deck_summary and get_graph to read parts of them.'
		: 'Call get_document with binary:"omit" to read the document without its base64 payloads (pictures, icons, embedded fonts and the opened file), or get_deck_summary and get_graph to read parts of it; export_pptx saves all of it to a file.',
	get_deck: ({ omitted }) => omitted
		? 'What is left without the base64 payloads is text. Call get_deck_summary and get_graph to read parts of it; export_pptx saves all of it to a file.'
		: 'Call get_deck with binary:"omit" to read the scene without its base64 payloads, or get_deck_summary to read parts of it; export_pptx saves all of it to a file.',
	get_session_recovery: 'The envelope carries every picture, the opened file and the Undo history. Save the deck with export_pptx instead, or read its structure with get_document and binary:"omit".',
	verify_recovery: 'The verified document is as large as the one supplied. recover_presentation verifies it and opens it as a deck without returning it.',
	// The handle of the source is in the answer alone: no tool lists the sources. A PPTX keeps the sources of its deck in the provenance
	// record, which is at most 2 MiB (crates/aislide-core/src/provenance.rs), so a deck with this one could not be saved.
	ingest_source: ({ source_id }) => `The source is kept as source_id ${source_id}. Release it with close_source and ingest a file with fewer rows or columns: a deck that compile_data_report makes from this one cannot be saved as PPTX, which holds at most 2 MiB of sources.`,
};
const SMALLER_ANSWER_GENERAL = 'Ask for less in one call: fewer pages or slides (options.page_indices, offset and limit), a smaller max_dimension, detail:"summary" where the tool has it, or a tool that reads a part of the deck such as get_deck_summary.';
const mebibytes = bytes => `${(bytes / 1048576).toFixed(1)} MiB`;
// The error that takes the place of an answer above its limit: the tool, the size, the limit and what to ask for instead. The call
// itself has run by then, so the error also says whether it left a change behind.
function answerTooLarge(name, readOnly, size, limit, answer) {
	const state = readOnly
		? 'Nothing was changed and every deck stays open.'
		: 'The call itself was carried out and every deck stays open: read the current revision with get_deck_summary or list_decks before any retry.';
	const advice = SMALLER_ANSWER[name] ?? SMALLER_ANSWER_GENERAL;
	return `${name}: the answer is ${mebibytes(size)} (${size} bytes), above the ${mebibytes(limit)} (${limit} bytes) that one answer may carry. ${state} ${typeof advice === 'function' ? advice(answer) : advice}`;
}

// An error can quote what its request held, such as the name of a field or of a tool that does not exist, and a request may be larger than
// what one answer may carry. The MCP SDK writes some errors itself, before a tool runs, so the limit is applied where every message
// leaves. An error above it keeps the beginning of its text, which says what was wrong, and states its size.
const ERROR_BEGINNING = 2000;
class LimitedTransport extends StdioServerTransport {
	send(message, ...options) { return super.send(withinLimit(message), ...options); }
	// The MCP SDK sets the receiver of the messages when it connects. A request whose id is too long to go back with an answer does not
	// reach it: the call would be carried out, and the client could not be told. The error that says so has no id, which the protocol allows
	// for a request that is not valid.
	set onmessage(receive) {
		this.receive = receive && ((message, ...rest) => {
			const size = message.method === undefined ? 0 : repeatedBytes(message.id);
			if (size <= MAX_REPEATED_BYTES) return receive(message, ...rest);
			const text = `The id of the request is ${mebibytes(size)} (${size} bytes) as JSON, above the ${mebibytes(MAX_REPEATED_BYTES)} (${MAX_REPEATED_BYTES} bytes) that an answer can repeat. The request was not carried out, and every deck stays open.`;
			return this.send({ jsonrpc: '2.0', error: { code: ErrorCode.InvalidRequest, message: text } });
		});
	}
	get onmessage() { return this.receive; }
}
function withinLimit(message) {
	const { error, result } = message;
	if (!error && !result?.isError) return message;
	const size = Buffer.byteLength(JSON.stringify(message));
	if (size <= MAX_ANSWER_BYTES) return message;
	const whole = error ? error.message : result.content?.find(item => item.type === 'text')?.text ?? '';
	// A character of two UTF-16 units is not cut in the middle.
	const beginning = whole.slice(0, ERROR_BEGINNING).replace(/[\uD800-\uDBFF]$/, '');
	const text = `${beginning}… (cut here: the whole error is ${mebibytes(size)} (${size} bytes), above the ${mebibytes(MAX_ANSWER_BYTES)} (${MAX_ANSWER_BYTES} bytes) that one answer may carry)`;
	return error ? { ...message, error: { code: error.code, message: text } } : { ...message, result: { ...(result._meta ? { _meta: result._meta } : {}), content: [{ type: 'text', text }], isError: true } };
}

// Whether an object of a document carries the bytes of a file in its base64. What stands beside it says so: a picture has its type, an icon
// the MIME type of its image, an embedded font whether its license was acknowledged, and the opened file is the origin of the document. The
// key alone does not: review.table_headers and references.page_sha256 hold texts by the id of an element or a slide, which may be "base64".
function carriesBytes(node, path) {
	return node.type === 'picture' || (typeof node.mime_type === 'string' && node.mime_type.startsWith('image/')) || typeof node.license_acknowledged === 'boolean' || path === '/origin';
}

// A copy of a document or a deck in which every base64 value is the empty text: the base64 of the objects above, and the SVG source that a
// vector picture keeps beside its raster fallback under the key svg. omitted.binary lists what was left out, by JSON Pointer from the root
// of the copy and with the size of the bytes that the value encodes, so that a reader sees where a picture, an icon, a font or the opened
// file is without receiving megabytes of it. The copy is for reading: its hash is the hash of the whole document. Its report can be changed and
// given to compile_report with the deck_id, though: it names the pictures that the slides show by their hash already, and one that only the
// report holds is named in the same way here. The core puts the bytes back.
const MEDIA_REFERENCE = 'aislide-media:sha256:';
function withoutBinary(value) {
	const binary = [];
	const copy = (node, path) => {
		if (Array.isArray(node)) return node.map((item, index) => copy(item, `${path}/${index}`));
		if (node === null || typeof node !== 'object') return node;
		const carries = carriesBytes(node, path);
		// An id may also be "__proto__", which fromEntries makes a member like any other and an assignment would not.
		return Object.fromEntries(Object.entries(node).map(([key, item]) => {
			const pointer = `${path}/${key.replace(/~/g, '~0').replace(/\//g, '~1')}`;
			if (!carries || typeof item !== 'string' || (key !== 'base64' && key !== 'svg') || item.startsWith(MEDIA_REFERENCE)) return [key, copy(item, pointer)];
			binary.push({ path: pointer, bytes: Math.floor(item.length * 3 / 4) - (item.endsWith('==') ? 2 : item.endsWith('=') ? 1 : 0) });
			return [key, pointer.startsWith('/report/') ? `${MEDIA_REFERENCE}${createHash('sha256').update(Buffer.from(item, 'base64')).digest('hex')}` : ''];
		}));
	};
	return { ...copy(value, ''), omitted: { binary } };
}

function toolResponse(result) {
	const metadata = result?.[imageResult] ? result.metadata : result;
	const text = JSON.stringify(metadata);
	return { content: [{ type: 'text', text }, ...(result?.[imageResult] ? result.images : [])], ...(toolProfile === 'full' && Buffer.byteLength(text) <= STRUCTURED_CONTENT_BYTES ? { structuredContent: metadata } : {}) };
}

function timedResponse(response, timing, limit = MAX_REQUEST_BYTES, encodedBytes) {
	const metadata = { aislide_timing: { handler_elapsed_ms: Math.round((performance.now() - timing.started) * 1000) / 1000,
		core_calls: timing.core_calls, core_roundtrip_ms: Math.round(timing.core_roundtrip_ms * 1000) / 1000 } };
	const size = encodedBytes ?? Buffer.byteLength(JSON.stringify(response));
	if (size + Buffer.byteLength(JSON.stringify(metadata)) + 10 <= limit) response._meta = metadata;
	return response;
}

const jsonSchema = schema => z.toJSONSchema(schema, { target: 'draft-2020-12', io: 'input', reused: 'ref' });
const wholeSchemas = new Map();
function wholeSchema({ name, schema }) {
	if (!wholeSchemas.has(name)) wholeSchemas.set(name, jsonSchema(schema));
	return wholeSchemas.get(name);
}
// A tool as get_tool_schema and the tool list give it. `view` says how much of its schema they show (publishedSchema).
const publishedTool = (tool, view) => ({ name: tool.name, description: tool.description, annotations: tool.annotations, inputSchema: publishedSchema(wholeSchema(tool), { tool: tool.name, ...view }) });
const listedTools = new Map();
function listedTool(tool) {
	const complete = toolProfile === 'full' || loadedTools.get(tool.name) === true;
	const key = `${tool.name}:${complete}`;
	if (!listedTools.has(key)) listedTools.set(key, publishedTool(tool, complete ? { complete } : { listed: true, ...(tool.name === 'apply_operations' ? { only: everydayEdits, narrow: true } : {}) }));
	return listedTools.get(key);
}

function managedProgress(name, readOnly, extra) {
	const managed = !readOnly || ['preview_presentation', 'preview_slide_revision', 'preflight_presentation', 'measure_layout', 'check_accessibility', 'validate_deck', 'preview_master_import', 'preview_recipe', 'wait_for_review'].includes(name);
	const token = extra._meta?.progressToken;
	// Without a token, or with one that is too long to go back with every notification, the call runs without notifications.
	if (!managed || !(typeof token === 'string' || Number.isSafeInteger(token)) || repeatedBytes(token) > MAX_REPEATED_BYTES || typeof extra.sendNotification !== 'function') return () => {};
	const started = performance.now();
	let stopped = false;
	let inFlight = false;
	let progress = -1;
	const report = () => {
		if (stopped || extra.signal.aborted || inFlight) return;
		const elapsed = (performance.now() - started) / 1000;
		progress = Math.max(progress + 0.001, elapsed);
		inFlight = true;
		void Promise.resolve().then(() => {
			if (stopped || extra.signal.aborted) return;
			return extra.sendNotification({ method: 'notifications/progress', params: { progressToken: token, progress, message: `${name}: ${Math.floor(elapsed)} seconds elapsed; not a completion percentage.` } });
		}).catch(() => {}).finally(() => { inFlight = false; });
	};
	const timer = setInterval(report, 5000);
	timer.unref?.();
	const stop = () => { stopped = true; clearInterval(timer); extra.signal.removeEventListener('abort', stop); };
	extra.signal.addEventListener('abort', stop, { once: true });
	report();
	return stop;
}

function register(name, description, inputSchema, readOnly, action, lenientShape) {
	const selectsProfile = ['create_presentation', 'compile_report', 'open_pptx', 'import_template', 'inspect_template', 'inspect_master_source', 'create_guided_presentation', 'verify_recovery', 'recover_presentation'].includes(name);
	const selectsPages = ['preview_presentation', 'preflight_presentation', 'finalize_presentation'].includes(name);
	if (selectsPages) description += ' Select pages with options.page_indices, e.g. options:{page_indices:[0]}; page_indices is not a top-level argument.';
	const objectOf = shape => z.object({ ...shape, ...(selectsProfile ? { capacity_profile: capacityProfileSchema.optional() } : {}) }, {
		error: issue => {
			if (selectsPages && issue.code === 'unrecognized_keys' && issue.keys.includes('page_indices')) {
				return 'page_indices belongs inside options.page_indices, not at the top level; use options:{page_indices:[0]} for the first page';
			}
		},
	}).strict();
	const originalSchema = objectOf(inputSchema);
	const binary = Boolean(inputSchema.base64);
	const schema = binary ? withAssetReference(originalSchema) : originalSchema;
	if (binary) description += ' Accepts base64 or a registered asset_id; MIME type can be inferred from the asset.';
	// A changed report can replace what was edited on the slides, and an undo cannot always bring that back (compile_report with deck_id).
	const annotations = { readOnlyHint: readOnly, destructiveHint: name === 'compile_report', openWorldHint: name === 'generate_report' };
	toolDefinitions.push({ name, description, schema, annotations });
	// A tool whose lenientShape leaves out the document rules accepts what they reject and hands the violations to the action as options.documentRules
	// (validate_guided_presentation reports them as diagnostics). What tools/list publishes, and every other tool, keeps the strict schema.
	const lenientSchema = lenientShape ? objectOf(lenientShape) : undefined;
	server.registerTool(name, {
		description,
		inputSchema: lenientSchema ?? schema,
		annotations,
	}, async (input, extra) => {
		const timing = callTiming(name, readOnly);
		let releaseLocks;
		let stopProgress;
		try {
			releaseLocks = await acquireToolLocks(name, input, { readOnly, signal: extra.signal, timeoutMs: busyTimeoutMs, owner: timing });
			const { capacity_profile } = input;
			const profile = capacity_profile ?? (input.deck_id ? getDeck(input.deck_id).capacityProfile : 'large');
			const budget = CAPACITY_PROFILES[profile].request_bytes;
			if (Buffer.byteLength(JSON.stringify(input), 'utf8') > budget) throw new Error('JSON input exceeds selected capacity profile');
			const drawn = nestedAssetTools.has(name) ? await coreTimings.run(timing, () => iconNames.resolve(name, input, extra.signal)) : input;
			if (extra.signal.aborted) throw new Error('Operation cancelled');
			const expand = value => expandAssetReferences(value, name, Boolean(inputSchema.mime_type), budget);
			const expanded = binary || nestedAssetTools.has(name) ? expand(drawn) : input;
			const parse = value => {
				const { capacity_profile: _capacityProfile, ...parameters } = (lenientSchema ?? originalSchema).parse(value);
				return parameters;
			};
			const parameters = parse(expanded);
			// The same parameters with the icons still by name, for an action that keeps them for a later call.
			const byName = () => drawn === input ? parameters : parse(expand(input));
			const documentRules = lenientSchema ? documentRuleIssues(originalSchema, expanded) : [];
			stopProgress = managedProgress(name, readOnly, extra);
			const result = await coreTimings.run(timing, () => action(parameters, extra.signal, { signal: extra.signal, capacityProfile: profile, documentRules, iconsByName: drawn !== input, byName }));
			if (readOnly && extra.signal.aborted) throw new Error('Operation cancelled');
			const metadata = result?.[imageResult] ? result.metadata : result;
			const deck_id = metadata?.deck_id ?? input.deck_id;
			const state = decks.get(deck_id);
			// The review tools change comments, not the deck: they are not the deck's last operation.
			if (!readOnly && state && !reviewModeTools.has(name)) {
				const summary = state.getSummary({ limit: 0 });
				const activity = { ...deckActivity.get(deck_id), last_operation: { name, revision: summary.revision, at: new Date().toISOString() } };
				if (name === 'export_pptx' || name === 'finalize_presentation') activity.last_export = { revision: summary.revision, hash: summary.hash,
					path: metadata.path ?? metadata.files.find(file => file.kind === 'pptx')?.path, ...(metadata.manifest ? { manifest_path: metadata.manifest.path } : {}) };
				deckActivity.set(deck_id, activity);
				if (toolProfile === 'compact') Object.assign(metadata, { deck_id, revision: summary.revision, hash: summary.hash, can_undo: summary.can_undo, can_redo: summary.can_redo });
				// An answer that names the revision it left names its hash as well: the next call may pass both as what it expects.
				else if (metadata?.revision === summary.revision) metadata.hash ??= summary.hash;
			}
			const response = toolResponse(result);
			const size = Buffer.byteLength(JSON.stringify(response), 'utf8');
			const limit = Math.min(budget, result?.[imageResult] ? 4 * 1048576 : budget, MAX_ANSWER_BYTES);
			if (size > limit) throw new Error(answerTooLarge(name, readOnly, size, limit, metadata));
			return timedResponse(response, timing, limit, size);
		} catch (error) {
			if (error instanceof BusyTimeoutError) {
				// A wait for the core has no deck of its own, so the reply reports the deck this call addressed.
				const deck_id = error.deck_id ?? (error.scope.startsWith('core:') && typeof input?.deck_id === 'string' ? input.deck_id : undefined);
				const state = deck_id ? decks.get(deck_id) : undefined;
				const waited = error.waited_ms > 0 ? ` after waiting ${error.waited_ms}ms` : '';
				const advice = readOnly
					? 'Wait for the active call to finish and retry this read-only request.'
					: 'Wait for the active call to finish and inspect the current revision/hash before retrying a planned edit.';
				const payload = {
					code: 'busy',
					retryable: true,
					scope: error.scope,
					...(deck_id ? { deck_id } : {}),
					...(state ? { revision: state.revision, hash: state.hash } : {}),
					active_tool: error.active_tool,
					queued_count: error.queued_count,
					message: `${error.subject} is busy${waited} while '${error.active_tool}' is in progress. ${advice}`,
				};
				return timedResponse({ ...toolResponse(payload), isError: true }, timing);
			}
			if (error instanceof BundlePublicationError) {
				const status = !error.published_paths.length ? 'not_published' : error.pending_filenames.length ? 'partially_published' : 'published_with_error';
				return timedResponse({ ...toolResponse({ status, code: error.code, message: error.message, ...error.delivery_context,
					...(error.existing_filenames ? { existing_filenames: error.existing_filenames } : {}), published_paths: error.published_paths, pending_filenames: error.pending_filenames, cleanup_errors: error.cleanup_errors,
					retry: 'Inspect published paths and manifest hashes; do not overwrite or blindly retry the same name. Use a new name for another complete delivery.', multi_file_atomic: false }), isError: true }, timing);
			}
			const message = error instanceof Error ? error.message : 'Operation failed';
			if (message === 'Document is busy') {
				const deck_id = typeof input?.deck_id === 'string' ? input.deck_id : undefined;
				const state = deck_id ? decks.get(deck_id) : undefined;
				const advice = readOnly
					? 'Wait for the current call to finish and retry this read-only request.'
					: 'Wait for the current call to finish and inspect the current revision/hash before retrying a planned edit.';
				return timedResponse({ ...toolResponse({
					code: 'busy', retryable: true,
					...(deck_id ? { deck_id } : {}),
					...(state ? { revision: state.revision, hash: state.hash } : {}),
					message: `${message}. ${advice}`,
				}), isError: true }, timing);
			}
			return timedResponse({ isError: true, content: [{ type: 'text', text: message }] }, timing);
		} finally {
			stopProgress?.(); releaseSlots(timing); releaseLocks?.();
			// The review page draws nothing more of the revision before a call that may have changed the deck (tools/review-server.mjs).
			if (review && !readOnly && typeof input?.deck_id === 'string') review.changed(input.deck_id);
		}
	});
}

const editOperations = Object.entries(operationTexts).map(([name, description]) => ({ name, description, operation: true }));
register('discover_tools', 'Search the tools of this server and the operations of apply_operations by name and description, best hits first, without loading their schemas. A hit with loaded:false is available in this session: get_tool_schema({name}) exposes it (compact mode retains the 4 most recent). An operation is no tool: send it with apply_operations; show_with gives its fields. Profiles change discovery, not permissions; all existing named calls retain strict validation.' + querySearchDescription, { query: z.string().max(160).optional(), offset: z.number().int().min(0).max(1024).optional(), limit: z.number().int().min(1).max(20).optional() }, true, async ({ query = '', offset = 0, limit = 10 }) => {
	const terms = normalizeQueryTerms(query);
	const available = toolDefinitions.filter(availableTool);
	// Of equally good hits the operation comes first, as the usual way to edit; a list without a search begins with the tools.
	const { matching, diagnostics } = filterByQueryTerms(terms.length ? [...editOperations, ...available] : [...available, ...editOperations], query, ({ name, description }) => `${name} ${description}`,
		({ name, operation }) => operation ? { operation: name, tool: 'apply_operations' } : { id: name, name });
	// Squares, so that a hit with every term rather near goes before one that has a single term in its name.
	const far = new Map(matching.map(hit => [hit, terms.reduce((sum, term) => sum + distance(hit, term) ** 2, 0)]));
	const tools = matching.toSorted((left, right) => far.get(left) - far.get(right)).slice(offset, offset + limit).map(({ name, description, annotations, operation }) => {
		const text = description.slice(0, 180);
		if (operation) return { operation: name, tool: 'apply_operations', description: text, show_with: { tool: 'get_tool_schema', arguments: { name: 'apply_operations', only: [name] } } };
		const loaded = loadedNow(name);
		return { name, description: text, read_only: annotations.readOnlyHint, loaded, ...(loaded ? {} : { expose_with: { tool: 'get_tool_schema', arguments: { name } } }) };
	});
	const unavailable = terms.filter(insteadOf).map(name => ({ name, use: insteadOf(name) }));
	return {
		profile: toolProfile,
		total: matching.length,
		tools,
		...(unavailable.length ? { unavailable } : {}),
		...(tools.some(tool => tool.loaded === false) ? {
			next_action: `Call get_tool_schema({name}) to expose an unloaded tool; compact mode retains the ${MAX_EXPOSED_COMPACT_TOOLS} most recent exposed tools`,
			hint: 'Tools with loaded:false are available in this session; call get_tool_schema({name}) to add them to tools/list before invoking.',
		} : {}),
		next_offset: offset + limit < matching.length ? offset + limit : null,
		...diagnostics,
	};
});
// The names of `only` as the schemas have them: a part preset stands for the data it takes.
async function schemaNames(names, signal) {
	if (!names.some(name => name.includes('/'))) return names;
	const { presets, related = [] } = await client.partCatalog({ signal });
	const kinds = new Map([...presets, ...related].map(preset => [preset.id, preset.example.data.kind]));
	return [...new Set(names.map(name => kinds.get(name) ?? name))];
}
register('get_tool_schema', 'Return the input schema of one tool and expose it through tools/list. What few calls need stands there by name: ask for it with only, such as {name:"apply_operations",only:["update_chart"]} for one operation, only:["add_elements","table"] for one object, or a part kind or preset ("flow/swimlane") for its data. The answer then holds just that. complete:true returns every field (about 110KB for apply_operations). Compact mode retains the four most recent advanced tools; notifications/tools/list_changed announces changes. Calls are always validated with the complete schema. No document or file changes.', { name: z.string().regex(/^[a-z][a-z0-9_]{0,63}$/), only: z.array(z.string().min(1).max(100)).min(1).max(32).optional(), complete: z.boolean().optional() }, true, async ({ name, only = [], complete = false }, signal) => {
	const tool = toolDefinitions.find(definition => definition.name === name && availableTool(definition));
	if (!tool) throw new Error(insteadOf(name) ?? 'Unknown tool name; use discover_tools');
	if (complete && only.length) throw new Error('Pass only or complete, not both');
	const names = await schemaNames(only, signal);
	const known = names.length ? askableNames(wholeSchema(tool)) : new Set();
	const unknown = names.filter(name => !known.has(name));
	if (unknown.length) throw new Error(`${name} has no ${unknown.join(', ')}; ${known.size ? `only takes ${[...known].join(', ')}${known.has('milestones') ? ', or a part preset' : ''}` : 'its schema is short, so ask without only'}`);
	const definition = publishedTool(tool, { only: names, narrow: names.length > 0, complete, listed: !names.length && !complete });
	// A tool of the first list stays there as it is, for that names what it leaves out, and a client that reads a changed list pays for all of it again.
	if (toolProfile === 'compact' && (complete || !alwaysPublished(name))) {
		const whole = complete || loadedTools.get(name) === true;
		const changed = loadedTools.get(name) !== whole;
		loadedTools.delete(name);
		loadedTools.set(name, whole);
		if (loadedTools.size > MAX_EXPOSED_COMPACT_TOOLS) loadedTools.delete(loadedTools.keys().next().value);
		if (changed && server.isConnected()) await server.server.sendToolListChanged();
	}
	return definition;
});
// What an own picture is, and its way into this server, which only the user can open.
const ownPictures = 'a file of the user, or one that you make or get with the consent of the user. ' + (assets.list().root_count
	? 'It has to be in a folder that this server was started with (--asset-dir); register_asset gives its asset_id.'
	: 'This server was started without --asset-dir, so no such file has a way in now: the user has to start it again with --asset-dir and the folder of the pictures; until then take a preset photo or none.');
register('preset_photos', 'Photos that come with AISlide for covers, chapter pages and closing slides: stock picture, image, background, 写真, 画像. Returns all of them with what each shows, its mood and tone, and the side with room for words. Choose by the content of the deck and give use as the image of a section; the bytes are put in by the server. No download, no document change.', {}, true, async (_input, signal) => {
	const { origin, license, photos } = await client.presetPhotos({ signal });
	return { choose: 'Take a preset photo that fits the content, an own picture, or none. A preset photo sets a mood and shows neither the user nor the subject itself: never call it so in a text.', own: `An own picture is ${ownPictures}`, origin, license,
		photos: photos.map(({ name, group, subject, shows, mood, tone, calm, people, author }) => ({ use: { asset_id: `${PHOTO}${name}`, alt: '' }, group, subject, shows, mood, tone, calm, people, author })) };
});
const assetFileSchema = z.object({ path: z.string().min(1).max(512), root: z.number().int().min(0).max(7).optional() }).strict();
const inspectAssetRaster = (raster, signal) => requestCore({ op: 'inspect_raster', ...raster }, { signal });
register('register_asset', 'Read one relative file in an operator-approved --asset-dir (root defaults to 0). Return reusable asset_id, name, type, size and SHA-256, never base64. PNG/JPEG also return core-validated pixel width/height; use add_picture fit=contain or cover for aspect-preserving placement. PNG/JPEG 1MiB, SVG 256KiB, PPTX/POTX/THMX 16MiB, TTF/OTF 12MiB, evidence 2MiB. At most 32 assets / 64MiB. Reject links, traversal, changing files and invalid rasters. Other formats are validated when used. No external fetch or writes. Returns usage for the process registry only, separate from document encoded/raster budgets; discover register_assets for atomic batches.', assetFileSchema.shape, false, async (input, signal) => assets.registerFile(input, signal, inspectAssetRaster));
register('register_assets', 'Atomically register 1-32 relative files under existing startup --asset-dir roots (each root defaults to 0). Same type, link, traversal and changing-file checks as register_asset, including core raster inspection. Failure or cancellation retains no batch assets. Returns assets in input order and usage; equal content/type reuses handles. Registry limit is 32 handles / 64MiB raw bytes, separate from document encoded/raster budgets. No roots granted, network fetches or file writes. Other formats are validated when used.', { assets: z.array(assetFileSchema).min(1).max(32) }, false, async ({ assets: inputs }, signal) => assets.registerFiles(inputs, signal, inspectAssetRaster));
register('list_assets', 'Recover registered asset IDs, types, hashes and sizes without returning bytes or scanning directories. Includes usage and remaining handles/raw bytes for the process-local registry only, not document encoded/raster budgets.', {}, true, async () => assets.list());
register('prepare_assets', 'Atomically prepare 1-32 registered PNG/JPEG assets with the core image editor. Explicit resize, format and color adjustments; no model generation, file writes or document edits. Returns new reusable asset IDs, dimensions, per-image encoded/RGBA cost and registry usage. Keeps original assets and all limits. Per-image cost is not document capacity approval: encoded placement multiplicity and unique raster budgets still apply during insertion.', { assets: z.array(z.object({ asset_id: handle, params: imageParamsSchema }).strict()).min(1).max(32) }, false, async (input, signal) => assets.prepareRasters(input.assets, signal, (raster, signal) => client.editImage(raster, { signal })));
register('close_asset', 'Release registered source bytes from this MCP process and return remaining registry usage. Pictures and source packages already stored in documents and their encoded/raster budgets remain unchanged.', { asset_id: handle }, false, async ({ asset_id }) => assets.close(asset_id));
register('list_decks', 'Resume work after lost context: list open handles, titles, revision/hash, slide counts, Undo state, last successful operation and last export. max_decks is the number of decks that can stay open per session; close_deck releases one (export unsaved work first). Metadata only; no core call, rendering, source/image bytes or filesystem writes. State lasts only for this MCP process.', {}, true, async () => ({ persisted: false, mutation_in_progress: hasActiveMutation(), max_decks: MAX_OPEN_DECKS, decks: [...decks.keys()].map(deck_id => deckSummary(deck_id)) }));
register('get_deck_summary', 'Read compact current state, master IDs/names, document layout IDs/names/master_id/source_id and a page of slide IDs/titles/counts without rendering or copying the full document. Use document layout id (or an unambiguous name) for insert/assign_layout; source_id is the inspected package-part ID. Set slide_id for a paginated flattened element index with parent IDs, local frames and 160-character text excerpts. No image, notes, source or original-package bytes. Use returned revision/hash for guarded edits; next_offset indicates more results.', { deck_id: handle, slide_id: slideId.optional(), offset: z.number().int().min(0).max(8192).optional(), limit: z.number().int().min(1).max(32).optional() }, true, async ({ deck_id, slide_id, offset, limit }) => deckSummary(deck_id, { slideId: slide_id, offset, limit }));
register('sample_report', 'Return a twelve-slide structured example. All numbers are synthetic, and no model or network request is used.', {}, true, async (_input, signal) => requestCore({ op: 'sample' }, { signal }));
register('inspect_font', 'Inspect explicitly selected TTF/OTF bytes, family/style, OS/2 fsType and hash. No installation, file access or license verification. Metadata-only fonts are not usable.', { base64: fontBase64 }, true, async ({ base64 }, signal) => client.inspectFont(base64, { signal }));
register('inspect_pptx_fonts', 'Inspect only the presentation-root embedded font list and referenced internal bytes. Reports hashes and opaque encodings. Never loads fonts, follows external relationships or removes protection.', { base64: z.string().max(MAX_REQUEST_BYTES - 1024) }, true, async ({ base64 }, signal) => client.inspectPptxFonts(base64, { signal }));
register('list_fonts', 'List supported document font metadata without raw font bytes or filesystem paths. Office compatibility is unverified.', { deck_id: handle }, true, async ({ deck_id }, signal) => getDeck(deck_id).listFonts({ signal }));
register('embed_font', 'Attach a selected complete static TTF/OTF after explicit license confirmation. fsType is not proof of a license. Installable/editable rights only, eight faces, 12 MiB per face and 24 MiB combined, additionally constrained by the full document including immutable origin. Full EOT v1; no subsetting, variable fonts or collections. Undo/revision checked; no global installation.', { ...mutationInput, base64: fontBase64, license_acknowledged: z.literal(true) }, false, async ({ deck_id, expected_revision, base64, license_acknowledged }, signal) => {
	const state = getDeck(deck_id); await state.embedFont({ base64, license_acknowledged }, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state, { office_verified: false });
});
register('set_font_usage', 'Set document-local font consent by content hash using Undo/revision checks. Confirm actual embedding/editing rights before enabling. No global installation; revoked consent blocks new embedding.', { ...mutationInput, sha256: z.string().regex(/^[a-f0-9]{64}$/), license_acknowledged: z.boolean() }, false, async ({ deck_id, expected_revision, sha256, license_acknowledged }, signal) => {
	const state = getDeck(deck_id); await state.setFontUsage(sha256, license_acknowledged, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('capacity_profiles', 'Read fixed large (default), standard and legacy resource budgets. No custom or unlimited policy is accepted.', {}, true, async (_input, signal) => client.capacityProfiles({ signal }));
register('set_capacity_profile', 'Validate the complete current document and both histories before selecting a fixed capacity profile. Failed or cancelled lowering preserves the current profile and document. No truncation.', { ...mutationInput, profile: capacityProfileSchema }, false, async ({ deck_id, expected_revision, profile }, signal) => {
	const state = getDeck(deck_id); if (state.revision !== expected_revision) throw new Error('Revision conflict');
	await state.setCapacityProfile(profile, { signal }); return { deck_id, capacity_profile: state.capacityProfile, revision: state.revision };
});
register('get_session_recovery', 'Read a typed session recovery envelope including plaintext original/source bytes and bounded Undo/Redo receipts. Does not persist files or access the recovery store.', { deck_id: handle }, true, async ({ deck_id }) => getDeck(deck_id).recoveryEnvelope);
register('recover_session', 'Core-verify a versioned session envelope and both receipt chains, then create a new handle. An envelope of an earlier version of AISlide is refused (SESSION_FROM_EARLIER_VERSION): open the last saved PPTX with open_pptx instead. No arbitrary filesystem access, original mutation or storage consent changes.', { recovery_json: recoveryJson }, false, async ({ recovery_json }, signal) => {
	assertDeckCapacity();
	const state = await client.recoverSession(JSON.parse(recovery_json), { signal });
	const deck_id = randomUUID(); storeHandle(decks, deck_id, state);
	return { deck_id, revision: state.revision, capacity_profile: state.capacityProfile, can_undo: state.canUndo, can_redo: state.canRedo, history_boundary: state.historyBoundary };
});
register('authoring_capabilities', 'Read current supported authoring operations, schemas and limits. limits.open_decks is the number of decks that can stay open per session. Native preservation may reject edits; no Office parity or future implementation claims.', {}, true, async (_input, signal) => {
	const capabilities = await client.authoringCapabilities({ signal });
	return { ...capabilities, limits: { ...capabilities.limits, open_decks: MAX_OPEN_DECKS } };
});
register('format_text_element', 'Return a validated element with a Unicode-scalar range styled by core rich_text. No document state or history is changed.', { element: elementSchema, start: z.number().int().min(0).max(4000), end: z.number().int().min(0).max(4000), style: runStyleSchema }, true, async (input, signal) => client.formatTextElement(input, { signal }));
register('replace_element_text', 'Return a validated element with replaced text and retained supported rich formatting. Does not change any document or flatten dynamic fields.', { element: elementSchema, text: z.string().max(4000) }, true, async (input, signal) => client.replaceElementText(input, { signal }));
register('set_table_cell_text', 'Return a validated table with synchronized plain and rich cell text, retaining cell formatting. Does not change any document.', { element: elementSchema, row: rowIndex, column: columnIndex, text: z.string().max(200) }, true, async (input, signal) => client.setTableCellText(input, { signal }));
register('edit_vector', 'Return a validated polygon with a normalized closed path, retaining all other element fields. Reject locked elements. Does not change any document.', { element: elementSchema, path: pathSchema }, true, async (input, signal) => client.editVector(input, { signal }));
register('replace_deck', 'Replace a strictly typed scene in one revision, retaining sources and native origin. Native preservation, field identity and geometry checks remain authoritative; no arbitrary XML is accepted.', { ...mutationInput, deck: deckSchema }, false, async ({ deck_id, expected_revision, deck }, signal) => {
	const state = getDeck(deck_id); await state.replaceDeck(deck, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('update_rich_notes', 'Atomically update typed notes paragraphs and their plain projection. Up to 8000 Unicode scalars. Native unrepresentable paragraph changes fail closed; unchanged fields, styles and parts remain native. One Undo.', { ...mutationInput, slide_id: slideId, paragraphs: notesParagraphsSchema }, false, async ({ deck_id, expected_revision, slide_id, paragraphs }, signal) => {
	const state = getDeck(deck_id); await state.updateRichNotes(slide_id, paragraphs, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('update_auxiliary_design', 'Update separate notes and handout masters in real notes-page coordinates. Creates native OOXML parts and preserves unknown existing content. Does not add slide masters, change print imposition or certify Office rendering. Native removal and ambiguous masters are rejected.', { ...mutationInput, design: auxiliaryDesignSchema }, false, async ({ deck_id, expected_revision, design }, signal) => {
	const state = getDeck(deck_id); await state.updateAuxiliaryDesign(design, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('refresh_fields', 'Refresh slidenum/datetime1..13 caches using explicit caller date and optional HH:mm:ss time. Only en-US dates are evaluated. Missing time, other locales and unknown types retain their caches; no system-clock inference. Shared master page numbers are not overwritten.', { ...mutationInput, reference_date: z.string().length(10).regex(/^\d{4}-\d{2}-\d{2}$/), reference_time: z.string().regex(/^\d{2}:\d{2}:\d{2}$/).optional(), locale: z.string().min(1).max(64).optional() }, false, async ({ deck_id, expected_revision, reference_date, reference_time, locale }, signal) => {
	const state = getDeck(deck_id); await state.refreshFields(reference_date, { signal, expectedRevision: expected_revision, referenceTime: reference_time, locale }); return editAnswer(deck_id, state, { warnings: state.fieldWarnings });
});
for (const [name, schema, apply] of [
	['add_comment', { comment: localCommentSchema }, (state, slide, input, options) => state.addComment(slide, input.comment, options)],
	['reply_comment', { parent_id: slideId, comment: localCommentSchema }, (state, slide, input, options) => state.replyComment(slide, input.parent_id, input.comment, options)],
	['resolve_comment', { comment_id: slideId, resolved: z.boolean() }, (state, slide, input, options) => state.resolveComment(slide, input.comment_id, input.resolved, options)],
	['remove_comment', { comment_id: slideId }, (state, slide, input, options) => state.removeComment(slide, input.comment_id, options)],
]) {
	register(name, 'Edit legacy native comments with AISlide-local reply/resolution state in one revision. Author and timestamp are explicitly supplied plaintext, not authenticated identities or service mentions. Resolve false reopens; removing a parent removes its replies. Not modern PowerPoint thread semantics.', { ...mutationInput, slide_id: slideId, ...schema }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
		const state = getDeck(deck_id); await apply(state, slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
	});
}
register('modern_comment', 'Edit native modern comment threads with active/resolved/closed state and nonrecursive replies. New identities are local offline GUIDs, not authenticated users. New anchors must explicitly be unknown; existing opaque anchors and rich XML are preserved. Unsupported body edits and slide copies fail closed. One Undo.', { ...mutationInput, slide_id: slideId, operation: modernOperation }, false, async ({ deck_id, expected_revision, slide_id, operation }, signal) => {
	const state = getDeck(deck_id); await state.modernComment(slide_id, operation, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('set_reading_order', 'Set all top-level IDs exactly once or clear the explicit order. Also changes native z-order and may change overlaps. No screen-reader or group-order certification.', { ...mutationInput, slide_id: slideId, order: readingOrderSchema }, false, async ({ deck_id, expected_revision, slide_id, order }, signal) => {
	const state = getDeck(deck_id); const result = await state.setReadingOrder(slide_id, order, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state, { warnings: result.warnings });
});
register('check_accessibility', 'Read bounded core accessibility findings and coverage limitations. Text contrast is compared with one known solid color behind the text (the fill of the shape that holds it, where the outline of a rectangle, rounded rectangle or ellipse contains the text and a turned shape is judged like an upright one, a covering shape below it, or the inherited or own slide background; a connector or an unfilled outline whose stroke crosses the text, and the reach of a shadow, glow or reflection, are unsupported), including text in groups; contrast_checked and contrast_unsupported count text elements, and each unsupported issue names its reason (background_not_solid, partial_cover, unsupported_backdrop, transformed_text, text_highlight_or_baseline). checked_features lists capabilities, not what ran on this deck. Not WCAG certification or a screen-reader test.', { deck_id: handle }, true, async ({ deck_id }, signal) => getDeck(deck_id).checkAccessibility({ signal }));
register('inspect_document', 'Read removable-category counts and separate masked email/phone/personal-property candidates with numeric locations in current_deck and embedded_origin scopes. unused_media counts every part that no slide shows or uses, such as old charts and workbooks, not only images. definition is how the slides were made (report, sources, parts, removed IDs), with report_sections, managed_parts and stale_parts. file_details names what the file says beside its slides: thumbnail (picture of the first slide), slide_titles, comment_authors; every clean copy drops the first and fits the others. No values, snippets, paths or author names are returned. Candidates require manual review and cannot be clean-copy categories. Bounded scan, no OCR/external access; history retains content. Not proof of complete detection.', { deck_id: handle }, true, async ({ deck_id }, signal) => getDeck(deck_id).inspectDocument({ signal }));
register('export_clean_copy', 'Export only a NEW PPTX to give away, with confirmed=true. Source session/history are unchanged. Without categories it removes definition: the report, sources, part definitions and removed IDs together (slides stay editable, but not with update_part/update_graph). custom_xml includes it. Stale part definitions always go. Notes and comments stay unless selected. Refuses signed, encrypted or protected packages; never unprotects. Classification-labelled packages are refused unless categories has only definition and custom_xml. Inspection is incomplete, not a guarantee of secret removal. Requires the approved output directory and a new filename.', { ...mutationInput, categories: cleanCategories.optional(), confirmed: z.literal(true), filename: filenameSchema }, false, async ({ deck_id, expected_revision, categories, confirmed, filename }, signal) => {
	if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
	const state = getDeck(deck_id); if (state.revision !== expected_revision) throw new Error('Revision conflict');
	const new_document_id = randomUUID();
	const result = await state.exportCleanCopy({ new_document_id, ...(categories ? { categories } : {}), confirmed }, { signal });
	if (result.document.id !== new_document_id || result.document.revision !== 0) throw new Error('Core did not return a new clean document');
	if (signal.aborted) throw new Error('Operation cancelled');
	const normalizedFilename = normalizePlainFilename(filename);
	const bytes = Buffer.from(result.base64, 'base64'); const destination = join(outputDirectory, normalizedFilename);
	const cleanup_errors = await publishNewFile(join(outputDirectory, `.aislide-${randomUUID()}.tmp`), destination, bytes, signal);
	return { new_document_id, path: destination, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'), inspection: result.inspection, ...(result.warnings?.length ? { warnings: result.warnings } : {}), ...(cleanup_errors.length ? { cleanup_errors } : {}) };
});
register('search_text', 'Search current scene text using Unicode-scalar ranges and bounded literal matching. Returns {matches, truncated}: at most max_matches matches (default 100, up to 1024) in document order, and truncated=true when more exist; raise max_matches or narrow the query. Does not mutate the document. Unsupported rich content follows the current core support contract.', { deck_id: handle, options: searchSchema }, true, async ({ deck_id, options }, signal) => getDeck(deck_id).searchText(options, { signal }));
register('import_proofing_dictionary', 'Parse supplied UTF-8 word-list or JSON dictionary content locally. 512 KiB maximum. User must have rights to the supplied data. No paths, OS install, model, or network lookup.', { language: proofLanguageSchema, format: z.enum(['wordlist', 'json']), content: z.string().max(524288) }, true, async (input, signal) => client.importProofingDictionary(input, { signal }));
register('proof_text', 'Local word-list membership check, up to five one-edit suggestions, synonyms and exact bilingual term lookup. Without a supplied dictionary only a tiny representative en-US sample is available. Not grammar checking, a complete dictionary, or sentence translation.', { text: z.string().max(8000), language: proofLanguageSchema, dictionary: optional(proofDictionarySchema), term: z.string().min(1).max(128).optional(), target_language: proofLanguageSchema.optional() }, true, async (input, signal) => client.proofText(input, { signal }));
register('copy_format', 'Read a typed top-level text/shape, rect/polygon, picture, table or chart style. Text accepts paragraph/run indices; others require zero. Does not copy content, data, links, highlights, language, geometry or font resources.', { deck_id: handle, slide_id: slideId, id: slideId, paragraph_index: z.number().int().min(0).max(255).optional(), run_index: z.number().int().min(0).max(4095).optional() }, true, async ({ deck_id, slide_id, ...input }, signal) => getDeck(deck_id).copyFormat(slide_id, input, { signal }));
register('sample_slide_pixel', 'Read a composited pixel from a core-rendered slide, not the screen. Zero-based integer slide-pixel coordinates. Read-only; returns rendering warnings, not Office parity.', { deck_id: handle, slide_id: slideId, x: z.number().int().min(0).max(4095), y: z.number().int().min(0).max(4095) }, true, async ({ deck_id, slide_id, x, y }, signal) => getDeck(deck_id).sampleSlidePixel(slide_id,x,y,{ signal }));
register('compute_chart_presentation', 'Read-only bounded Cartesian projection: normalized SVD regression, absolute error endpoints, axes/ticks and numeric-format subset. 6 series, 32 categories, 256 trend points, 100000 forecast X units. Does not replace raw native chart/workbook values; not Office parity.', chartSchema.shape, true, async (input, signal) => client.computeChartPresentation(input, { signal }));
register('render_element_preview', 'Generate inert SVG from typed chart/text/shape using shared core. No raw SVG input, document mutation, external fetch or Office parity. Default WordArt adjustments only; installed fonts, not embedded document fonts.', { element: elementSchema.refine(element => ['chart', 'text', 'shape'].includes(element.type)), theme: themeSchema.optional() }, true, async ({ element, theme }, signal) => client.renderElementPreview(element, theme, { signal }));
register('apply_format', 'Apply a typed style to 1-128 compatible top-level objects atomically. Text snapshots unify supplied run formatting; mixed-run changes return FORMAT_PAINTER_RUNS_UNIFIED in renderWarnings. Use kind:"filled" with surface/effects for appearance-only updates without changing rich text, or partial set_surface/set_effects in apply_operations. Preserves data, content, geometry, links, highlights, language and fields. Tables require equal grid dimensions; charts equal series count. Incompatible, locked, hidden or unknown native targets fail closed. One Undo.', { ...mutationInput, slide_id: slideId, ids: z.array(slideId).min(1).max(128), style: formatSnapshotSchema }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); await state.applyFormat(slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('set_proofing_language', 'Set an explicit proofing-language tag on all runs of one text box or shape. Does not install a dictionary or translate text. Revision checked and undoable.', { ...mutationInput, slide_id: slideId, id: slideId, language: proofLanguageSchema }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); await state.setProofingLanguage(slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('replace_text', 'Replace all or explicitly selected literal matches in one revision. Returns replacement_count, per-match changes (slide_id, element_id, is_notes, part_id, start/end, before/after snippets), stale_parts if managed parts became stale, and renderWarnings (including TEXT_OVERFLOW and MANAGED_PART_STALE). Set options.on_overflow="error" to reject atomically on overflow, or options.skip_managed_parts=true to skip text inside managed parts. replace_all fails with a Limit error when more than search.max_matches matches exist, so it never replaces a prefix; selected matches apply as listed. Match expected values, document integrity and native preservation are checked; no regex or hidden model calls.', { ...mutationInput, options: replaceSchema }, false, async ({ deck_id, expected_revision, options }, signal) => {
	const state = getDeck(deck_id); await state.replaceText(options, { signal, expectedRevision: expected_revision });
	const report = state.textReplace;
	return editAnswer(deck_id, state, report ? { replacement_count: report.replacement_count, changes: report.changes, ...(report.stale_parts?.length ? { stale_parts: report.stale_parts } : {}) } : {});
});
register('replace_font', 'Replace exact explicit font-family names using the current core text contract, with revision checking and Undo. Never installs fonts or replaces theme tokens blindly.', { ...mutationInput, from: z.string().min(1).max(100), to: z.string().min(1).max(100) }, false, async ({ deck_id, expected_revision, from, to }, signal) => {
	const state = getDeck(deck_id); await state.replaceFont(from, to, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
for (const [name, method, schema, description] of [
	['format_text', 'formatText', { start: z.number().int().min(0).max(4000), end: z.number().int().min(0).max(4000), style: runStyleSchema }, 'Apply a RunStyle to a Unicode-scalar range [start,end) in a text box or shape; preserves rich runs outside the selection.'],
	['replace_text_content', 'replaceTextContent', { text: z.string().max(4000) }, 'Replace the text of a text box or shape with rich-format preservation; synchronize plain text and paragraphs.'],
	['update_paragraphs', 'updateParagraphs', { paragraphs: paragraphsSchema }, 'Replace typed rich paragraphs and synchronize plain text in one revision. Empty paragraphs clear the text.'],
	['edit_table', 'editTable', { operations: tableOperationsSchema }, 'Apply typed table edits atomically. set_cell_style and update_format.cells merge only supplied cell properties (including nested text_style/text_format fields; pass null to clear a field, [] clears all cells/merges, null clears a track). Use replace_cell_style or replace_format for explicit full replacement (cleared explicit cell properties are reported in renderWarnings). Cell text_format supports alignment, bullet, font_family, italic, underline and paragraphs; set vertical alignment on cell style.vertical and padding on style.padding. A new row or column takes the look of its neighbor. insert_row/remove_row/insert_column/remove_column edit table XML locally when safe, preserving PowerPoint a16:rowId/a16:colId extensions on surviving rows/columns; tables with unrepresented custom native formatting reject structural replacement with the first differing XML path. Reject nonempty merge subordinates and edits crossing merges.'],
	['apply_image_edit', 'applyImageEdit', { image: preparedImageSchema }, 'Apply explicitly prepared PNG/JPEG bytes to a picture, retaining its frame, crop and alt text; a picture of another shape is cut to that frame anew. Verify actual dimensions; discard any superseded SVG source. No implicit image processing.'],
]) {
	register(name, `${description} Requires revision and passes native preservation validation before SDK acceptance.`, { ...mutationInput, slide_id: slideId, id: slideId, ...schema }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
		const state = getDeck(deck_id); await state[method](slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
	});
}
register('combine_shapes', 'Union, intersect, subtract, XOR or fragment 2-32 filled rectangles/polygons. Beziers adaptively flatten within 0.25 slide pixels before clipping; output is polygonal, not exact Bezier. Fragment partitions covered areas into up to 128 nonoverlapping connected objects (result_id, result_id-2, ...). First ID defines style. 4096 vertices, 256 commands per compound path and 262144 edge-pair work budget. Transforms/effects, unsafe native content and empty results reject. One Undo; no Office parity.', { ...mutationInput, slide_id: slideId, ids: z.array(z.string().min(1).max(80)).min(2).max(32), operation: z.enum(['union', 'intersect', 'subtract', 'xor', 'fragment']), result_id: z.string().min(1).max(80) }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); const result = await state.combineShapes(slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state, { effects: result.effects, changes: result.changes });
});
register('edit_selection', 'Transform, align, distribute, group, ungroup, copy, cut or paste a typed structural selection. Copy has no mutation. Returns clipboard/effects; only verifiable current-document copies map metadata. Raw XML is not in bundles; imported topology or raw-copy loss may be rejected.', { ...mutationInput, slide_id: slideId, operation: selectionSchema, clipboard: optional(clipboardSchema) }, false, async ({ deck_id, expected_revision, slide_id, operation, clipboard }, signal) => {
	const state = getDeck(deck_id); const result = await state.editSelection(slide_id, operation, { clipboard, signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state, { clipboard: result.clipboard, effects: result.effects, changes: result.changes });
});
register('resize_canvas', 'Resize both page dimensions within 320..4096 using scale or keep. scale scales masters, layouts and slide content alike, text sizes by the smaller factor; every managed part becomes stale, and update_part refuses it until the page has its former size again. keep leaves slide content where it is, scales masters and layouts down to a smaller page, and is refused with the slide, the element and its frame when an element would lie outside. To give one part another size, send update_part with a new layout in apply_operations instead. One undoable document revision.', { ...mutationInput, width: z.number().int().min(320).max(4096), height: z.number().int().min(320).max(4096), mode: z.enum(['scale', 'keep']) }, false, async ({ deck_id, expected_revision, ...input }, signal) => {
	const state = getDeck(deck_id); await state.resizeCanvas(input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('edit_image', 'Prepare a locally edited PNG/JPEG object without document or file mutation. Explicit brightness, contrast, saturation, grayscale, RGB background key and resize; JPEG alpha requires an explicit matte. Keying is not segmentation.', { base64: preparedImageSchema.shape.base64, mime_type: preparedImageSchema.shape.mime_type, params: imageParamsSchema }, true, async (input, signal) => client.editImage(input, { signal }));
register('text_assist', 'Generate a review-only full-text proofreading or translation candidate with a configured local loopback model. Strict JSON, 8000 scalar limit, no remote providers, no fallback or automatic application. Model quality is unverified.', { input: z.object({ task: z.enum(['proofread', 'translate']), text: z.string().min(1).max(16000), language: proofLanguageSchema, target_language: proofLanguageSchema.nullable().optional() }).strict() }, true, async ({ input }, signal) => client.textAssist(input, { signal }));
register('apply_text_assist', 'Apply a reviewed candidate atomically after checking revision, source SHA-256 and expected old text. Preserves paragraph formatting via rich replacement; fields and unsafe native content reject. One Undo.', { ...mutationInput, slide_id: slideId, id: slideId, expected_text: z.string().min(1).max(16000), candidate: z.object({ text: z.string().min(1).max(16000), source_sha256: z.string().regex(/^[0-9a-f]{64}$/) }).strict() }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); await state.applyTextAssist(slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('segmentation_status', 'Read sanitized local U2NetP model setup status. Verified bytes do not prove inference availability or quality. No download or document mutation.', {}, true, async (_input, signal) => client.segmentationStatus({ signal }));
register('segment_image', 'Generate a review-only PNG with U2NetP general saliency on local CPU. Explicit model setup and dataset terms acknowledgement required. Fixed pinned model, no path/URL inputs or runtime downloads, no color-key fallback. Native inference is non-preemptible; cancelled results are discarded. Use apply_image_edit separately.', { base64: preparedImageSchema.shape.base64, mime_type: preparedImageSchema.shape.mime_type }, true, async (input, signal) => client.segmentImage(input, { signal }));
register('inspect_template', 'Inspect bounded POTX topology before the 32-layout document limit: up to eight masters, 256 layouts and 256 sample slides. Returns exact package-part IDs, names, ownership and source SHA-256, and theme_fonts per master: each major/minor Latin, East Asian and complex-script slot with the package\'s font, whether it is specified, empty or omitted, and whether AISlide has it installed. An empty slot means PowerPoint chooses by language and installation; AISlide previews with a stand-in. Each master and layout also reports its transition (p:transition; layouts add the effective one a slide inherits), whether it sets animations (p:timing) and the count and uncompressed size of the image parts it references (layouts also with their master\'s), and sample_slides counts the samples that set their own; AISlide does not play or edit these, and PowerPoint applies a master\'s or layout\'s transition to every slide that inherits it. Optional options (as for import_template) add import: what that import would retain and remove, without creating a document. Inspection is not editable-content or Office-parity approval. Inert external hyperlinks are preserved without fetching; external resources and protected content reject. No files, network or document mutation.', { kind: z.literal('potx'), base64: archiveBase64, options: templateSelectionSchema.optional() }, true, async (input, _signal, options) => client.inspectTemplate(input, options));
register('import_template', 'Create a NEW document from explicit POTX or THMX bytes. POTX options select inspected master/layout IDs or unambiguous names, optionally exclude sample slides and explicitly strip sections, transitions (strip_transitions) or animations (strip_animations) from the imported copy; they default to keeping everything. Returns compact masters and layouts with source_id, document id, name and master_id, theme_fonts (the fonts each theme names and the slots it leaves empty, as design_tokens reports them) and template_effects (the transitions, animations and images of what was retained, and how many transitions and animations were removed, as inspect_template reports them); use document id or an unambiguous name for insert/assign_layout. Retained samples must use selected layouts. Selection is not sanitization: unselected payloads remain embedded. Defaults preserve prior behavior; THMX rejects POTX options. No files, fetches, original overwrite or protection changes.', { kind: templateKind, base64: archiveBase64, options: templateSelectionSchema.optional(), plan_id: planArgument }, false, async ({ plan_id, ...input }, signal, options) => {
	const plan = planFor(plan_id, 'import_template');
	assertDeckCapacity();
	const id = randomUUID(); const state = await client.importTemplate(id, input, options);
	const { theme_fonts } = await client.designTokens(state.view.deck, { signal });
	let template_effects;
	if (input.kind === 'potx') {
		// The same selection and stripping run again on the original bytes, without a document, so the report matches what was imported.
		try { template_effects = (await client.inspectTemplate({ kind: 'potx', base64: input.base64, options: input.options ?? {} }, { signal })).import; }
		catch (reason) { if (signal.aborted) throw reason; template_effects = { unavailable: reason instanceof Error ? reason.message : String(reason) }; }
	}
	if (signal.aborted) throw new Error('Operation cancelled');
	storeHandle(decks, id, state);
	const summary = state.getSummary({ limit: 0 });
	return { deck_id: id, revision: state.revision, slides: summary.slide_count, kind: input.kind, masters: summary.masters, layouts: summary.layouts, theme_fonts, ...(template_effects ? { template_effects } : {}), ...(state.importWarnings.length ? { warnings: state.importWarnings } : {}), ...planReceipt(plan_id, plan) };
});
register('inspect_master_source', 'Inspect supplied PPTX/POTX bytes for source SHA-256, page size and selectable master/slide IDs with importability reasons. No files, source handles, network access or document mutation; not Office visual parity.', masterSourceSchema.shape, true, async (input, _signal, options) => client.inspectMasterSource(input, options));
register('preview_master_import', 'Preview 1-8 distinct inspected source masters or sample slides as editable design content under exact source and base revision/hash guards. Returns candidate hash, Design and preview_slides as JSON only; no cached candidate, files, document or Undo changes. Not Office visual parity.', { ...mutationInput, expected_hash: expectedHash, input: masterImportSchema }, true, async ({ deck_id, expected_revision, expected_hash, input }, signal) => {
	return { deck_id, ...await getDeck(deck_id).previewMasterImport(input, { signal, expectedRevision: expected_revision, expectedHash: expected_hash }) };
});
register('import_masters', 'Import selected PPTX/POTX master or sample-slide design content after recomputing and verifying the source SHA-256, base revision/hash and expected candidate hash. Preserves existing slides and origin, records one Undo, and rejects unsafe native content. No files, fetches or candidate storage; not Office visual parity.', { ...mutationInput, expected_hash: expectedHash, input: masterImportSchema, expected_candidate_hash: contentHash }, false, async ({ deck_id, expected_revision, expected_hash, input, expected_candidate_hash }, signal) => {
	const state = getDeck(deck_id);
	await state.importMasters(input, expected_candidate_hash, { signal, expectedRevision: expected_revision, expectedHash: expected_hash });
	return editAnswer(deck_id, state, { office_visual_parity: false });
});
register('export_template', 'Save a new POTX or THMX only inside the operator-approved output directory. Filename extension must exactly match kind. A POTX has no report, but it keeps the sources, part definitions and guided input: make it from a clean copy to give it away. Never overwrites a file or converts protected/signed/macro content.', { deck_id: handle, kind: templateKind, filename: templateFilename }, false, async ({ deck_id, kind, filename }, signal) => {
	if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
	filename = normalizePlainFilename(filename);
	if (!filename.endsWith(`.${kind}`)) throw new Error('Template filename extension must match kind');
	const result = await getDeck(deck_id).exportTemplate(kind, { signal });
	if (result.filename !== `template.${kind}`) throw new Error('Core returned an unexpected template format');
	if (signal.aborted) throw new Error('Operation cancelled');
	const bytes = Buffer.from(result.base64, 'base64'); const destination = join(outputDirectory, filename);
	const cleanup_errors = await publishNewFile(join(outputDirectory, `.aislide-${randomUUID()}.tmp`), destination, bytes, signal);
	return { path: destination, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'), kind, ...(cleanup_errors.length ? { cleanup_errors } : {}) };
});
register('create_presentation', 'Create a blank one-slide presentation, for freeform pages or an exact recreation; compile_report makes a whole designed deck from an outline in one call. Optional setup applies a design preset, then explicit theme and font family before revision zero. Set fonts before inserting parts or graphs. Font names do not install fonts. No synthetic report, file writes or network access.', { title: z.string().min(1).max(120), setup: z.object({ design_preset: z.enum(['public', 'minimal', 'stylish', 'pop', 'dynamic', 'trust', 'luxury']).optional(), theme: themeSchema.optional(), font_family: z.string().min(1).max(100).refine(value => value.trim().length > 0 && !/[\u0000-\u001f\u007f-\u009f]/u.test(value), 'Use a nonempty font name without control characters').optional() }).strict().optional(), plan_id: planArgument }, false, async ({ title, setup, plan_id }, signal, options) => {
	const plan = planFor(plan_id, 'create_presentation');
	assertDeckCapacity();
	const id = randomUUID(); const state = await client.createPresentation(id, title, { ...options, setup }); storeHandle(decks, id, state);
	return { deck_id: id, revision: state.revision, slides: 1, ...planReceipt(plan_id, plan) };
});
register('verify_recovery', 'Verify caller-supplied recovery JSON with document::verify. Checks shape, content hash, source bindings and native origin; never trusts database hashes, accesses storage or removes protection. Returns the verified document without mutation.', { document_json: recoveryJson }, true, async ({ document_json }, signal, options) => client.verifyRecovery(JSON.parse(document_json), options));
register('recover_presentation', 'Verify supplied recovery JSON and create a NEW session with empty Undo/Redo history. Never replaces an open deck, reads a recovery database, or bypasses protected origin validation.', { document_json: recoveryJson }, false, async ({ document_json }, signal, options) => {
	assertDeckCapacity();
	const state = await client.recoverPresentation(JSON.parse(document_json), options);
	if (signal.aborted) throw new Error('Operation cancelled');
	const id = randomUUID(); storeHandle(decks, id, state);
	return { deck_id: id, revision: state.revision, hash: state.hash, slides: state.slideCount };
});
register('preview_presentation', 'Read selected pages as actual MCP PNG/JPEG images with slide IDs, coordinates, revision/hash and warnings, and with the preflight of these pages in short: errors and warnings to correct, and design_advice (what might make the deck better to look at, for its content to decide). Compact default (detail="summary" in all profiles): 640px JPEG contact sheet, 384KiB images, first 1-8 pages with page_scope showing unselected pages. detail=full restores core defaults (PNG, explicit selection for decks over eight pages). Explicit options override defaults; maximum 1600px, 2MiB encoded, 4MiB response. Only encoded-byte overflow shrinks at 75% then 56.25%, minimum 160px; selected pages are retained. quality_reduced and actual_max_dimension disclose reduction; overflow=error forbids shrink. include_images=false still renders; use get_deck_summary for metadata without rendering. No files, network or Undo changes; not Office parity.', { deck_id: handle, options: previewOptions.optional(), include_images: z.boolean().optional(), detail: detailSchema }, true, async ({ deck_id, options, include_images, detail }, signal) => {
	const state = getDeck(deck_id);
	const total = state.getSummary({ limit: 0 }).slide_count;
	if (compactResponse(detail)) options = { max_dimension: 640, layout: 'contact_sheet', format: 'jpeg', max_output_bytes: 384 * 1024, preflight: true, ...options, page_indices: previewSelection(total, options) };
	const result = await withFullDetailPageGuidance(detail, options, total, () => state.previewPresentation(options, { signal }));
	return previewResult({ deck_id, ...result, ...(compactResponse(detail) && result.preflight ? { preflight: shortReport(result.preflight) } : {}), ...(compactResponse(detail) ? { page_scope: { total, selected: result.pages.length, unselected: total - result.pages.length } } : {}) }, include_images);
});
register('preflight_presentation', 'Read bounded visual diagnostics for 1-8 selected pages: renderer clipping/glyph/font warnings, transformed off-slide frames, text overlap, connector-label interference, rounded-container corner and padding heuristics, small text and density. Template-owned SMALL_TEXT and FONT_FALLBACK are informational, deduplicated with affected-page coverage; include_inherited:false omits inherited-only findings. THEME_FONT_UNSET is a warning, one per page, for text that depends on a theme font the template leaves empty (PowerPoint chooses by language and installation); it stays a warning for template-owned text. SLIDE_TRANSITION and SLIDE_ANIMATIONS are info findings, per page, for the slide-show transition a slide shows (set on the slide, else on its layout, else on its master) and the animations an imported template defines; AISlide neither plays nor edits them, and import_template can strip them; include_inherited:false keeps only the ones the slide itself sets. The report field deck_composition is the part mix of the whole deck (slides per preset, longest runs, relationship diagrams, slides without a managed part, and stale_parts when a managed part was edited by hand after it was created), information for review and never a quota. The report field design_advice is a list of its own: what might make the deck better to look at and to follow, for the whole deck (no opening, sections or page numbers, runs of text-only or equal slides, titles that jump, many fonts) and for the selected pages (mostly empty boxes or slides, crowding, a second headline, near misses in alignment, uneven gaps, poor line ends, enlarged pictures). It has no severity: take up what serves the content, and never invent content for it. SMALL_TEXT is information for part text at a preset-fixed size, for the unchanged 12px source and page text of guided slides, and for the dates, footers and slide numbers of an opened presentation, each as one finding for all the selected pages (affected_page_indices). Verified managed graph badge/own-edge pairs are excluded, and the group frame of a verified diagram only collides with a connector over its heading text; hand-made, changed or other-edge crossings remain reportable. For a verified managed diagram the report repeats what the diagram finds about its labels, which is otherwise only in graphDiagnostics: GRAPH_LABEL_OVERLAP and GRAPH_LABEL_BORDER_OVERLAP (an edge label over a node, another label or a group border), GRAPH_EDGE_LABEL_WRAPPED (info; an edge label broken into lines for want of a one-line position), GRAPH_NODE_LABEL_SHRINK_LIMIT, and GRAPH_NODE_LABEL_SHRUNK and GRAPH_NODE_DETAIL_SHRUNK (node text drawn smaller than it asks for, because it does not fit the node). Generic chart parity notices are summarized once per page as info with element_ids; include_preview_notices:false omits them. Specific chart limits remain warnings. Returns IDs, part_ids (the managed part to repair through update_part or update_graph), scopes, bounds, evidence and repair suggestions. No automatic edits, external fetch, factual verification, Office parity or accessibility certification. Backgrounds are not text collisions; attached connector endpoints are excluded. Run check_accessibility separately.', { deck_id: handle, options: z.object({ page_indices: previewOptions.shape.page_indices, min_font_size: z.number().min(8).max(48).optional(), include_inherited: z.boolean().describe('Default true. False omits inherited-only template findings; slide-owned diagnostics and slide/template interactions remain actionable.').optional(), include_preview_notices: z.boolean().describe('Default true. False omits the page-level info notice that the preview only comes near a chart (CHART_PREVIEW); every other finding is unchanged.').optional() }).strict().optional() }, true, async ({ deck_id, options }, signal) => {
	return { deck_id, ...await getDeck(deck_id).preflightPresentation(options, { signal }) };
});
register('set_references', 'Explicitly arrange approved distribution references in one Undo. Only publish=true entries are retained; publication returns supplied/published/excluded counts without URLs. Stable slide IDs and citation numbering, full names and URLs with URL-only hyperlinks. auto/footnotes prefer a clear footer; otherwise appendix pages and markers in the bottom quarter with at least 8px clearance. appendix always uses pages with markers. No free marker band rejects atomically with bottommost candidate coordinates and only intersecting obstacle IDs. Explicitly choose appendix_only for dense slides: no cited-slide additions, with current 1-based deck page numbers in separate appendix captions, never private slide titles or notes. Caption frames reserve maximum supported page-number widths; reorder, deletion and appendix movement update text and ownership without reflow. Never move or shrink body content. Ordinary edits preserve placement and appendix order; preflight REFERENCE_COLLISION requests explicit repair. Managed content rejects direct edits; pass entries:[] with detach_managed:true to keep manual edits and stop automatic reference management without deleting pages or shapes. Preserves notes and existing private metadata: not a privacy scrub. No URL fetch. Include appendix pages for customer/PDF delivery.', { ...mutationInput, expected_hash: expectedHash, options: z.object({ entries: z.array(z.object({ id: z.string().regex(/^[A-Za-z0-9_-]{1,40}$/), name: z.string().min(1).max(200), url: z.string().max(2048), slide_ids: z.array(slideId).min(1).max(128), publish: z.boolean().optional() }).strict()).max(64), placement: z.enum(['auto', 'footnotes', 'appendix', 'appendix_only']).optional(), title: z.string().min(1).max(120).optional(), font_size: z.number().min(16).max(32).optional(), detach_managed: z.boolean().optional() }).strict() }, false, async ({ deck_id, expected_revision, expected_hash, options }, signal) => {
	await getDeck(deck_id).setReferences(options, { expectedRevision: expected_revision, expectedHash: expected_hash, signal });
	return { ...deckSummary(deck_id), publication: getDeck(deck_id).referencePublication };
});
register('finalize_presentation', 'Publish a delivery from the exact revision/hash in the approved output directory. Always includes the complete PPTX and manifest; optional PDF/PNG preview select at most eight zero-based pages. Compact default (detail="summary" in all profiles): 640px contact sheet of the first eight pages and preflight of every page; page_indices limits both to its pages. page_scope counts the pages this call actually rendered or preflighted (manifest checks list them), and as drawn those in the PDF or preview where they are fewer; with preview=none, preflight=false and no pdf it is selected:0, a PPTX-only delivery with no page checked. detail=full restores core defaults. PDF/notes/source-report are off by default; notes/source_report explicitly export plaintext. All generation, byte budgets and destination names are checked before publication; manifest last. A name that is taken fails with code NAME_TAKEN and existing_filenames; choose another name. No overwrite, source mutation, automatic persistence, factual verification or Office parity guarantee. Partial failures report published paths; multi-file output is not crash-atomic. Returns one preview unless include_images=false.', { ...mutationInput, expected_hash: expectedHash, name: deliveryName, options: deliveryOptions.optional(), include_images: z.boolean().optional(), detail: detailSchema }, false, async ({ deck_id, expected_revision, expected_hash, name, options, include_images, detail }, signal) => {
	if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
	name = normalizePlainFilename(name);
	const state = getDeck(deck_id);
	const total = state.getSummary({ limit: 0 }).slide_count;
	if (compactResponse(detail)) {
		// Eight pages can be drawn. The preflight inspects every page, unless the call names pages or asks for the drawn ones only.
		const draws = options?.pdf === true || options?.preview !== 'none';
		const inspects = options?.preflight !== false;
		const whole = inspects && options?.page_indices == null && options?.preflight_scope !== 'selected';
		// A delivery that draws and checks no page has no selection to record.
		options = { max_dimension: 640, ...options, ...(draws || inspects && !whole ? { page_indices: previewSelection(total, options) } : {}), ...(whole && total > 8 ? { preflight_scope: 'all' } : {}) };
	}
	const result = await withFullDetailPageGuidance(detail, options, total, () => state.prepareDelivery(options, { expectedRevision: expected_revision, expectedHash: expected_hash, signal }));
	if (signal.aborted) throw new Error('Operation cancelled');
	if (state.revision !== expected_revision || state.hash !== expected_hash) throw new Error('Delivery base changed; inspect the current deck before exporting');
	const items = result.files.map(file => {
		const bytes = Buffer.from(file.base64, 'base64');
		if (bytes.length !== file.byte_length || createHash('sha256').update(bytes).digest('hex') !== file.sha256) throw new Error('Core delivery artifact hash mismatch');
		return { filename: `${name}${file.suffix}`, bytes };
	});
	const files = result.files.map(({ base64: _base64, suffix: _suffix, byte_length, ...file }, index) => ({ ...file, filename: items[index].filename, path: join(outputDirectory, items[index].filename), bytes: byte_length }));
	const coreGitCommit = result.manifest.producer.git_commit ?? 'unknown';
	const mcpGitCommit = await mcpGitCommitRead;
	const gitCommit = coreGitCommit !== 'unknown' ? coreGitCommit : mcpGitCommit;
	const limitations = Array.isArray(result.manifest.limitations) ? [...result.manifest.limitations] : [];
	if (coreGitCommit !== 'unknown' && mcpGitCommit !== 'unknown' && coreGitCommit !== mcpGitCommit) {
		limitations.push(`MCP JS commit (${mcpGitCommit}) differs from core binary commit (${coreGitCommit}); rebuild core binary for matching provenance`);
	}
	const manifestValue = { ...result.manifest, limitations, producer: { ...result.manifest.producer, name: serverInfo.name, version: serverInfo.version, git_commit: gitCommit, core_version: result.manifest.producer.version, core_git_commit: coreGitCommit, mcp_git_commit: mcpGitCommit, transport: 'mcp-stdio' },
		files: files.map(({ path: _path, ...file }) => file) };
	const manifestBytes = Buffer.from(JSON.stringify(manifestValue, null, 2));
	const manifestFilename = `${name}.manifest.json`;
	const manifest = { filename: manifestFilename, path: join(outputDirectory, manifestFilename), bytes: manifestBytes.length, sha256: createHash('sha256').update(manifestBytes).digest('hex') };
	items.push({ filename: manifestFilename, bytes: manifestBytes });
	if (items.reduce((total, item) => total + item.bytes.length, 0) > (options?.max_output_bytes ?? 32 * 1048576)) throw new Error('Delivery including manifest exceeds output budget');
	const thumbnail = result.files.find(file => file.kind === 'preview');
	const checks = { ...result.manifest.checks, preflight_errors: result.manifest.preflight?.findings.filter(finding => finding.severity === 'error').length ?? null,
		preflight_warnings: result.manifest.preflight?.findings.filter(finding => finding.severity === 'warning').length ?? null, design_advice: result.manifest.preflight?.design_advice?.length ?? null, render_warning_count: result.manifest.render_warnings.length };
	const response = { [imageResult]: true, metadata: { status: 'complete', deck_id, revision: result.revision, hash: result.hash, files, manifest, checks, ...(result.manifest.preflight ? { preflight: shortReport(result.manifest.preflight) } : {}),
		...(compactResponse(detail) ? { page_scope: deliveryPageScope(total, result) } : {}),
		multi_file_atomic: false, limitations }, images: thumbnail && include_images !== false ? [{ type: 'image', data: thumbnail.base64, mimeType: thumbnail.mime_type }] : [] };
	if (Buffer.byteLength(JSON.stringify(toolResponse(response))) > Math.min(4 * 1048576, CAPACITY_PROFILES[state.capacityProfile].request_bytes)) throw new Error('Delivery response exceeds budget; lower max_dimension or disable images');
	try { await publishNewBundle(outputDirectory, items, signal); }
	catch (error) {
		if (error instanceof BundlePublicationError) error.delivery_context = { deck_id, revision: result.revision, hash: result.hash, manifest_filename: manifestFilename };
		throw error;
	}
	return response;
});
register('preview_slide_revision', 'Preview 1-16 typed edits on one slide without changing document/history. Returns before/after MCP PNG images, affected IDs, stale metadata impact and an opaque candidate ID valid for 10 minutes in this server process. At most 16 live candidates, edits <=128KiB. translate/align use top-level IDs; set_text_frame/replace_text accept nested IDs in their parent coordinates. Frame edits retain font size. Locked/hidden targets and unsupported native edits reject. No raw patch, XML, URLs or arbitrary paths. Apply explicitly with matching base revision/hash.', { ...mutationInput, expected_hash: expectedHash, slide_id: slideId, edits: revisionEdits, max_dimension: z.number().int().min(160).max(1600).optional(), include_images: z.boolean().optional() }, true, async ({ deck_id, expected_revision, expected_hash, slide_id, edits, max_dimension, include_images }, signal) => {
	expireCandidates();
	if (revisionCandidates.size >= 16) throw new Error('At most 16 live revision candidates; apply, close a deck, or wait for expiry');
	const state = getDeck(deck_id);
	const result = await state.previewSlideRevision(slide_id, edits, { expectedRevision: expected_revision, expectedHash: expected_hash, maxDimension: max_dimension, signal });
	if (signal.aborted) throw new Error('Operation cancelled');
	expireCandidates();
	if (revisionCandidates.size >= 16) throw new Error('At most 16 live revision candidates');
	if (state.revision !== expected_revision || state.hash !== expected_hash || decks.get(deck_id) !== state) throw new Error('Document changed during preview; preview again');
	const candidate_id = randomUUID();
	const before = previewResult(result.before, include_images);
	const after = previewResult(result.after, include_images);
	const response = { [imageResult]: true, metadata: { ...result, deck_id, candidate_id, expires_in_seconds: candidateLifetimeMs / 1000, before: before.metadata, after: after.metadata }, images: [...before.images, ...after.images] };
	const encoded = { content: [{ type: 'text', text: JSON.stringify(response.metadata) }, ...response.images], structuredContent: response.metadata };
	if (Buffer.byteLength(JSON.stringify(encoded)) > Math.min(4 * 1048576, CAPACITY_PROFILES[state.capacityProfile].request_bytes)) throw new Error('Revision preview exceeds response budget; lower max_dimension');
	revisionCandidates.set(candidate_id, { deck_id, expected_revision, expected_hash, slide_id, edits: structuredClone(edits), candidate_hash: result.candidate_hash, expires: performance.now() + candidateLifetimeMs });
	return response;
});
register('apply_slide_revision', 'Apply one unexpired immutable preview candidate to the same deck and exact base revision/hash. Recomputes the core candidate and verifies its content hash, then records one Undo. No-op creates no history. Missing, consumed, stale or cross-deck candidates fail without modifying the document. Does not export files.', { ...mutationInput, expected_hash: expectedHash, candidate_id: handle }, false, async ({ deck_id, expected_revision, expected_hash, candidate_id }, signal) => {
	expireCandidates();
	const candidate = revisionCandidates.get(candidate_id);
	if (!candidate || candidate.deck_id !== deck_id) throw new Error('Unknown, expired or cross-deck revision candidate; preview again');
	if (candidate.expected_revision !== expected_revision || candidate.expected_hash !== expected_hash) throw new Error('Revision candidate base mismatch; preview again');
	const state = getDeck(deck_id);
	await state.applySlideRevision(candidate.slide_id, candidate.edits, { expectedRevision: expected_revision, expectedHash: expected_hash, candidateHash: candidate.candidate_hash, signal });
	revisionCandidates.delete(candidate_id);
	return editAnswer(deck_id, state, { slide_id: candidate.slide_id, candidate_id, can_undo: state.canUndo });
});
register('export_static', 'Export selected/all pages as one multipage PDF or individual PNG/JPEG files in the approved output directory. Exact extension pdf/png/jpg must match format. Multiple images use name-page-NNN.ext in selection order. All names preflight before exclusive publication; racing partial outputs are retained and reported, never deleted. Shared core only, no Office. PDF retains outlined appearance with a positioned searchable/selectable Unicode overlay and basic reading-order/table/alt-text tags; visible text is not editable. Not PDF/UA, WCAG or Office parity certification. 8192px/32MiB core caps and stricter 4MiB JSON bundle cap apply. Does not print.', { deck_id: handle, filename: staticFilename, options: staticOptions }, false, async ({ deck_id, filename, options }, signal) => {
	if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
	filename = normalizePlainFilename(filename);
	const extension = options.format === 'jpeg' ? 'jpg' : options.format;
	if (!filename.endsWith(`.${extension}`)) throw new Error('Static filename extension must match format');
	const result = await getDeck(deck_id).exportStatic(options, { signal });
	const files = result.files.map(file => {
		if (!file.filename.endsWith(`.${extension}`)) throw new Error('Core returned an unexpected static format');
		const name = result.files.length === 1 ? filename : `${filename.slice(0, -extension.length - 1)}-page-${String(file.page_indices[0] + 1).padStart(3, '0')}.${extension}`;
		return { ...file, path: join(outputDirectory, name) };
	});
	if (new Set(files.map(file => file.path)).size !== files.length) throw new Error('Duplicate static output names');
	for (const file of files) {
		try { await lstat(file.path); throw new Error(`${basename(file.path)} already exists in the output directory; choose another filename`); }
		catch (error) { if (error.code !== 'ENOENT') throw error; }
	}
	const published = [];
	const cleanup_errors = [];
	try {
		for (const file of files) {
			const bytes = Buffer.from(file.base64, 'base64');
			cleanup_errors.push(...await publishNewFile(join(outputDirectory, `.aislide-${randomUUID()}.tmp`), file.path, bytes, signal));
			const { base64: _base64, ...metadata } = file;
			published.push({ ...metadata, filename: file.path.split(/[\\/]/).at(-1), sha256: createHash('sha256').update(bytes).digest('hex') });
		}
	} catch (error) { throw new Error(`Static publication failed; public paths were not removed. Published: ${JSON.stringify(published.map(file => file.path))}. ${error.message}`); }
	return { ...result, files: published, ...(cleanup_errors.length ? { cleanup_errors } : {}) };
});
const slideIds = state => state.view.deck.slides.map(slide => slide.id);
// The slides that a call has added and whose IDs its caller did not give.
const addedSlides = (state, before, given = []) => {
	const known = new Set([...before, ...given]);
	const added_slide_ids = slideIds(state).filter(id => !known.has(id));
	return added_slide_ids.length ? { added_slide_ids } : {};
};
register('edit_slides', 'Insert (add), duplicate, remove (delete), move or rename slides in one undoable revision. Preserve native parts and metadata; reject unsafe sections/custom shows and removing the final slide.', { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER), operations: slideOperations }, false, async ({ deck_id, expected_revision, operations }, signal) => {
	const state = getDeck(deck_id); const before = slideIds(state); await state.editSlides(operations, { expectedRevision: expected_revision, signal });
	return editAnswer(deck_id, state, { slides: state.slideCount, ...addedSlides(state, before, operations.map(operation => operation.id)) });
});
register('create_asset', 'Validate PNG/JPEG or prepare inert SVG with a PNG fallback. Compact mode returns an asset_id and dimensions for add_asset; detail=full returns the complete native Element. SVG permits only bounded inert content; supported EMF/WMF records convert explicitly, unknown records reject. Vector input 256KiB. No scripts, external targets, OS execution or network fetches.', { ...assetInput, detail: detailSchema }, true, async ({ detail, ...input }, signal) => {
	const element = await client.createAsset(input, { signal });
	if (!compactResponse(detail)) return element;
	signal.throwIfAborted();
	const format = element.svg ? 'svg' : element.mime_type === 'image/png' ? 'png' : 'jpeg';
	return { ...assets.retain(Buffer.from(element.svg ?? element.base64, 'base64'), format, input.id), width: element.width, height: element.height, alt: element.alt };
});
register('edit_elements', 'Duplicate, remove or reorder a top-level element in one undoable revision. Preserve part metadata and bindings; reject lossy native copies and remove connectors that lose their target.', { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER), slide_id: slideId, operations: elementOperations }, false, async ({ deck_id, expected_revision, slide_id, operations }, signal) => {
	const state = getDeck(deck_id); await state.editElements(slide_id, operations, { expectedRevision: expected_revision, signal });
	return editAnswer(deck_id, state, { slide_id });
});
register('add_asset', 'Insert an SVG/PNG/JPEG asset in one undoable revision. SVG uses a validated PNG fallback and retained inert SVG for native vector export; no external resource fetching. Existing slide content is not rearranged.', { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER), slide_id: slideId, ...assetInput }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); await state.addAsset(slide_id, input, { expectedRevision: expected_revision, signal });
	return editAnswer(deck_id, state, { element_id: input.id });
});
register('graph_catalog', 'List architecture diagram shapes, ports, routing styles, typed schemas, limits and editable examples. Does not create a document or contact a network.', {}, true, async (_input, signal) => withAssetHandleSchema(await client.graphCatalog({ signal })));
register('architecture_icons', 'Search the fixed 1498-entry Azure/Entra, AWS and GCP catalog. Compact mode returns 20 entries per page with vendor notices/provenance; query/provider/offset/limit narrow results. detail=full without filters returns the full catalog. configured checks consent, not integrity or redistribution rights. No artwork, downloads, installation or external fetching.' + querySearchDescription, { ...catalogPage, provider: z.enum(['azure', 'aws', 'gcp']).optional() }, true, async ({ query, provider, offset, limit, detail }, signal) => {
	const catalog = await client.architectureIcons({ signal });
	const hasFilters = Boolean((query ?? '').trim()) || provider !== undefined || offset !== undefined || limit !== undefined;
	if (!compactResponse(detail) && !hasFilters) return catalog;
	const candidates = catalog.icons.filter(icon => !provider || icon.provider === provider);
	const { matching, diagnostics } = filterByQueryTerms(candidates, query, icon => [icon.id, icon.name, ...icon.categories, ...icon.aliases].join(' '));
	const start = offset ?? 0, count = limit ?? 20;
	return { ...catalog, icons: matching.slice(start, start + count), total: matching.length, next_offset: start + count < matching.length ? start + count : null, ...diagnostics };
});
register('architecture_icon_assets', 'Read selected local catalog PNGs after consent, SHA-256 and raster checks. Compact mode returns reusable asset_id instead of base64 (up to 32 IDs and available registry capacity). detail=full returns original bytes for up to 60 distinct IDs, 4MiB per batch. No paths, downloads or transformations. Use asset_id/mime_type/alt for GraphIcon; strip id/width/height.', { ids: z.array(z.string().min(1).max(256)).min(1).max(60).refine(ids => new Set(ids).size === ids.length, 'Duplicate architecture icon IDs are not allowed'), detail: detailSchema }, true, async ({ ids, detail }, signal) => {
	if (compactResponse(detail) && ids.length > 32) throw new Error('Compact icon batches allow at most 32 IDs; request a smaller batch or detail=full');
	const result = await client.architectureIconAssets(ids, { signal });
	if (!compactResponse(detail)) return result;
	signal.throwIfAborted();
	return { ...result, icons: retainedImages(result.icons) };
});
register('create_graph_icon', 'Prepare a node icon from SVG/PNG/JPEG, fitted to a 256px longest side. Compact mode returns asset_id/mime_type/alt for GraphNode.icon; detail=full returns image bytes. External resources and active SVG reject. No document or filesystem mutation.', { base64: assetInput.base64, mime_type: assetInput.mime_type, alt: z.string().max(500).optional(), detail: detailSchema }, true, async ({ detail, ...input }, signal) => {
	const result = await client.createGraphIcon(input, { signal });
	if (!compactResponse(detail)) return result;
	signal.throwIfAborted();
	return retainedImages([result])[0];
});
let lucideLibrary;
async function lucide() {
	lucideLibrary ??= Promise.all([import('lucide-react'), import('react'), import('react-dom/server'), readFile(new URL('../apps/studio/src/lucide-categories.json', import.meta.url), 'utf8')])
		.then(([icons, react, markup, metadata]) => ({ icons: icons.icons, exports: icons, createElement: react.createElement, render: markup.renderToStaticMarkup, metadata: JSON.parse(metadata) }))
		.catch(() => { lucideLibrary = undefined; throw new Error('The installed Lucide icon library is unavailable; install the project dependencies (lucide-react, react, react-dom) on the MCP host'); });
	return lucideLibrary;
}
const lucideName = z.string().regex(/^[A-Z][A-Za-z0-9]{0,63}$/);
register('lucide_icons', 'Search the locally installed Lucide icon library (ISC license) by canonical name, name words, tag, category or concept (security, cost, approval; English or Japanese). Kebab-case, snake_case and PascalCase normalize alike; complete names rank first and word-prefix matches do not match inside unrelated words. Returns canonical PascalCase names: icon fields of parts and graphs take one as {"name":"ShieldCheck"}, and so does lucide_icon_assets. Use one icon per concept, the same through the deck, and none where the label is a number or a date. Compact pages default to 20 entries. No downloads, model calls or document changes.', { ...catalogPage, category: z.string().regex(/^[a-z0-9-]{1,64}$/).optional() }, true, async ({ query, category, offset, limit }) => {
	const { icons, metadata } = await lucide();
	const entries = Object.entries(metadata.icons).filter(([name, entry]) => Object.hasOwn(icons, name) && (!category || entry.categories.includes(category)));
	const matching = searchLucideIcons(entries, query);
	const start = offset ?? 0, count = limit ?? 20;
	return { library: 'lucide-react', version: metadata.version, license: 'ISC', total: matching.length, icons: matching.slice(start, start + count).map(([name, entry]) => ({ name, categories: entry.categories, tags: entry.tags.slice(0, 8) })), next_offset: start + count < matching.length ? start + count : null, ...(!category && !(query ?? '').trim() && start === 0 ? { categories: Object.keys(metadata.categories) } : {}) };
});
register('lucide_icon_assets', 'Render 1-32 installed Lucide icons as transparent PNG icon assets (256px longest side), for handles to reuse or a field that takes a picture; icon fields of parts and graphs also take an icon by name without this tool. Each result has icon:{asset_id,mime_type,alt}; pass that object unchanged to part or graph icon fields. color is six-digit RGB (default 0F6CBD); stroke_width 1-3 (default 1.8). Identical renders reuse one handle; close unused assets after insertion because the registry holds 32. No downloads or document changes.', { icons: z.array(z.object({ name: lucideName, color: z.string().regex(/^[0-9a-fA-F]{6}$/).optional(), stroke_width: z.number().min(1).max(3).optional(), alt: z.string().max(500).optional() }).strict()).min(1).max(32) }, true, async ({ icons: requested }, signal) => {
	const { icons, exports, createElement, render } = await lucide();
	const prepared = [];
	for (const icon of requested) {
		const resolved = resolveLucideIcon(exports, icon.name, icons);
		if (!resolved) throw new Error(`Unknown Lucide icon ${icon.name}; search with lucide_icons`);
		const color = (icon.color ?? '0F6CBD').toUpperCase();
		const svg = iconSvg({ createElement, render }, resolved.component, color, icon.stroke_width);
		prepared.push({ ...(await client.createGraphIcon({ ...svg, alt: icon.alt ?? iconLabel(resolved.name) }, { signal })), id: resolved.name, color });
		signal.throwIfAborted();
	}
	const retained = retainedImages(prepared.map(({ color: _color, ...image }) => image));
	return { library: 'lucide-react', license: 'ISC', icons: retained.map(({ id, asset_id, mime_type, alt }, index) => ({ name: id, color: prepared[index].color, icon: { asset_id, mime_type, alt } })), usage: assets.usage() };
});
register('create_graph', 'Render a typed graph without inserting it. Default returns the native Element; include_diagnostics=true returns {element,diagnostics}, at most 64 findings and 32 KiB diagnostics. Status is complete/partial/unavailable, not visual approval. Node label_fit=shrink prefers one line down to 12px and preserves hard newlines; default wrap keeps font_size while the wrapped label fits the node and reports GRAPH_NODE_LABEL_SHRUNK (warning, both sizes) where it does not. Node detail_fit=shrink may reduce the detail down to 12px to avoid a short last line and reports GRAPH_NODE_DETAIL_SHRUNK; default wrap keeps detail_font_size. Group header_color accepts RGB/theme, default @dk1. Prefer apply_operations with add_graph and explicit layout for regenerable metadata. create_graph plus add_elements is an explicit unmanaged choice, never a timeout fallback. Canvas: 1152x512; y starts at 88 unless show_title=false. Core checks bounds and detail font size. No HTML, executable content or draw.io XML.', { id: z.string().min(1).max(40), spec: graphSpec, theme: themeSchema.optional(), include_diagnostics: z.boolean().optional() }, true, async (input, signal) => client.createGraph(input, { signal }));
register('transform_graph', 'Apply bounded graph operations to a candidate specification. Nodes, edges, group movement, alignment, grid layout and arrange, which places the whole graph anew along its edges and keeps the sizes, words and colors of its nodes, are computed and validated in Rust. No document mutation.', { spec: graphSpec, operations: graphOperations }, true, async (input, signal) => iconNames.keepNames(input, ({ spec, operations }) => client.transformGraph(spec, operations, { signal })));
register('layout_graph', 'Arrange a diagram from its nodes and edges, without coordinates. The flow follows the arrows to the right or down, whichever leaves the larger text; groups frame the nodes that name them. Node and text sizes that are left out are chosen, given ones stay. Give columns (1-8) only for a plain grid in input order, with nodes of 176x80 by default. Returns canonical GraphSpec for managed add_graph through apply_operations. In a slide, use the graph block of compose_slide instead: it arranges the diagram for the frame of its slot. Canvas is 1152x512, y>=88 unless show_title=false. Fails if the nodes do not fit. 1-48 nodes, 64 edges, 16 groups. No document mutation, network or Undo changes.', { input: graphLayoutInput }, true, async ({ input }, signal) => iconNames.keepNames(input, named => client.layoutGraph(named, { signal })));
register('get_graph', 'Read one managed graph specification and stale status without returning unrelated document source data.', { deck_id: handle, slide_id: z.string().min(1).max(80), id: z.string().min(1).max(40) }, true, async ({ deck_id, slide_id, id }) => {
	const state = getDeck(deck_id); const part = state.view.parts?.find((entry) => entry.slide_id === slide_id && entry.element_id === id && entry.spec.data.kind === 'diagram');
	if (!part) throw new Error('Managed graph not found');
	return { deck_id, revision: state.revision, hash: state.hash, slide_id, element_id: id, spec: part.spec.data.graph, stale: part.stale };
});
// The answer of every tool that edits a deck: the revision it left, the fields of the tool, and what the core said about the edit.
function editAnswer(deck_id, state, fields = {}) {
	const { graphDiagnostics, renderWarnings, removedElements, droppedReview } = state;
	const said = Object.entries({ graphDiagnostics, renderWarnings, removedElements, droppedReview }).filter(([, snapshot]) => snapshot !== null);
	return { deck_id, revision: state.revision, hash: state.hash, ...fields, ...Object.fromEntries(said) };
}
// The top-level elements of the slides that a call has composed, whose IDs the core gives.
function composedSlides(state, operations) {
	const composed = operations.filter(({ op }) => op === 'compose_slide').map(({ slide_id }) => ({ slide_id, element_ids: state.view.deck.slides.find(({ id }) => id === slide_id).elements.map(({ id }) => id) }));
	return composed.length ? { composed } : {};
}
// What the core filled in for the charts of a call, so that the answer shows the values the document now holds: the size and color of the
// text, the highlighted categories and the color of each series.
function chartMetadata(state, operations) {
	const named = [];
	const collect = (slide, elements) => { for (const element of elements) { if (element.type === 'chart') named.push([slide, element.id]); else if (element.type === 'group') collect(slide, element.children); } };
	for (const operation of operations) { if (operation.op === 'add_elements') collect(operation.slide_id, operation.elements); else if (operation.op === 'update_chart') named.push([operation.slide_id, operation.id]); }
	const find = (elements, id) => { for (const element of elements) { const found = element.id === id ? element : element.type === 'group' ? find(element.children, id) : undefined; if (found) return found; } };
	const charts = [];
	for (const [slide_id, id] of new Map(named.map(pair => [pair.join('\n'), pair])).values()) {
		if (charts.length === 64) break;
		const chart = find(state.view.deck.slides.find(slide => slide.id === slide_id)?.elements ?? [], id);
		if (chart?.type !== 'chart') continue;
		const { label_colors, ...style } = chart.options?.style ?? {};
		charts.push({ slide_id, id, colors: chart.series.map(series => series.color), ...(Object.keys(style).length ? { style } : {}) });
	}
	return charts.length ? { charts } : {};
}
const graphDiagnosticDescription = ' Returns optional revision/hash-bound graphDiagnostics from the accepted operation, including no-ops: complete/partial/unavailable, at most 64 findings and 32 KiB. Diagnostic failure does not undo a successful commit; no extra render request. Diagnostics are not persisted. Label warnings are nonblocking unless on_overlap=error.';
register('apply_graph', 'Update a managed architecture graph in one undoable revision. Preserves root placement and rejects stale metadata rather than overwriting external/manual changes.' + iconNameDescription + graphDiagnosticDescription, { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER), slide_id: z.string().min(1).max(80), id: z.string().min(1).max(40), operations: graphOperations }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); await state.applyGraph(slide_id, input, { signal, expectedRevision: expected_revision });
	return editAnswer(deck_id, state, { element_id: input.id });
});
register('object_catalog', 'List native preset shapes with the names and standard values of their adjustments, supported chart types and table limits. Insertion examples contain clearly named synthetic chart values.', {}, true, async (_input, signal) => client.objectCatalog({ signal }));
register('component_styles', 'Resolve a shared document component profile for recipe, pattern and manual authoring. Returns role frames, fonts, horizontal/vertical alignment, padding and color roles without mutation. Use before adding content; technical_briefing is optional, meant for dense technical decks (pages of few words look empty in it) and does not modify imported templates. Not Office or visual-quality certification.', { deck_id: handle, profile: componentProfile }, true, async ({ deck_id, profile }, signal) => client.componentStyles(getDeck(deck_id).view.deck, profile, { signal }));
register('recipe_catalog', 'List ten whole-page recipe families: layers with roles, evidence readings, activity to outcome, definition-to-instance graphs, source-relative screenshot callouts, option comparison, milestone plan, process handoff, peer concepts and architecture overview. Returns use/avoid cases, required inputs and limits. Reuses native parts and layout patterns; no model calls, inferred relations, factual verification or visual-quality certification.', {}, true, async (_input, signal) => client.recipeCatalog({ signal }));
register('recommend_recipes', 'Compare at most three recipes using the supplied relationship, reader goal, source dimensions and exact-position need. Returns contextual reasons, avoid_when, decision_checks, missing inputs, rejected alternatives and next_steps. May return no_suitable_recipe; classification is supplied, not inferred or semantically verified. Record the reader question and selected/rejected reasons, then preview actual content before applying.', { intent: recipeIntent }, true, async ({ intent }, signal) => client.recommendRecipes(intent, { signal }));
register('preview_recipe', 'Render one whole-page recipe on a new empty slide without changing document, notes or Undo history. Source-reading accepts a registered PNG/JPEG asset_id and keeps its bytes, full aspect and alt text. Required source caption, takeaway and measurement conditions stay visible. Returns an actual MCP PNG image plus base_revision/base_hash/candidate_hash for apply_recipe. Existing content, notes and native source slides reject. No files, network or candidate storage; not semantic truth, rights or Office visual parity verification.', { ...recipeSelection, max_dimension: z.number().int().min(160).max(1600).optional(), include_images: z.boolean().optional() }, true, async ({ deck_id, slide_id, id, input, variant, max_dimension, include_images }, signal) => {
	const result = await getDeck(deck_id).previewRecipe(slide_id, { id, input, variant }, { maxDimension: max_dimension, signal });
	const rendered = previewResult(result.preview, include_images);
	return { [imageResult]: true, metadata: { deck_id, ...result, preview: rendered.metadata }, images: rendered.images };
});
register('apply_recipe', 'Apply the exact previewed recipe to the same new empty slide using the returned base_revision as expected_revision, base_hash as expected_hash, and candidate_hash. Recomputes the candidate and rejects changed input or document before commit. Preserves source image bytes, captions, takeaway, notes and conditions; one Undo. No file writes, model calls or factual/Office certification. Do not replay a successful apply on populated content.', { ...recipeSelection, expected_revision: mutationInput.expected_revision, expected_hash: expectedHash, candidate_hash: contentHash }, false, async ({ deck_id, slide_id, id, input, variant, expected_revision, expected_hash, candidate_hash }, signal) => {
	const state = getDeck(deck_id);
	await state.applyRecipe(slide_id, { id, input, variant }, { expectedRevision: expected_revision, expectedHash: expected_hash, candidateHash: candidate_hash, signal });
	return editAnswer(deck_id, state, { slide_id, variant, can_undo: state.canUndo });
});
// The data of one kind of part as the server checks it.
const partDataSchemas = new Map();
function partDataSchema(kind) {
	if (!partDataSchemas.has(kind)) {
		const { $schema: _schema, ...schema } = publishedSchema(jsonSchema(partData.options.find(variant => variant.shape.kind.value === kind)), { complete: true });
		partDataSchemas.set(kind, schema);
	}
	return partDataSchemas.get(kind);
}
register('part_catalog', 'Search 145 original presets including five typed interactive prototypes. Compact default (detail="summary" in all profiles) returns 12 concise entries, next_offset, recommended/use_when/avoid_when; preset_id returns one synthetic example and data_schema, the fields of its data with their limits. detail=full without filters returns all examples and the schema (GraphIcon also lists the icon by name and the asset_id handle this server accepts). Prefer flow/open-steps or vertical-flow/rail for ordered explanations, flow/roadmap for categorical phases, list-horizontal/icon-columns for icon-led peers, fact-columns for supplied headline facts with qualifiers, and image-columns for fully contained evidence pictures. Dates: gantt-chart/schedule, flow/milestones. Decisions: matrix/checks, matrix/quadrant, matrix/swot, contrast/pros-cons. Also list/checklist, layer/stack, tree/org-chart, list/code. For relationships, boundaries or handoffs between named things (system architecture, concept maps, who passes what to whom) use diagram/custom (search it here; add_part data.kind "diagram", or add_graph), flow/swimlane or correlation/c4-container rather than a list, and flow/sequence (a sequence diagram) for messages between participants in order; a request for more icons or a visual style does not replace one, and an explicit no-diagram request does. Use cards only when enclosing items serves the content. Existing technical briefing and 14 specialized business-analysis presets remain available. No model calls, downloads or mutation.' + querySearchDescription, { ...catalogPage, preset_id: z.string().min(1).max(100).optional() }, true, async ({ query, preset_id, offset, limit, detail }, signal) => {
	const catalog = withExampleIcons(await client.partCatalog({ signal }));
	const hasFilters = Boolean((query ?? '').trim()) || preset_id !== undefined || offset !== undefined || limit !== undefined;
	if (!compactResponse(detail) && !hasFilters) return withAssetHandleSchema(catalog);
	// Parts a preset does not cover, such as the managed diagram/custom graph, are found by the same search terms or preset_id; they come first and are not part of the paged listing.
	const searched = Boolean((query ?? '').trim()) || preset_id !== undefined;
	const candidates = [...(searched ? catalog.related ?? [] : []), ...catalog.presets].filter(preset => !preset_id || preset.id === preset_id);
	const { matching, diagnostics } = filterByQueryTerms(candidates, query, preset => [preset.id, preset.name, preset.category, preset.category_name, preset.use_when, preset.avoid_when, ...(preset.keywords ?? [])].join(' '));
	const start = offset ?? 0, count = limit ?? 12;
	const presets = matching.slice(start, start + count).map(({ example, ...preset }) => ({ ...preset, ...(!compactResponse(detail) || preset_id ? { example } : {}), ...(preset_id ? { data_schema: partDataSchema(example.data.kind) } : {}) }));
	return { version: catalog.version, style: catalog.style, default_bounds: catalog.default_bounds, total: matching.length, presets, next_offset: start + count < matching.length ? start + count : null, ...diagnostics };
});
{
	const resolution = { deck_id: handle.optional(), canvas: z.object({ width: z.number().int().min(320).max(4096), height: z.number().int().min(320).max(4096) }).strict().optional(), body: frameSchema.extend({ x: padding, y: padding }).optional(),
		mirror: z.boolean().optional(), message_band: z.boolean().optional().describe('Add a 72px takeaway band below the pattern'), lead: z.boolean().optional().describe('Add a 56px lead-message slot directly under the title'), reference_band: z.boolean().optional().describe('End the default body at the reserved reference band'),
		count: z.number().int().min(1).max(12).optional().describe('Item count for patterns with a count range'), body_size: z.number().min(12).max(40).optional() };
	const partInput = { part_preset: z.string().min(1).max(100).optional().describe('part_catalog preset placed in the slot; ranks patterns by distortion-free area or adds per-slot part_fit'), part_title: z.boolean().optional().describe('The part keeps its title band (charts require it)') };
	register('layout_patterns', 'Search 61 original slide-body layout patterns by information relationship (contrast, image-explanation, overview, peers, sequence, metric, options, screenshot and more), or pass pattern_id to resolve integer slot frames for the actual canvas (deck_id or canvas; 16:9 and 4:3 tokens). Resolution returns accepted content, approximate CJK capacity, fits, issues and fallback. With part_preset, search ranks patterns by how much of the body the part fills without distortion, and resolution adds part_fit {distortion, fit, area_used} to part slots; set PartSpec.layout.fit to stretch or contain when advised, but omit it for native frame-size rendering. Use frames unchanged as PartSpec.layout or element frames; follow the fallback when fits is false. Patterns allocate body regions only; they are deterministic guidance, not a visual-quality certification. No mutation.' + querySearchDescription, { ...catalogPage, relationship: z.string().regex(/^[a-z][a-z-]{0,31}$/).optional(), pattern_id: z.string().min(1).max(64).optional(), ...resolution, ...partInput }, true, async ({ query, relationship, pattern_id, offset, limit, detail, deck_id, canvas, body, part_preset, part_title, ...options }, signal) => {
		if (!layoutPatterns.enabled) throw new Error(layoutPatternsOff);
		if (pattern_id === undefined) {
			if (deck_id !== undefined || body !== undefined || Object.values(options).some(value => value !== undefined) || (canvas !== undefined && part_preset === undefined)) throw new Error('Resolution options require pattern_id');
			const catalog = await client.layoutPatterns({ signal });
			const patternHaystack = pattern => [pattern.id, pattern.name, pattern.ratio, pattern.use_when, pattern.avoid_when, ...pattern.relationships].join(' ');
			const candidates = catalog.patterns.filter(pattern => !relationship || pattern.relationships.includes(relationship));
			const start = offset ?? 0, count = limit ?? 12, full = !compactResponse(detail);
			if (part_preset !== undefined) {
				const ranking = await client.rankLayoutPatterns({ part: part_preset, ...(canvas ? { canvas } : {}), ...(part_title ? { part_title } : {}) }, { signal });
				const byId = new Map(candidates.map(pattern => [pattern.id, pattern]));
				const rankedCandidates = ranking.patterns.filter(entry => byId.has(entry.pattern_id));
				const { matching: ranked, diagnostics } = filterByQueryTerms(
					rankedCandidates,
					query,
					entry => patternHaystack(byId.get(entry.pattern_id)),
					entry => {
						const pattern = byId.get(entry.pattern_id);
						return { id: pattern.id, name: pattern.name };
					},
				);
				return { version: catalog.version, part: ranking.part, total: ranked.length, patterns: ranked.slice(start, start + count), next_offset: start + count < ranked.length ? start + count : null, guidance: catalog.guidance, ...diagnostics };
			}
			const { matching, diagnostics } = filterByQueryTerms(candidates, query, patternHaystack);
			if (part_title !== undefined) throw new Error('part_title requires part_preset');
			const patterns = matching.slice(start, start + count).map(pattern => full ? pattern : { id: pattern.id, name: pattern.name, ratio: pattern.ratio, relationships: pattern.relationships, use_when: pattern.use_when, avoid_when: pattern.avoid_when });
			return { version: catalog.version, total: matching.length, patterns, next_offset: start + count < matching.length ? start + count : null, guidance: catalog.guidance, ...(full ? { tokens: catalog.tokens } : {}), ...diagnostics };
		}
		if ([query, relationship, offset, limit].some(value => value !== undefined)) throw new Error('pattern_id resolution does not accept search filters');
		if (deck_id !== undefined && canvas !== undefined) throw new Error('Supply deck_id or canvas, not both');
		const deck = deck_id === undefined ? undefined : getDeck(deck_id).view.deck;
		const selected = Object.fromEntries(Object.entries({ ...options, part: part_preset, part_title }).filter(([, value]) => value !== undefined));
		return client.resolveLayoutPattern({ pattern_id, ...(deck ? { canvas: { width: deck.width, height: deck.height }, ...(deck.design ? { design: deck.design } : {}) } : canvas ? { canvas } : {}), ...(body ? { body } : {}), options: selected }, { signal });
	});
}
register('set_layout_patterns', 'Turn the layout_patterns guide on or off for this server process, or read its state with mode=status. Use it when the user asks in the prompt to use, skip or stop layout patterns (for example free placement or an existing template). The startup --layout-patterns flag only sets the initial state; this choice lasts until the server restarts and is not saved. Turning it on publishes layout_patterns and returns the instruction to follow; turning it off hides it. No document, file or history changes.', { mode: z.enum(['on', 'off', 'status']) }, true, async ({ mode }) => {
	const changed = mode !== 'status' && layoutPatterns.enabled !== (mode === 'on');
	if (mode !== 'status') {
		layoutPatterns.enabled = mode === 'on';
		layoutPatterns.source = 'prompt';
		if (changed && server.isConnected()) await server.server.sendToolListChanged();
	}
	return { layout_patterns: layoutPatterns.enabled ? 'on' : 'off', changed, startup: layoutPatternsAtStartup ? 'on' : 'off', source: layoutPatterns.source, persistent: false,
		instruction: layoutPatterns.enabled ? layoutPatternInstruction.trim() : 'Do not use layout_patterns; place body content freely or follow the existing template. Call set_layout_patterns with mode on to use patterns again.' };
});
// Not read-only: turning the mode off lifts the requirement that a plan the user chose exists, so a client that runs read-only tools without
// asking does not run this one unasked. set_layout_patterns only publishes a guide and stays read-only.
register('set_proposal_mode', 'Turn proposal mode on or off for this server process, or read its state with mode=status. Use it when the user asks to decide a new deck together before it is built (which slides, which diagrams, what information), or asks to stop doing so. While it is on, the tools that start a new deck (create_presentation, create_guided_presentation, compile_report, generate_report, compile_data_report, import_template) require the plan_id of a plan the user chose through propose_presentation and accept_proposal; opening and editing existing decks is unchanged. The server checks that such a plan exists, not that the deck follows it: only validate_guided_presentation and create_guided_presentation compare an input with the plan (plan_alignment), and a difference does not stop them. The startup --proposal-mode flag only sets the initial state; this choice lasts until the server restarts and is not saved. Turning it on publishes propose_presentation and accept_proposal and returns the instruction to follow. No document, file or history changes.', { mode: z.enum(['on', 'off', 'status']) }, false, async ({ mode }) => {
	const changed = mode !== 'status' && proposalMode.enabled !== (mode === 'on');
	if (mode !== 'status') {
		proposalMode.enabled = mode === 'on';
		proposalMode.source = 'prompt';
		if (changed && server.isConnected()) await server.server.sendToolListChanged();
	}
	return { proposal_mode: proposalMode.enabled ? 'on' : 'off', changed, startup: proposalModeAtStartup ? 'on' : 'off', source: proposalMode.source, persistent: false,
		instruction: proposalMode.enabled ? proposalModeInstruction.trim() : 'Proposal mode is off: a new deck can be created directly. propose_presentation and accept_proposal stay available when the user wants a proposal first. Call set_proposal_mode with mode on to require one.' };
});
register('proposal_guide', 'Read the vocabulary of a proposal brief: the five goals with the outlines each offers, the delivery forms, the twenty relations with the visuals each leads to, the exclusions and the limits, in Japanese and English, with the workflow. Read it before writing a first brief. Fixed tables, no model call; nothing is verified.', {}, true, async (_input, signal) => {
	// The schemas of the core's own input are left out: the tools of this server publish theirs, and accept_proposal names a stored proposal instead.
	const { brief_schema: _brief, selection_schema: _selection, ...guide } = await client.proposalGuide({ signal });
	return { ...guide, proposal_mode: proposalMode.enabled ? 'on' : 'off' };
});
register('propose_presentation', 'Propose how to build a NEW deck before anything is created: alternative outlines, for every slide a primary visual with alternatives and the candidates held back, the information each slide needs, and the questions that remain. Write the brief from the user\'s instruction: record the instruction verbatim and state only what the instruction or the user\'s material says; leave a field out when you do not know it, and the proposal asks. Show the user the outlines (the recommended one, why, and how the others differ), the visuals and the information to supply, and ask the questions marked for the user; answer those marked for the author yourself when the instruction tells. To change the content or the order, change the brief and call again. A primary visual with split does not hold the items of its point on one slide: divide the point in the brief, reduce its items, or let the user choose "text" or a visual that holds them, because accept_proposal refuses the point undivided. The outlines differ in where they place the points; points lists each point once and suggested lists each added slide once. Returns proposal_id for accept_proposal. Fixed rules over the brief: no model call, the instruction text is not interpreted, the relations are your classification, and no fact, number or source is verified or invented. No document or file changes.', { brief: proposalBrief }, true, async ({ brief }, signal) => {
	const proposal = await client.proposePresentation(brief, { signal });
	const proposal_id = `pr-${proposal.brief_hash.slice(0, 16)}`;
	rememberProposal(proposals, proposal_id, { brief });
	return { proposal_id, ...proposal };
});
// Not read-only: it records the user's choice as the plan that the tools starting a new deck accept while proposal mode is on.
register('accept_proposal', 'Record the user\'s choice on a proposal as the plan to build from: the outline they chose, the slides whose visual they changed and the slides they removed. Call it only after the user chose or approved; set confirmed_by_user to true then. The server cannot verify who confirmed. A visual that the brief rules out for its slide is refused with the reason and what to change: measured values or an approved image that are not at hand, an exclusion, a pie in a decision deck, or a number of items the visual does not hold. So is a point whose primary visual has split and that the choice leaves on one slide. A preset that the rules do not give for the slide is planned as the user\'s choice, with an open item to confirm that it fits. Returns plan_id with the planned slides (keep their IDs), a synthetic input example per part preset that shows the shape only, the items that stay open and the build steps. Pass plan_id to the tool that creates the deck, and to validate_guided_presentation to compare an input with the plan. The same proposal and choice return the same plan_id. No document or file changes.', {
	proposal_id: proposalReference,
	outline_id: z.string().min(1).max(40).describe('The id of the outline the user chose, from outlines[].id of the proposal.'),
	visuals: z.record(slideId, z.string().min(1).max(80)).describe('Only the slides whose visual differs from the primary candidate: outline slide ID (s1, s2, ...) to a part preset ID from part_catalog, or "text" for a text-led page. A slide whose point has no relation needs an entry, and so does a slide whose primary visual has split.').optional(),
	omit: z.array(slideId).max(128).describe('Outline slide IDs the user removed. The decision tables of a decision deck cannot be removed.').optional(),
	confirmed_by_user: z.boolean().describe('True once the user chose or approved the outline and the visuals.'),
}, false, async ({ proposal_id, outline_id, visuals, omit, confirmed_by_user }, signal) => {
	const proposal = proposals.get(proposal_id);
	if (!proposal) throw new Error(`Unknown proposal_id: the server keeps the ${MAX_PROPOSALS} proposals made last, until it restarts. Call propose_presentation with the brief again; the same brief returns the same proposal_id.`);
	const selection = { outline_id, ...(visuals && Object.keys(visuals).length ? { visuals } : {}), ...(omit?.length ? { omit } : {}), confirmed_by_user };
	const plan = await client.acceptProposal(proposal.brief, selection, { signal });
	const plan_id = `pl-${plan.plan_hash.slice(0, 16)}`;
	rememberProposal(plans, plan_id, { brief: proposal.brief, selection, plan });
	return { plan_id, ...plan };
});
register('get_presentation_plan', 'Read again the plan that accept_proposal returned, for example when the conversation no longer holds it. The server keeps the 16 plans accepted last, until it restarts. No document or file changes.', { plan_id: planReference }, true, async ({ plan_id }) => ({ plan_id, ...storedPlan(plan_id).plan }));
// Review mode (experimental): the page of tools/review-server.mjs and the tools that hand its comments to the assistant.
if (review) {
	const commentId = z.string().regex(/^c[1-9][0-9]{0,5}$/);
	register('open_review', 'EXPERIMENTAL review mode: open the review page of a deck and return its URL. The page runs in this server process on 127.0.0.1 and shows every slide as rendered, with the frame of the element under the pointer; the user comments for you on an element, a point, a slide or the whole deck, presses Send to AI to hand you the comments, and Finish review once they want no more changes. A request can carry up to 3 part_catalog presets that the user picked from sample pictures, and the first request of a comment up to 3 images that the user attached (pasted, dropped, chosen, or read from a path written in the text). Give the user the whole URL: its #token part lets the page read the deck. The page follows your edits by itself. Comments stay in this process and, with --output-dir, in aislide-review/<deck_id>.json there; they never enter the presentation.', { deck_id: handle }, false, async ({ deck_id }) => ({
		...await review.open(deck_id),
		next_action: 'Give the user the url. When they ask you to apply the comments, call list_review_comments; when they will press Send to AI on the page, call wait_for_review, which also returns when they press Finish review. After editing, record each comment with update_review_comments.',
	}));
	// What a read leaves for the next one: the comments that did not fit in its response, or the rest of a sending elsewhere.
	const reviewRest = (result, sameRead) => {
		if (result.more) return ` ${result.more} more comment(s) did not fit in this response: read them with list_review_comments${sameRead ? ', the same status and slide_id,' : ''} and after: ${result.next_after}.`;
		return result.submission?.remaining ? ` The sending from the page also holds ${result.submission.remaining} open comment(s) elsewhere, on other slides or the whole deck: read them with list_review_comments without slide_id.` : '';
	};
	// Open requests that carry part presets or images: their text says what to do with them.
	const reviewParts = result => (result.comments?.some(comment => comment.status === 'open' && comment.thread.some(entry => entry.parts))
		? ' A request with parts names part_catalog presets: read each with part_catalog preset_id, then use it as the request says.' : '')
		+ (result.comments?.some(comment => comment.status === 'open' && comment.thread.some(entry => entry.attachments))
			? ' A request with attachments carries images that the user attached: follow one as a reference, or put it in the deck with register_review_attachments and the call that its place_with names, as the request says; see an image again with get_review_attachments.' : '');
	const attachmentId = z.string().regex(ATTACHMENT_ID);
	// The images of review requests go with the comments as image content, as many as the response has room for: a tool response that holds
	// images stays within 4 MiB, the text of the comments included. images names the attachment of each image in the order of the content;
	// those that did not fit are named in attachments_not_shown, for get_review_attachments. The result of a read names the images by a
	// symbol (REVIEW_ATTACHMENTS), which stays out of the response.
	// An image takes the room of its content, base64 in JSON, and of its entry in images, which the text holds escaped once more and
	// structuredContent holds again while the text is small enough for it: with a long name, the entry weighs as much as a small image. The
	// 64 KiB set aside hold attachments_not_shown and the sentence about it.
	const reviewImages = (result, deck_id, ids) => {
		const metadata = Object.fromEntries(Object.entries(result));
		if (!ids?.length) return metadata;
		const shown = [];
		const notShown = [];
		let room = 4 * 1048576 - Buffer.byteLength(JSON.stringify(toolResponse(metadata))) - 64 * 1024;
		let text = Buffer.byteLength(JSON.stringify(metadata));
		for (const image of review.attachmentImages(deck_id, ids)) {
			const { bytes, ...entry } = image;
			const plain = Buffer.byteLength(JSON.stringify(entry)) + 1;
			const content = Buffer.byteLength(JSON.stringify({ type: 'image', data: '', mimeType: image.mime_type })) + Math.ceil(bytes.length / 3) * 4 + 1;
			const structured = toolProfile === 'full' && text + plain <= STRUCTURED_CONTENT_BYTES ? plain : 0;
			const size = content + Buffer.byteLength(JSON.stringify(JSON.stringify(entry))) - 1 + structured;
			if (size > room) { notShown.push(image.attachment_id); continue; }
			room -= size;
			text += plain;
			shown.push(image);
		}
		return {
			[imageResult]: true,
			metadata: {
				...metadata,
				...(shown.length ? { images: shown.map(({ bytes: _bytes, ...image }) => image) } : {}),
				...(notShown.length ? { attachments_not_shown: notShown, next_action: `${metadata.next_action ?? ''} ${notShown.length} image(s) did not fit in this response: see them with get_review_attachments.`.trim() } : {}),
			},
			images: shown.map(image => ({ type: 'image', data: image.bytes.toString('base64'), mimeType: image.mime_type })),
		};
	};
	// The user pressed Finish review on the page. Requests that they resolved before they reached the assistant are theirs to confirm.
	const reviewFinished = finished => 'The user pressed Finish review on the page: they want no more changes. Do not wait for the page again; tell the user what the review changed, and ask whether they want the file (finalize_presentation).'
		+ (finished.unsent_resolved?.length ? ` The user resolved ${finished.unsent_resolved.length} comment(s) before their last request reached you (finished.unsent_resolved): read them with list_review_comments({status:'resolved'}) and ask the user whether they still want those changes; do not apply them unasked.` : '');
	register('list_review_comments', 'Read the comments that the user left on the review page (open_review): open ones by default. Each names its slide (ID, current index, title), its target (an element with ID, layer, path, type, text and current frame, a point in canvas pixels, the slide, or the deck: a comment on the whole deck names no slide), its version and its thread with the user\'s requests and your earlier notes. A request\'s parts are part_catalog presets that the user attached; its text says how to use them. The attachments of a first request are images that the user attached, as a reference or as material: a read that marks a comment seen shows the images of its first request, after its text, until you answer the comment, and images names each; get_review_attachments shows them again, and register_review_attachments makes them assets. An element of the layer layout:<id> or master:<id> belongs to the layout or the master and shows on every slide that uses it. A comment is the user\'s request, not a verified fact. Reading open comments marks them seen and takes a pending Send to AI; a read takes only the comments it returns. finished:{at,revision} says that the user pressed Finish review: they want no more changes. Apply the comments with the usual editing tools, then call update_review_comments with the versions you read.', {
		deck_id: handle,
		status: z.enum(['open', 'addressed', 'needs_user', 'resolved', 'all']).optional().describe('Which comments to read; default open.'),
		slide_id: z.string().min(1).max(80).optional().describe('Only the comments of this slide.'),
		after: z.number().int().min(0).optional().describe('Only the comments numbered above this: give next_after to read the rest of a response that did not hold them all.'),
	}, true, async ({ deck_id, status = 'open', slide_id, after }) => {
		const result = review.list(deck_id, { status, slide_id, after });
		return reviewImages({ ...result, next_action: (result.comments.some(comment => comment.status === 'open')
			? 'Apply the open comments to the deck, look at the slides with preview_presentation, then call update_review_comments with the version of each comment: addressed with what you changed, or needs_user with your question or the reason it was not done.' + reviewParts(result)
			: result.finished ? reviewFinished(result.finished)
				: 'No open comments here. Ask the user to comment on the review page, or wait for Send to AI with wait_for_review.') + reviewRest(result, true) }, deck_id, result[REVIEW_ATTACHMENTS]);
	});
	register('update_review_comments', 'Record what you did about review comments; the review page shows it to the user, who resolves the comment or reopens it with a reply. addressed: you changed the deck, and the note says what changed. needs_user: the note holds your question, or the reason you did not change it. When the user asks for part candidates, give needs_user with suggestions: 1-3 part_catalog presets, each with why it fits; the page shows their samples, and the user attaches those they choose to a reply. Give the version of each comment as you read it: when the user has edited the comment or replied since, the call is refused, and you read it again. A resolved comment is the user\'s to reopen. All updates apply or none.', {
		deck_id: handle,
		updates: z.array(z.object({
			comment_id: commentId,
			version: z.number().int().min(1).describe('The version of the comment that you read; it grows when the user edits the comment or replies.'),
			status: z.enum(['addressed', 'needs_user']),
			note: z.string().min(1).max(REVIEW_LIMITS.text * 2).describe(`What changed, or your question; at most ${REVIEW_LIMITS.text} characters, shown to the user.`),
			suggestions: z.array(z.object({
				preset_id: z.string().min(1).max(81),
				reason: z.string().min(1).max(REVIEW_LIMITS.reason * 2).describe(`At most ${REVIEW_LIMITS.reason} characters, shown to the user.`),
			}).strict()).min(1).max(REVIEW_LIMITS.parts).optional(),
		}).strict()).min(1).max(50),
	}, false, async ({ deck_id, updates }, signal) => review.update(deck_id, updates, { signal }));
	register('wait_for_review', `Wait until the user presses Send to AI on the review page, then return the open comments as list_review_comments does; or until they press Finish review, which returns finished:{at,revision} without comments: they want no more changes. finished.unsent_resolved, when present, names comments that the user resolved before their last request reached you. Returns at once when a sending is waiting or the review is finished. After timeout_seconds (default 300, at most ${REVIEW_LIMITS.wait_seconds}) it returns submitted:false, which is not an error: ask the user, or wait again. Progress notifications are sent while it waits; the deck stays free for edits.`, {
		deck_id: handle,
		timeout_seconds: z.number().int().min(1).max(REVIEW_LIMITS.wait_seconds).optional(),
	}, true, async ({ deck_id, timeout_seconds = 300 }, signal) => {
		const result = await review.wait(deck_id, { timeoutMs: timeout_seconds * 1000, signal });
		return reviewImages({ ...result, next_action: result.submitted
			? `Apply the open comments to the deck, look at the slides with preview_presentation, then call update_review_comments for each, with the version you read.${reviewParts(result)}${reviewRest(result, false)}`
			: result.finished ? reviewFinished(result.finished)
				: 'Nothing was sent from the review page. Ask the user whether they are still commenting, or call wait_for_review again. Once they want no more changes, they press Finish review on the page.' }, deck_id, result[REVIEW_ATTACHMENTS]);
	});
	register('get_review_attachments', 'See images that the user attached to review requests (attachments in list_review_comments): one that a read did not show, or one to look at again. An SVG image shows as its PNG preview. As many as fit in the response are returned, after the text, and images names each; the rest are named in attachments_not_shown. An image is the user\'s material or reference, not a verified fact.', {
		deck_id: handle,
		attachment_ids: z.array(attachmentId).min(1).max(9),
	}, true, async ({ deck_id, attachment_ids }) => {
		const ids = [...new Set(attachment_ids)];
		return reviewImages({ deck_id, next_action: 'Use each image as its request says. To put one in the deck, call register_review_attachments, then what its place_with names, with the asset_id.' }, deck_id, ids);
	});
	register('register_review_attachments', 'Register images that the user attached to review requests as assets, to place in the deck when the request asks for that, with the call that place_with names: a PNG or JPEG image as uploaded, with core-validated width/height, for the operation add_picture of apply_operations, which takes PNG and JPEG only; an SVG image as SVG for the tool add_asset, which keeps it as a vector with a PNG fallback, or as its PNG preview for add_picture when the SVG holds content that the core does not keep (add_asset takes a bounded set of SVG elements). Returns an asset_id per image, never base64. Uses the asset registry of this process like register_asset (32 assets / 64 MiB); all or none are registered, and equal content reuses its asset.', {
		deck_id: handle,
		attachment_ids: z.array(attachmentId).min(1).max(9),
	}, false, async ({ deck_id, attachment_ids }, signal) => {
		const sources = review.attachmentSources(deck_id, [...new Set(attachment_ids)]);
		const inputs = [];
		const placements = [];
		for (const source of sources) {
			// add_asset keeps an SVG image as a vector when the core takes its content, as create_asset checks it; an SVG image that the core
			// refuses, its content or its XML (CORE_REFUSAL), goes as the PNG preview that a read shows in its place, since add_picture takes PNG
			// and JPEG only. Any other failure stops the registration. The ID, the text and the size of the check are fixed, so that a refusal can
			// only be of the SVG image.
			if (source.mime_type === 'image/svg+xml') {
				const vector = await client.createAsset({ id: 'review-attachment', base64: source.bytes.toString('base64'), mime_type: source.mime_type, alt: 'Review attachment', size: 640 }, { signal })
					.then(() => true, error => { if (signal?.aborted || !CORE_REFUSAL.test(error?.message ?? '')) throw error; return false; });
				signal?.throwIfAborted();
				if (vector) {
					inputs.push({ bytes: source.bytes, format: 'svg', name: source.name });
					placements.push({ place_with: 'add_asset' });
					continue;
				}
			}
			const image = source.mime_type === 'image/svg+xml' ? source.preview : source;
			const format = image.mime_type === 'image/png' ? 'png' : 'jpeg';
			const info = await inspectAssetRaster({ base64: image.bytes.toString('base64'), mime_type: image.mime_type }, signal);
			signal?.throwIfAborted();
			if (!info || info.mime_type !== image.mime_type || ![info.width, info.height].every(value => Number.isInteger(value) && value > 0 && value <= 4096)) throw new Error(`Image ${source.attachment_id} is not a valid ${format.toUpperCase()} image`);
			inputs.push({ bytes: image.bytes, format, name: source.name, width: info.width, height: info.height });
			placements.push({ place_with: 'apply_operations: add_picture', ...(image === source ? {} : { source_mime_type: source.mime_type }) });
		}
		const retained = assets.retainMany(inputs);
		return { deck_id, assets: retained.map((asset, index) => ({ attachment_id: sources[index].attachment_id, comment_id: sources[index].comment_id, ...asset, ...placements[index] })), usage: assets.usage(),
			next_action: 'Place each image where its request asks, with the call that its place_with names and its asset_id: the operation add_picture with fit contain or cover, or the tool add_asset, then the operation set_frame to size and move it. Then record the comment with update_review_comments.' };
	});
}
register('best_practice_profiles', 'List four evidence-led authoring profiles: consulting decisions, technical explanations, event talks and reports. English guides are retrieved separately; no file or model access.', {}, true, async (_input, signal) => client.bestPracticeProfiles({ signal }));
register('best_practice_guide', 'Retrieve the English five-stage workflow, profile-specific guidance and strict creation schema. The consulting catalog retains 48 patterns with honest native-template, composition-required or guidance-only status. Read this before planning; guidance does not verify truth.', { profile_id: authoringProfile }, true, async ({ profile_id }, signal) => withAssetHandleSchema(await client.bestPracticeGuide(profile_id, { signal })));
register('validate_guided_presentation', 'Dry-run a structured outline, clause-to-body evidence, numeric source declarations and native layout. ready means compilable, not semantically proven or Office-qualified. Returns unmet checks and human-review requirements; no deck handle or file is created. Every slide is compiled and measured as finished: each text that does not fit is listed in issues and diagnostics, so one call shows all of them. A text of a part carries the input slide ID and the part field path (JSON Pointer, e.g. r2 / /data/rows/0/from); a text of the slide itself carries field (section, headline, source, page), and the source line also the evidence_ids it lists. diagnostics codes: PART_TEXT_OVERFLOW and PART_MISSING_GLYPHS (the part alone, at its fixed size), LAYOUT_TEXT_OVERFLOW and LAYOUT_MISSING_GLYPHS (the finished slide, with measured_px and available_px), PART_INVALID (the part cannot be drawn; a diagram frame outside the canvas, a line rule or unpaired comparison panels name the node, group or field by path). warnings list what does not stop creation: SOURCE_LINE_SHORTENED (a source line that does not fit lists only the evidence IDs; give the evidence a short label), SMALL_TEXT (an edge label, edge badge or group heading below the body floor, with the font size to ask for) and, for a diagram/custom part, the graph findings GRAPH_LABEL_OVERLAP, GRAPH_LABEL_BORDER_OVERLAP, GRAPH_EDGE_LABEL_WRAPPED (an edge label broken into lines for want of a one-line position), GRAPH_NODE_LABEL_SHRINK_LIMIT, GRAPH_NODE_LABEL_SHRUNK and GRAPH_NODE_DETAIL_SHRUNK (node text drawn smaller than it asks for) and GRAPH_NODE_PADDING, with path at the edge label, node or font size. The one-line and three-line rules of part texts and the paired item counts of comparison panels are reported as PART_INVALID diagnostics here; create_guided_presentation rejects them. Choose the part of each slide by its relation: relationships, boundaries and handoffs use diagram/custom, flow/swimlane or correlation/c4-container rather than a list, and more icons do not replace them; an explicit no-diagram request wins. The response also returns expression, the part mix of the deck (slides per preset, longest runs, relationship diagrams), as information for review, not a quota. The response carries input_id for the input it checked, unless the input is larger than 8 MiB as JSON: such an input is not kept and is sent again. The server keeps the four inputs validated last until it restarts. Pass input_id to create_guided_presentation instead of sending the input again. To check a correction, pass input_id with replace_slides (whole slides, each replacing the slide with the same id) instead of the whole deck; add_slides, remove_slides, slide_order, put_evidence, remove_evidence and set change the rest. A deck too large for one call goes in parts: first the fields with some slides and their evidence, then add_slides with put_evidence on the input_id of the call before, and issues name what is still missing. With plan_id the response adds plan_alignment, a structural comparison with the plan from accept_proposal: a difference is a question for the user, not an error, and planned text-led pages, which guided creation cannot build, are listed in added_after_creation.', guidedValidationShape(guidedInput), true, async ({ input, input_id, plan_id, ...changes }, signal, { documentRules, byName }) => {
	const changed = guidedChangeNames.filter(name => changes[name] !== undefined);
	if (changed.length && input_id === undefined) throw new Error(`${changed.join(', ')} ${changed.length === 1 ? 'corrects' : 'correct'} a stored input: pass input_id with ${changed.length === 1 ? 'it' : 'them'}, or send the corrected input whole`);
	const plan = plan_id === undefined ? undefined : storedPlan(plan_id);
	let drawn = guidedInputArgument(input, input_id);
	let outline = input === undefined ? storedGuidedInput(input_id).outline : byName().input;
	if (changed.length) {
		// The changes go into the outline, so that a new brand color reaches the icons of the slides that this call does not name.
		outline = changedGuidedInput(outline, byName());
		({ input: drawn } = await iconNames.resolve('validate_guided_presentation', { input: outline }, signal));
	}
	const checked = guidedNotes(drawn, drawn !== outline);
	// The rules of a stored input are read from the input as it is checked now; those of an input sent whole came with the call.
	const rules = input === undefined ? documentRuleIssues(strictGuidedCall, { input: checked }) : documentRules;
	// The check of the input and its comparison with the plan do not depend on each other, so the core runs them side by side when it has
	// room for both. Without room the comparison waits for the check (see requestCore). When one of the two fails, the other is cancelled
	// and the call answers after both have left the core (see sendTogether).
	const [validation, plan_alignment] = await sendTogether(signal, both => [client.validateGuidedPresentation(checked, { signal: both }), plan ? client.proposalAlignment(plan.brief, plan.selection, checked, { signal: both }) : undefined]);
	const review = withRuleDiagnostics(validation, checked, rules);
	const stored = rememberGuidedInput(checked, outline);
	return { ...review, ...(stored ? { input_id: stored } : {}), ...(plan_alignment ? { plan_alignment } : {}) };
}, guidedValidationShape(lenientGuidedInput));
register('create_guided_presentation', 'Create a NEW evidence-led presentation after strict validation. Defaults: sentence headlines, 32 slides. input.authoring.headline_style="keyword" permits keyword headings; slide_limit explicitly raises the limit within 32..128. Evidence and numeric checks still apply. input.authoring.ledger_notes selects full (default, legacy notes), summary (speaker text first, readable summary; the default with icons by name, whose pictures full notes cannot hold), or none (speaker text only). Summary/none keep the complete creation record outside notes in document.guided_record and PPTX Custom XML; they do not redact evidence. Only consulting-decision multi-page decks require 3-6 issues, C02 summary and C03 close. Unknown numbers remain xx in qualitative content. Choose the part of each slide by its relation: relationships, boundaries and handoffs use diagram/custom, flow/swimlane or correlation/c4-container rather than a list, and more icons do not replace them; the expression field of the validation lists the part mix of the deck for review. No model call or file save; review actual rendering and export separately. Pass input_id from validate_guided_presentation instead of input to create exactly the validated input without sending it again. While proposal mode is on, plan_id is required; with plan_id the response adds plan_alignment.' + iconNameDescription, { input: guidedInput.optional(), input_id: guidedInputReference.describe('The input_id of a validate_guided_presentation response: creates that input without sending it again.').optional(), plan_id: planArgument }, false, async ({ input, input_id, plan_id }, signal, options) => {
	const plan = planFor(plan_id, 'create_guided_presentation');
	if ((input === undefined) === (input_id === undefined)) throw new Error('Pass exactly one of input and input_id');
	const supplied = guidedNotes(input ?? creatableGuidedInput(input_id), options.iconsByName);
	assertDeckCapacity();
	const id = randomUUID();
	// The creation and the comparison with the plan run, and end, like the two requests of a validation.
	const [result, plan_alignment] = await sendTogether(signal, both => [client.createGuidedPresentation(id, supplied, { ...options, signal: both }), plan ? client.proposalAlignment(plan.brief, plan.selection, supplied, { signal: both }) : undefined]);
	if (signal.aborted) throw new Error('Operation cancelled');
	storeHandle(decks, id, result.session);
	return { deck_id: id, revision: result.session.revision, slides: result.session.slideCount, profile_id: result.profile_id, validation: result.validation, model_inference: false, ...planReceipt(plan_id, plan), ...(plan_alignment ? { plan_alignment } : {}) };
});
register('create_part', 'Preview a part without inserting it. Choose a preset from part_catalog by information relationship and use_when/avoid_when, not item count alone; relationships, boundaries and handoffs use diagram/custom, flow/swimlane or correlation/c4-container, not a list. Prefer apply_operations with add_part and PartSpec.layout for regenerable metadata. create_part plus add_elements is an explicit unmanaged choice, never a timeout fallback. Core validates bounds, numeric meaning and references. Deterministic design, not AI generation.', { id: z.string().min(1).max(40), spec: partSpec, theme: themeSchema.optional(), look: z.object({ surface: z.enum(['tint', 'outline', 'open', 'header']), radius: z.number().min(0).max(64).optional() }).strict().optional().describe('How the boxes of the part look. Give card.surface and card.radius of design_tokens to match a deck; add_part does so by itself.') }, true, async (input, signal) => client.createPart(input, { signal }));
register('preview_interactive', 'Project a typed interactive part at a transient selection/filter/dimension/scale without changing any document or Undo history. Choose interactive/* presets from part_catalog. PPTX/PDF stores only the native editable initial_state view, not interactive HTML. No imported HTML, JavaScript, external URL, network or Office catalogue is executed.', { id: z.string().min(1).max(40), spec: partSpec, state: interactiveState.optional(), theme: themeSchema.optional() }, true, async (input, signal) => client.previewInteractive(input, { signal }));
register('compile_interactive', 'Compile every permitted interaction state with the shared core for the AISlide HTML content-add-in runtime. Returns bounded typed views, not arbitrary JavaScript or imported HTML. Does not fetch a URL or change a document.', { id: z.string().min(1).max(40), spec: partSpec, theme: themeSchema.optional() }, true, async (input, signal) => client.compileInteractive(input, { signal }));
register('powerpoint_addin_manifest', 'Create the AISlide-owned content add-in manifest for an explicitly supplied HTTPS runtime URL ending in /office.html. No installation, trust changes or network access. Not the Microsoft Copilot add-in.', { runtime_url: z.string().min(1).max(2048) }, true, async ({ runtime_url }, signal) => client.powerpointAddinManifest(runtime_url, { signal }));
register('detach_part', 'Remove only one managed part metadata record, including stale records, in one revision and Undo. Native figures, manual edits, sources, bindings and original PPTX are retained. The group becomes ordinary geometry and is no longer regenerated by update_part. Use this explicit recovery before duplicating stale parts; no raw patch path or cached-scene replacement.', { ...mutationInput, expected_hash: expectedHash.optional(), slide_id: slideId, id: z.string().min(1).max(40) }, false, async ({ deck_id, expected_revision, expected_hash, slide_id, id }, signal) => {
	const state = getDeck(deck_id);
	await state.detachPart(slide_id, { id }, { signal, expectedRevision: expected_revision, expectedHash: expected_hash });
	return editAnswer(deck_id, state, { element_id: id, metadata_detached: true, native_figures_retained: true });
});
register('design_defaults', 'Return a theme and editable native master/layout templates. Does not mutate a document.', {}, true, async (_input, signal) => client.designDefaults({ signal }));
register('design_capabilities', 'Read the implemented master-theme, native-field, Studio and preservation contract. Explicitly distinguishes supported slide fields from pending notes/handout masters and unverified Office recalculation.', {}, true, async (_input, signal) => client.designCapabilities({ signal }));
register('design_presets', 'List seven original native master presets with 21 layouts each (cover, section, statement and closing without and with a picture, and content), theme fonts, color roles, margins, gutters and layout regions. The list names masters and layouts without their elements; preset_id returns that preset complete. These are deterministic designs, not AI generation or copied third-party templates.', { preset_id: z.enum(['public', 'minimal', 'stylish', 'pop', 'dynamic', 'trust', 'luxury']).optional() }, true, async ({ preset_id }, signal) => {
	const presets = await client.designPresets({ signal });
	if (preset_id) return { presets: presets.filter(preset => preset.id === preset_id) };
	const outline = ({ elements: _elements, ...entry }) => entry;
	return { presets: presets.map(preset => ({ ...preset, design: { ...preset.design, masters: preset.design.masters.map(outline), layouts: preset.design.layouts.map(outline) } })) };
});
register('design_tokens', 'Resolve the design tokens of an open deck: title/body/footer/full-page frames, spacing gaps, type scale, per-script title budgets (en-US/ja-JP) and theme color roles. An unmodified design preset yields its own tokens; any other design yields neutral defaults. theme_fonts lists, per theme, the fonts it names and the typeface slots a template leaves empty (state, the font AISlide draws with, whether it is installed). compose_slide pattern mode and preset report compilation use these values. Derived on demand, never stored.', { deck_id: handle }, true, async ({ deck_id }, signal) => client.designTokens(getDeck(deck_id).view.deck, { signal }));
register('apply_design_preset', 'Apply a core-owned design preset with revision checking and Undo. Retains slide content and original masters, except the unchanged one of a new deck; adds or replaces the dedicated preset master and layouts, and brings older preset templates to the current version. Native packages that cannot add this structure are rejected. Does not automatically rearrange freeform objects or fetch fonts.', { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER), preset_id: z.enum(['public', 'minimal', 'stylish', 'pop', 'dynamic', 'trust', 'luxury']) }, false, async ({ deck_id, expected_revision, preset_id }, signal) => {
	const state = getDeck(deck_id); await state.applyDesignPreset(preset_id, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('set_master_theme', 'Set one master theme, or null to inherit the default. Retains other owners and native unknown XML; shared theme parts are copied before editing. A font you name is always written, even when it equals the one get_document showed for an empty slot; send fonts.unset back unchanged to keep a slot empty. No font fetching or installation.', { ...mutationInput, master_id: slideId, theme: themeSchema.nullable() }, false, async ({ deck_id, expected_revision, master_id, theme }, signal) => {
	const state = getDeck(deck_id); await state.setMasterTheme(master_id, theme, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('set_design_field', 'Create or update slide-number, datetime1 date, or footer placeholders for one master or layout and its slides. Explicit date, per-instance field UUIDs, one undoable revision. Notes and handout masters are unsupported; Office recalculation is unverified.', { ...mutationInput, field: z.object({ master_id: slideId, layout_id: optional(slideId), kind: z.enum(['slide_number', 'date', 'footer']), reference_date: z.string().regex(/^\d{4}-\d{2}-\d{2}$/), text: z.string().max(4000).optional() }).strict() }, false, async ({ deck_id, expected_revision, field }, signal) => {
	const state = getDeck(deck_id); await state.setDesignField(field, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('update_design', 'Replace the authored master/layout design, propagate linked placeholder geometry and formatting, and retain content. Unsupported changes to imported original packages are rejected. Revision and undo use the shared transaction engine.', { deck_id: handle, expected_revision: z.number().int().min(0), design: designSchema }, false, async ({ deck_id, expected_revision, design }, signal) => {
	const state = getDeck(deck_id); await state.updateDesign(design, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('apply_theme', 'Apply twelve native theme color slots and heading/body/script fonts. Colors matching the previous theme become live references; unrelated custom colors are retained. A font you name is always written, even when it equals the one get_document showed for a slot the template leaves empty; send fonts.unset back unchanged to keep those slots empty (PowerPoint then chooses by language and installation, which preflight reports as THEME_FONT_UNSET). Managed parts and graphs take the new colors and fonts and stay current. One that was edited by hand is stale and keeps its fixed colors, and an icon keeps the color it was drawn in, so set the theme before adding icons. Never installs or fetches fonts.', { deck_id: handle, expected_revision: z.number().int().min(0), theme: themeSchema }, false, async ({ deck_id, expected_revision, theme }, signal) => {
	const state = getDeck(deck_id); await state.applyTheme(theme, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state);
});
register('assign_layout', 'Apply or reset a native slide layout using a document layout id or unambiguous name from get_deck_summary (not the inspected package-part source_id). Preserves existing matching text. Placeholder geometry and format follow later design edits until explicitly detached.', { deck_id: handle, expected_revision: z.number().int().min(0), slide_id: shortText, layout_id: z.string().min(1).max(100), preserve_freeform: z.boolean().optional() }, false, async ({ deck_id, expected_revision, slide_id, layout_id, preserve_freeform }, signal) => {
	const state = getDeck(deck_id); await state.assignLayout(slide_id, layout_id, { signal, expectedRevision: expected_revision, preserveFreeform: preserve_freeform }); return editAnswer(deck_id, state);
});
register('create_object', 'Create a typed default object without inserting it. Charts contain synthetic examples. Supply final content and geometry through add_elements in apply_operations; core validates complete elements there.', objectInput, true, async (input, signal) => client.createObject(input, { signal }));
register('apply_operations', 'Apply 1-128 typed operations across slides with one Undo and revision/hash checks. The listed schema shows text/rect/shape/connector elements, pictures, add_part and metadata, and names the rest: get_tool_schema({name:"apply_operations",only:["table"]}) shows one of them, such as chart, add_graph, update_chart, compose_slide or set_rich_text. Runtime validation always retains all strict types. Includes update_notes (8000 scalars), set_table_headers and set_accessibility after target creation. Plain notes never flatten incompatible rich notes. remove_elements also removes group children and attached connectors and returns them as removedElements[].cascaded. Managed graphs retain PartLayout/stale guards. Core retains locks, native/source safety and capacity limits. Serialize AISlide calls; never blindly retry. No raw Patch paths.' + graphDiagnosticDescription, { ...mutationInput, expected_hash: expectedHash, operations: authoringOperations }, false, async ({ deck_id, expected_revision, expected_hash, operations }, signal) => {
	const state = getDeck(deck_id);
	await state.applyOperations(operations, { signal, expectedRevision: expected_revision, expectedHash: expected_hash });
	return editAnswer(deck_id, state, { can_undo: state.canUndo, ...composedSlides(state, operations), ...chartMetadata(state, operations) });
});
register('import_slides', 'Import 1-128 selected slides from an existing authored source deck handle into a same-canvas target, in one Undo. Core deduplicates design and preserves supported metadata, fonts and evidence bindings. Native sources and unsupported native target edits fail closed. Source notes/evidence may contain sensitive data. No paths or arbitrary source JSON. close_source_deck=true releases the source handle after a successful import so it stops using one of the open-deck slots; the source must differ from the target, and unsaved source work is lost, so export it first.', { ...mutationInput, expected_hash: expectedHash, source_deck_id: handle, source_slide_ids: authoringIds, prefix: z.string().regex(/^[A-Za-z0-9_-]{1,24}$/), after: optional(slideId), close_source_deck: z.boolean().optional() }, false, async ({ deck_id, expected_revision, expected_hash, source_deck_id, close_source_deck, ...input }, signal) => {
	if (close_source_deck && source_deck_id === deck_id) throw new Error('close_source_deck needs a source deck other than the target deck');
	const state = getDeck(deck_id);
	const source = getDeck(source_deck_id).view;
	const before = slideIds(state);
	await state.importSlides(source, input, { signal, expectedRevision: expected_revision, expectedHash: expected_hash });
	if (close_source_deck) releaseDeck(source_deck_id);
	return editAnswer(deck_id, state, { slides: state.slideCount, ...addedSlides(state, before), can_undo: state.canUndo, ...(close_source_deck ? { closed_source_deck: source_deck_id } : {}) });
});
register('add_object', 'Insert a core-created default text box, shape, table, chart, line or arrow. Prefer add_elements in apply_operations for complete final content and geometry in one call. Charts contain synthetic examples, not factual data.', { deck_id: handle, expected_revision: z.number().int().min(0), slide_id: shortText, ...objectInput }, false, async ({ deck_id, expected_revision, slide_id, ...input }, signal) => {
	const state = getDeck(deck_id); await state.addObject(slide_id, input, { signal, expectedRevision: expected_revision }); return editAnswer(deck_id, state, { element_id: input.id });
});
register('provider_status', 'Read operator-configured model availability and destination without API keys. This does not contact the provider or validate credentials.', {}, true, async (_input, signal) => requestCore({ op: 'provider_status' }, { signal }));
register('generate_report', 'Ask the operator-configured OpenAI-compatible model for a draft, validate its ReportInput and compile it with the Rust core. No file is saved. Content and citations remain unverified. Requires operator remote opt-in and allow_remote=true before any non-loopback request. May take up to 300 seconds; cancellation stops the provider request. Never accepts endpoints or credentials as tool arguments.', {
	prompt: z.string().min(1).max(8000),
	source_text: z.string().max(24_000).default(''),
	slide_count: z.number().int().min(1).max(32),
	allow_remote: z.boolean().default(false),
    max_repairs: z.number().int().min(0).max(1).default(1).describe('1 (default) sends a draft that is not valid or does not fit back to the model once, with the list of what is wrong. 0 forbids this second request.'),
	outline: z.array(z.object({ title: z.string().min(1).max(100), layout: z.enum(['cover', 'metrics', 'table', 'columns', 'statement', 'chart', 'process']) }).strict()).max(32).default([]),
	design_preset: designPresetId.optional().describe('Compile the draft with this design preset: sections become layout-pattern slides in its tokens and the model is told how much text has room in each layout. Omit for the fixed report layout.'),
	language: z.enum(['ja', 'en']).optional().describe('Write all slide text in Japanese or English regardless of the brief language. Omit to follow the brief.'),
	plan_id: planArgument,
}, false, async ({ plan_id, ...input }, signal) => {
	const plan = planFor(plan_id, 'generate_report');
	assertDeckCapacity();
	const result = await requestCore({ op: 'generate', input }, { signal });
	if (signal.aborted) throw new Error('Operation cancelled');
	const id = randomUUID();
	storeHandle(decks, id, await client.createDocument({ id, deck: result.compiled.deck, report: result.report, ...(result.compiled.parts ? { parts: result.compiled.parts } : {}) }, { signal }));
	return { deck_id: id, slides: result.compiled.deck.slides.length, slide_ids: result.compiled.deck.slides.map(slide => slide.id), revision: 0, issues: result.compiled.issues, provenance: result.provenance, ...planReceipt(plan_id, plan) };
});
// Where a part that draws a list has its entries.
const partEntries = { icon_rows: 'rows', agenda: 'items', open_steps: 'steps', rail_steps: 'steps', milestones: 'events' };
// The IDs that a report has got, in its order: what an author needs to give it back changed.
const reportIds = report => report.sections.map(({ id, items, metrics, part }) => {
	const lists = { items, metrics, part: part?.data[partEntries[part.data.kind]] };
	return { id, ...Object.fromEntries(Object.entries(lists).filter(([, entries]) => entries?.length).map(([name, entries]) => [name, entries.map(entry => entry.id)])) };
});

// The slides that open, divide or close a deck are the ones for a photo. A deck that has such slides and a picture on none of them may have none on
// purpose; the answer that makes it asks once.
const photoLayouts = new Set(['cover', 'section', 'statement', 'quote', 'closing']);
const withoutPhoto = ({ sections }) => {
	const places = sections.filter(({ layout }) => photoLayouts.has(layout));
	return places.length > 0 && !places.some(({ image }) => image);
};
const noPhotoHint = 'No picture was chosen for the cover, a chapter page or the closing slide; if that is not on purpose, preset_photos lists fitting ones.';
register('compile_report', 'Make a whole deck from an outline in one call: one section per slide, its message as the title, and the layout of its content. Choose its photos first: preset ones that fit the content, own ones (the user\'s, or made or fetched with consent), or none. Give a design_preset: public and trust are sober, minimal quiet, stylish and luxury elegant, pop and dynamic lively. Text that does not fit is refused by its field. Vary the layouts: a diagram for a relation, a chart or table with its highlight, dated events as a timeline, icons on items, dividers between chapters. Everything stays native and editable: look at it with preview_presentation, then refine slides with apply_operations. To change a deck that is made: change your outline, or its report with ids (get_document, binary "omit"), and send it whole with deck_id. Without design_preset there are only the fixed structured layouts cover, metrics, table, columns, statement, chart and process, without items, highlights and pictures. For exact recreation use create_presentation and complete add_elements at their final frames instead.', { report: reportSchema, design_preset: designPresetId.optional().describe('Leave it out only for the plain fixed layouts, or to keep that of deck_id'), deck_id: handle.optional().describe('A deck from a report, also an opened one. Slides of changed sections are made anew, with edits where the report is the same (kept_edits, overwritten); undo brings back up to 4 MiB. Slide IDs stay, element IDs can be new: read them and open comments again'), remove: z.array(z.string().max(40)).optional().describe('ids of deck_id that go'), expected_revision: mutationInput.expected_revision.optional().describe('Needed with deck_id'), plan_id: planArgument }, false, async ({ report, design_preset, deck_id, remove, expected_revision, plan_id }, signal, options) => {
	if (deck_id !== undefined) {
		if (expected_revision === undefined) throw new Error('compile_report needs expected_revision with deck_id: the revision that the last answer about this deck gave');
		const plan = plan_id === undefined ? undefined : storedPlan(plan_id);
		const state = getDeck(deck_id);
		const { issues, slides: changes, overwritten, keptEdits, adopted } = await state.updateReport(report, { designPreset: design_preset, expectedRevision: expected_revision, remove, signal });
		const { deck: { slides }, report: made } = state.view;
		return editAnswer(deck_id, state, { slides: slides.length, slide_ids: slides.map(slide => slide.id), changes, ...(overwritten.length ? { overwritten } : {}), ...(keptEdits.length ? { kept_edits: keptEdits } : {}), sections: reportIds(made), ...(adopted.length ? { adopted } : {}), issues, ...planReceipt(plan_id, plan) });
	}
	if (remove !== undefined) throw new Error('remove belongs to deck_id, the deck that has these ids; leave it out for a new deck');
	if (expected_revision !== undefined) throw new Error('expected_revision belongs to deck_id, the deck whose report is to be changed; leave it out for a new deck');
	const plan = planFor(plan_id, 'compile_report');
	assertDeckCapacity();
	const result = await client.request({ op: 'compile', report, ...(design_preset ? { options: { design_preset } } : {}) }, options);
	const id = randomUUID();
	storeHandle(decks, id, await client.createDocument({ id, deck: result.deck, report: result.report, ...(result.parts ? { parts: result.parts } : {}) }, options));
	return { deck_id: id, slides: result.deck.slides.length, slide_ids: result.deck.slides.map(slide => slide.id), sections: reportIds(result.report), revision: 0, issues: result.issues, ...(design_preset && withoutPhoto(report) ? { hint: noPhotoHint } : {}), ...planReceipt(plan_id, plan) };
});
// Both tools answer with the session's own document, which the answer only encodes. The default stays the whole document, since
// verify_recovery and recover_presentation take what get_document returns; binary:"omit" is for a deck whose pictures or opened file
// make that too large for one answer.
const binaryOption = z.enum(['include', 'omit']).optional().describe('include (default) returns every base64 value; omit replaces each with "" and lists it in omitted.binary as {path, bytes}');
register('get_deck', 'Read the scene with stable slide and element IDs. Coordinates are pixels within deck.width and deck.height, each 320..4096. binary:"omit" leaves out the base64 payloads as get_document does.', { deck_id: handle, binary: binaryOption }, true, async ({ deck_id, binary }) => {
	const { deck } = getDeck(deck_id).view;
	return binary === 'omit' ? withoutBinary(deck) : deck;
});
register('get_document', 'Read the revisioned document, source hashes and field bindings. Hashes detect accidental changes, not source authenticity. The default returns the whole document, which verify_recovery and recover_presentation accept; with pictures or an opened file it can be too large for one answer, and the call then fails without closing the deck. binary:"omit" returns the same document with every base64 value (pictures and the SVG source of vector pictures, icons, embedded fonts, the opened file in origin) replaced by "" and listed in omitted.binary as {path, bytes}: for reading, not for recovery. Its report names each picture by hash instead, as compile_report with deck_id takes it back.', { deck_id: handle, binary: binaryOption }, true, async ({ deck_id, binary }) => {
	const document = getDeck(deck_id).view;
	return binary === 'omit' ? withoutBinary(document) : document;
});
register('open_pptx', 'Open one standard unencrypted Open XML PPTX. Current native XML is authoritative; embedded provenance is optional. Unknown parts are preserved and unsupported edits fail. Encrypted/protected OLE containers and legacy .ppt are rejected without removing protection.', { base64: archiveBase64 }, false, async ({ base64 }, signal, options) => {
	assertDeckCapacity();
	const id = randomUUID(); const opened = await client.openPresentation(id, base64, options); storeHandle(decks, id, opened.session);
	return { deck_id: id, revision: 0, slides: opened.session.slideCount, format: opened.format, warnings: opened.warnings };
});
register('measure_layout', 'Measure text and table cells with installed fonts and cosmic-text. Reports overflow, missing glyphs and fallback fonts. This is not Office parity and does not measure charts or images.', { deck_id: handle }, true, async ({ deck_id }, signal) => requestCore({ op: 'measure_layout', capacity_profile: getDeck(deck_id).capacityProfile, deck: getDeck(deck_id).view.deck }, { signal }));
register('update_text', 'Set a text element without re-layout. The geometry stays fixed; renderWarnings names the text when it does not fit. Optional expected_revision protects against stale edits.', { deck_id: handle, slide_id: shortText, element_id: shortText, text: z.string().max(4000), expected_revision: z.number().int().min(0).optional() }, false, async ({ deck_id, slide_id, element_id, text, expected_revision }, signal) => {
	const state = getDeck(deck_id);
	const revision = state.revision;
	if (expected_revision !== undefined && revision !== expected_revision) throw new Error('Revision conflict');
	const deck = state.view.deck;
	const slideIndex = deck.slides.findIndex((slide) => slide.id === slide_id);
	const elementIndex = deck.slides[slideIndex]?.elements.findIndex((item) => item.id === element_id);
	 if (elementIndex === undefined || !['text', 'shape'].includes(deck.slides[slideIndex].elements[elementIndex]?.type)) throw new Error('Target must be an existing top-level text or shape element');
	await state.replaceTextContent(slide_id, { id: element_id, text }, { signal, expectedRevision: revision });
	return editAnswer(deck_id, state);
});
// What undo and redo leave: the state that the next edit starts from, and whether there is another step to take.
const historyState = deck_id => { const { revision, hash, can_undo, can_redo } = getDeck(deck_id).getSummary({ limit: 0 }); return { deck_id, revision, hash, can_undo, can_redo }; };
// step: undo or redo.
async function restore(deck_id, step, signal) {
	await getDeck(deck_id)[step]({ signal });
	return historyState(deck_id);
}
register('undo', 'Undo the previous complete transaction using core-verified inverse operations. Returns the revision and hash that the next edit starts from, and whether another undo or redo is possible.', { deck_id: handle }, false, async ({ deck_id }, signal) => restore(deck_id, 'undo', signal));
register('redo', 'Reapply the last undone transaction; later edits invalidate redo history.', { deck_id: handle }, false, async ({ deck_id }, signal) => restore(deck_id, 'redo', signal));
register('validate_deck', 'Validate IDs, object types, text safety and page geometry; returns structurally_valid, the slide count and warnings. This does not prove Office visual parity or text fit. The validated deck is the one already held in the session, so it is omitted to keep the response small; detail=full also returns it.', { deck_id: handle, detail: detailSchema }, true, async ({ deck_id, detail }, signal) => {
        const result = await requestCore({ op: 'validate', capacity_profile: getDeck(deck_id).capacityProfile, deck: getDeck(deck_id).view.deck }, { signal });
        if (detail === 'full') return result;
        const { deck: _deck, ...summary } = result;
        return summary;
});
register('export_pptx', 'Save one native PPTX with its report, sources and parts inside; export_clean_copy leaves them out. Uses the operator-approved --output-dir and never overwrites an existing file: a filename that is taken is refused, choose another. A plain .pptx filename is required.', { deck_id: handle, filename: filenameSchema }, false, async ({ deck_id, filename }, signal) => {
	if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
	filename = normalizePlainFilename(filename);
	const { base64, warnings } = await getDeck(deck_id).exportPresentation({ signal });
	if (signal.aborted) throw new Error('Operation cancelled');
	const bytes = Buffer.from(base64, 'base64');
	const destination = join(outputDirectory, filename);
	const temporary = join(outputDirectory, `.aislide-${randomUUID()}.tmp`);
	const cleanup_errors = await publishNewFile(temporary, destination, bytes, signal);
	return { path: destination, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex'), ...(warnings?.length ? { warnings } : {}), ...(cleanup_errors.length ? { cleanup_errors } : {}) };
});
register('export_powerpoint_interactive', 'Export a NEW PPTX with AISlide-owned content add-ins and native static fallback plus its manifest. Requires approved output directory, installation of this own add-in and reachable trusted HTTPS runtime on each recipient machine. Not Copilot add-in impersonation, not standalone embedded HTML. Does not install, trust certificates, fetch URLs or mutate the source document. Office playback needs separate verification.', {
    deck_id: handle, filename: filenameSchema,
    options: z.object({ runtime_url: z.string().min(1).max(2048), catalog: z.discriminatedUnion('kind', [
        z.object({ kind: z.literal('file_system'), location: z.string().min(1).max(2048) }).strict(),
    ]) }).strict(),
}, false, async ({ deck_id, filename, options }, signal) => {
    if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
    filename = normalizePlainFilename(filename);
    const result = await getDeck(deck_id).exportPowerpointInteractive(options, { signal });
    const manifestName = `${filename.slice(0, -5)}.addin.xml`;
    const bytes = Buffer.from(result.base64, 'base64');
    const items = [
        { filename, bytes }, { filename: manifestName, bytes: Buffer.from(result.manifest, 'utf8') },
    ];
    const receipt = { format: 'aislide.office-content', version: 1, addin_id: result.addin_id,
        powerpoint_playback_verified: false, requires_addin_installation: true, runtime_url: options.runtime_url,
        files: items.map(item => ({ filename: item.filename, bytes: item.bytes.length, sha256: createHash('sha256').update(item.bytes).digest('hex') })) };
    items.push({ filename: `${filename.slice(0, -5)}.manifest.json`, bytes: Buffer.from(JSON.stringify(receipt, null, 2)) });
    const publication = await publishNewBundle(outputDirectory, items, signal);
    const { base64: _base64, manifest: _manifest, ...metadata } = result;
    return { ...metadata, ...publication, sha256: createHash('sha256').update(bytes).digest('hex'), bytes: bytes.length };
});
register('close_deck', `Release the in-memory deck and its undo history; this frees one of the ${MAX_OPEN_DECKS} open-deck slots. Export unsaved work first. Saved files remain unchanged.`, { deck_id: handle }, false, async ({ deck_id }) => {
	getDeck(deck_id);
	releaseDeck(deck_id);
	return { closed: deck_id };
});
register('export_copilot_interactive', 'EXPERIMENTAL: export generated AISlide HTML as a JSON-string contentBlockHtml using the observed Microsoft fa000000210 / sdxcatalog / en-US reference. This unpublished authoring contract may be rejected or change; no verified Copilot playback, Microsoft approval, license bypass or imported HTML execution. Requires explicit acknowledged_experimental=true, a new filename and approved output directory. Does not install an add-in or change trust. Keeps the editable source unchanged and includes native/PNG static fallbacks.', {
    deck_id: handle, filename: filenameSchema, acknowledged_experimental: z.literal(true),
    javascript_labs: z.array(z.object({ slide_id: z.string().min(1).max(80), element_id: z.string().min(1).max(40),
        kind: z.enum(['simulator','network','priority','playback','comparison','quiz','explorer','canvas']) }).strict()).max(8).optional()
        .describe('Explicit trusted built-in JavaScript experiments only; runtime calculations/drag/animation. Their static fallback is explanatory, not an identical live UI. No arbitrary scripts or URLs.'),
}, false, async ({ deck_id, filename, acknowledged_experimental, javascript_labs }, signal) => {
    if (!outputDirectory) throw new Error('Saving requires --output-dir at server startup');
    filename = normalizePlainFilename(filename);
    const result = await getDeck(deck_id).exportCopilotInteractive({ acknowledged_experimental, ...(javascript_labs ? { javascript_labs } : {}) }, { signal });
    const bytes = Buffer.from(result.base64, 'base64');
    const { base64: _base64, ...metadata } = result;
    const receipt = { format: 'aislide.experimental-copilot-content', version: 1, ...metadata,
        files: [{ filename, bytes: bytes.length, sha256: createHash('sha256').update(bytes).digest('hex') }] };
    const publication = await publishNewBundle(outputDirectory, [
        { filename, bytes },
        { filename: `${filename.slice(0, -5)}.manifest.json`, bytes: Buffer.from(JSON.stringify(receipt, null, 2)) },
    ], signal);
    return { ...metadata, ...publication, bytes: bytes.length, sha256: receipt.files[0].sha256 };
});

register('ingest_source', 'Read a caller-provided CSV, JSON, XLSX, UTF-8 text/Markdown, PDF or PNG/JPEG evidence file. Keeps hashes and cell/page locators. Optional image OCR uses installed Windows languages locally; results require review. Never fetches URLs, evaluates formulas or executes content.', {
	name: z.string().min(1).max(200), format: z.enum(['csv', 'json', 'xlsx', 'markdown', 'text', 'pdf', 'png', 'jpeg']), base64: z.string().max(2_796_204), ocr: z.boolean().default(false), ocr_language: z.string().max(35).optional(),
	attribution: z.object({ citation: z.string().max(1000), url: z.string().max(2048), license: z.string().max(500), derived_from_sha256: z.string().regex(/^[0-9a-fA-F]{64}$/).optional(), transformation: z.string().max(2000).default('') }).strict().optional(),
}, false, async (input, signal) => {
	if (sources.size + reservedSlots.get(sources) >= 8) throw new Error('At most eight sources per session');
	reserveSlot(sources);
	const source = await client.ingest(input, { signal });
	const source_id = randomUUID(); storeHandle(sources, source_id, source);
	return { source_id, source };
});
register('close_source', 'Release an ingested source handle. Sources already attached to documents remain available in those documents.', { source_id: handle }, false, async ({ source_id }) => {
	if (!sources.delete(source_id)) throw new Error('Unknown source handle');
	return { closed: source_id };
});
const mappingSchema = z.object({ title: shortText, period: z.string().max(80), table_index: z.number().int().min(0).max(7), category_column: z.number().int().min(0).max(31), value_columns: z.array(z.number().int().min(0).max(31)).min(1).max(6), row_start: z.number().int().min(0).max(999), row_count: z.number().int().min(1).max(32), chart_kind: chartKinds }).strict();
register('compile_data_report', 'Create a report of twelve slides, or more where the rows need the room, from explicitly selected source cells. Numeric parsing is strict; no missing-value imputation or model request. Includes native charts, tables, a process diagram and source bindings.', { source_id: handle, mapping: mappingSchema, plan_id: planArgument }, false, async ({ source_id, mapping, plan_id }, signal) => {
	const plan = planFor(plan_id, 'compile_data_report');
	assertDeckCapacity();
	const source = sources.get(source_id); if (!source) throw new Error('Unknown source handle');
	const result = await client.dataReport(source, mapping, { signal });
	const id = randomUUID();
	storeHandle(decks, id, await client.createDocument({ id, deck: result.compiled.deck, report: result.report, sources: [source], bindings: result.bindings }, { signal }));
	return { deck_id: id, revision: 0, slides: result.compiled.deck.slides.length, slide_ids: result.compiled.deck.slides.map(slide => slide.id), source_sha256: source.sha256, bindings: result.bindings.length, issues: result.compiled.issues, ...planReceipt(plan_id, plan) };
});
const patchSchema = z.array(z.object({ op: z.enum(['add', 'remove', 'replace', 'move', 'copy', 'test']), path: z.string().max(2048), from: z.string().max(2048).optional(), value: z.unknown().optional() }).strict()).min(1).max(128);
register('apply_transaction', 'Apply an atomic JSON Patch to document content (deck, sources, bindings, report). Revision is required. Invalid geometry, paths, references or preconditions roll back the whole batch. Edits to bound values mark citations stale. The sections of a report are changed with compile_report and deck_id, which makes their slides too.', { deck_id: handle, expected_revision: z.number().int().min(0).max(Number.MAX_SAFE_INTEGER), operations: patchSchema }, false, async ({ deck_id, expected_revision, operations }, signal) => {
	const state = getDeck(deck_id);
	const document = await state.transact(operations, { signal, expectedRevision: expected_revision });
	return editAnswer(deck_id, state, { stale_bindings: document.bindings.filter((binding) => binding.stale).length });
});
async function appendElement(deck_id, slide_id, element, signal) {
	const state = getDeck(deck_id); const slideIndex = state.view.deck.slides.findIndex((slide) => slide.id === slide_id);
	if (slideIndex < 0) throw new Error('Unknown slide ID');
	await state.transact([{ op: 'add', path: `/deck/slides/${slideIndex}/elements/-`, value: element }], { signal });
	return editAnswer(deck_id, state, { element_id: element.id });
}
register('add_diagram', 'Create and append a native group of labeled shapes and connected arrows through the shared core.', { deck_id: handle, slide_id: shortText, id: z.string().min(1).max(50), steps: z.array(z.string().max(80)).min(2).max(6) }, false, async ({ deck_id, slide_id, id, steps }, signal) => {
	const { width, height } = getDeck(deck_id).view.deck;
	return appendElement(deck_id, slide_id, await requestCore({ op: 'create_diagram', id, steps, page: { width, height } }, { signal }), signal);
});

server.registerResource('report-example', 'aislide://report/example', { mimeType: 'application/json' }, async () => ({ contents: [{ uri: 'aislide://report/example', mimeType: 'application/json', text: JSON.stringify(await requestCore({ op: 'sample' })) }] }));

const authoringWorkflow = [
	'Create an editable presentation using the AISlide MCP tools in this connection.',
	'Default compact mode exposes eleven common tools. Search discover_tools and use get_tool_schema(name) only for a needed advanced operation; it returns the exact schema and publishes the tool. Start or resume with list_decks and get_deck_summary, which read current handles, revision/hash, slide IDs and last successful operation without rendering or source/image bytes. No manual progress file or full-document read is required for state recovery while this server process remains alive.',
	'The listed apply_operations schema contains common text/rect/shape/connector elements, image placement, add_part and metadata operations, and names the others. Before composing one of those, ask for it alone: get_tool_schema(name="apply_operations", only=["table"]) for an object (table, chart, polygon, group), only=["update_chart"] for an operation, only=["flow/swimlane"] for the data of a part. complete=true returns every field, about 100KB. part_catalog(preset_id) returns an example and the data_schema of one part. The full runtime validator is unchanged; recent advanced details share four bounded slots.',
	'Choose the authoring path for the task; authoring_capabilities, including typed_authoring, remains available for deeper inspection. Establish audience, purpose, evidence and assumptions; do not invent facts or fetch imported relationships.',
	'When the user wants to decide the deck together before it is built, or proposal mode is on (set_proposal_mode, or --proposal-mode on at startup), plan first: write a brief, call propose_presentation, show the user the outlines, the visual of each slide with its alternatives and the information to supply, and record their choice with accept_proposal. Pass the plan_id it returns to the tool that creates the deck; while the mode is on, the tools that start a new deck require it. The steps are in aislide://authoring/proposal-workflow and the author_with_proposals prompt. A proposal is compiled from fixed rules over your brief: it is not model inference and verifies no fact.',
	`Decide about photos before the outline. Preset: the usual case for a general subject, {"asset_id":"photo:meeting","alt":""} as image of a section; preset_photos describes all. Do not ask, but tell the user at the end which photos the deck has, and that they are from Wikimedia Commons. Own: ${ownPictures} Take one where the user gave it, or ask for one where the deck is about a real place, product, site or person, for which a general photo would be mistaken; without one take a preset or none. Before you make or get one, say how you make it, or name its source and license, and wait for the consent. None: the user wants none, or nothing fits. Put a photo on the cover and at most a few dividers or the closing slide, no photo twice, none on a content slide for decoration, and never one as evidence: no title, caption, note or alternative text calls a preset photo the office, the customer or the site of the user. With arrangement full choose one whose calm side is the left. To exchange one later, send the report with its deck_id and the changed image to compile_report: only that slide is made anew. A deck with set_references refuses that, so settle the photos before.`,
	'For a new deck from an outline, start with compile_report and a design_preset: one section per slide, its message as the title, and the layout its content has. Every slide then keeps the decorations, spacing, type scale and colors of one design, which texts and rectangles placed one by one do not get. Refine the slides that need more with apply_operations: a managed part for a relation, a native chart or table for values, an approved picture, notes and alternative text. Write each title as the statement the slide proves, keep figures with their unit, period and source, and give a relation, a comparison or a number the room before a list of sentences. To change its outline later, change yours, or the report with its ids that get_document returns, and send it whole to compile_report with the deck_id.',
	visualSelectionInstruction,
	'For new content, consider one primary visual before a bullet-only layout: architecture graphs with boundaries and labeled edges for system connections; concept maps for supported relations; flows/swimlanes for handoffs; timelines for real time/phase information; native charts for verified values with units, periods and denominators; comparisons/tables for shared criteria; approved source figures with callouts for evidence. Meaningful icons support recognition without requiring an icon-led style. Discover part_catalog, supported recipes and graph tools for that relation; give suitable icons by name, such as {"name":"shield-check"} (lucide_icons finds names; lucide_icon_assets prepares handles): one icon per concept, the same icon for it through the deck, and none where the label is a number or a date. Prefer editable native objects for original diagrams and charts, retaining required source images. A request for more icons or a visual style does not replace a relationship diagram: when content relates, bounds or hands off named things, use diagram/custom (search part_catalog; add_part with data.kind "diagram", or add_graph), flow/swimlane or correlation/c4-container instead of a list; an explicit no-diagram request still wins.',
	'Apply visual preferences only within the authorized scope and approved ledger. text-only or no visuals requests suppress the visual-first preference. No diagrams excludes diagrams, not an otherwise permitted chart; No icons excludes only icons. Honor page-specific exclusions without a new tool toggle. A cover, quotation, short decision or no suitable visual can remain text-led. Preserve original facts and templates; do not invent values, links or assets, redesign untouched slides or rasterize native charts merely for polish. Review deck-wide repetition when relationships differ, while retaining consistent roles and intentional repeated comparisons. There is no fixed quota for figures or variety; record a concise visual choice or text-only reason in the same ledger. These notes are not new API fields.',
	'Serialize core-backed AISlide calls per deck, including previews and read-only inspections; calls targeting the same deck wait in FIFO order up to the server busy timeout (default 30s). A call does not wait for work on another deck. ' + (coreConcurrencyLimit > 1 ? `The core runs up to ${coreConcurrencyLimit} requests at a time (--core-concurrency), so independent calls can be sent together in one turn: calls for different decks, catalog and guide lookups, and validations of separate inputs. Requests beyond that number, and requests that run alone (a model or network call, a payload above 16 MiB), take turns in arrival order under the same timeout.` : 'The core runs one request at a time (--core-concurrency 1), so core requests from different decks take turns in arrival order under the same timeout.') + ' There is no automatic retry or revision rebase: concurrent mutations with the same expected_revision reject with Revision conflict once queued work finishes. Plan final content, notes and metadata together, then execute bounded typed batches without returning to the model for each target. Stop on a conflict or unexpected failure; inspect current state before replanning.',
	'A compile_report section says what its slide is about: items with a label, a short detail and an icon for things side by side (columns), steps (process), dated events (timeline) and next steps (closing); a chart or table with its highlight; a diagram as part or graph; a picture by asset_id, on a cover or divider also a preset photo; dividers (section), from whose titles the agenda is made. body is then one sentence below them. Constraint errors name the input path and actual count. Correct only that field, retaining the intended slide count and facts. Do not respond to a repeated validation failure by shortening and resending the entire deck.',
	'For freeform, exact recreation or high-volume authoring, use create_presentation and apply_operations with complete add_elements at their final frames. Each atomic batch accepts 1..128 typed operations; successful changed batches create one Undo entry, while no-ops create none. Supply expected_revision and expected_hash from the last successful compact mutation response or get_deck_summary. Its operation set_frame changes geometry only; set_text_style, set_surface and set_effects are partial updates that retain unspecified properties. apply_format copies a complete compatible style and can unify mixed run formatting; kind:"filled" changes only surface/effects and preserves rich text. Do not delete/re-add a shape to change its appearance. Do not force a preview_slide_revision candidate for every frame change. Finish with preview_presentation and preflight_presentation.',
	'Register local files once with register_asset using an operator-approved asset root. Pass asset_id instead of base64 to image/archive/source/font tools, batch add_picture, and GraphNode.icon or GraphGroup.icon. PNG/JPEG registration returns validated pixel width/height. Set add_picture fit="contain" to keep the whole cropped image inside a frame, or fit="cover" for centered additional cropping; omitted fit keeps legacy stretch. Prepared graph icons and catalog icon assets return reusable IDs. list_assets recovers IDs; close_asset releases unused bytes. Original files are never overwritten and imported content is never executed or fetched.',
	'Compact preview_presentation defaults to a 640px JPEG contact sheet and first eight pages. detail defaults to summary in every tool profile; page_scope reports unselected pages; explicitly select later pages before claiming review of the whole deck. The answer brings the preflight of its pages in short: errors and warnings by page, and design_advice (options.preflight=false leaves it out). include_images=false still renders; metadata-only reads use get_deck_summary. Catalogs accept query/offset/limit and part_catalog(preset_id) returns one example. detail=full on these tools restores full detail; get_document/get_session_recovery remain explicit large plaintext reads, not the routine progress path.',
	'When parts or graphs need later regeneration, prefer apply_operations with add_part/add_graph and explicit layouts: the batch retains both native elements and managed metadata in one transaction. Use create_part/create_graph plus add_elements ONLY as an explicit unmanaged choice; never automatically fall back to ordinary groups after a timeout or rejection. Editing a managed child then update_part/update_graph in the same batch rejects the stale render hash atomically.',
	'Choose the information relationship before the layout: peers, ordered stages, comparisons, definitions or grouped categories. For peers, prefer list/rows (2-8 heading/detail rows), list-horizontal/columns (2-4 open columns), or list-enumeration/grid (2-8 unordered topics). Read recommended, use_when and avoid_when in part_catalog. Steps, ranks and comparisons should use their matching diagrams rather than a list selected only by item count. When an icon-led technical briefing style is explicitly chosen, use list-horizontal/icon-cards, list/icon-rows, before-after/shift, flow/cards or list/agenda: they render at the PartSpec.layout frame with text up to the body size of the slide, fit card heights to content and reject overflow. Their icon fields take icons by name; an icon object that lucide_icon_assets returned is passed unchanged.',
	'For non-card expressions, use flow/open-steps (2-5 ordered stages on a common axis), vertical-flow/rail (2-5 stages with aligned explanations), flow/roadmap (2-4 categorical phases, never a time-proportional axis), list-horizontal/icon-columns (2-4 peers), fact-columns (2-6 verbatim headline facts preserving units and denominators), or image-columns (2-4 approved images kept in full). Do not turn unrelated facts into a causal flow. Review repeated card compositions when relationships differ, but retain intentional comparative consistency. Do not change values, omit qualifiers or force arbitrary visual variety.',
	'Use aligned typography and whitespace before enclosing every item. Do not assign a different accent color to every item by position; color should encode an explicit category, state or selected emphasis. Do not stack a background, outline, accent rail, icon disc and number by default. Keep the visual language consistent across the deck and change composition when the information relationship changes; do not randomize layouts or rotate decorations merely for variety. Legacy preset IDs keep their existing rendering and remain explicit choices; existing slides are never migrated automatically.',
	'Set the theme before you add icons: an icon by name keeps the color it was drawn in. Managed parts and graphs go along with a theme that is applied afterward and stay current; one that was edited by hand is stale and keeps its fixed colors. Use set_accessibility after its target exists, including as a later operation in the same apply_operations batch. Batch update_notes (8000 Unicode scalars), set_table_headers and set_accessibility across slides in one Undo; metadata is not nested in PartSpec/GraphSpec. A batch with accessibility, part or graph operations has at least 65 seconds, more for a large document and for each further one, with a finite cap of 300 seconds and opt-in MCP progress. Do not blindly retry mutations. All three venn variants support PartSpec.layout.show_title=false; this does not remove clipping guards from other presets.',
	'Keep batches bounded: 1..128 operations, at most 128 metadata entries in the document, plus all selected capacity limits. Reduce chunk size for progress and cancellation responsiveness; these do not make limits unlimited. Each committed chunk has its own Undo. After timeout or cancellation, inspect list_decks/get_deck_summary before retrying; do not blindly repeat a mutation.',
	'For evidence-led guided decks, read best_practice_guide for the chosen profile. Guided defaults remain sentence headlines and a 32-slide limit. Set input.authoring.headline_style="keyword" to opt into keyword-headline validation. For a 39-slide deck, use input.authoring.slide_limit=39 or a higher ceiling (explicit range 32..128). Evidence support and numeric declarations still apply. Consulting issues are required only for the consulting-decision profile.',
	'Use optional input.authoring for reading/projection context, density, spacing, body_font_min, headline_font_size and font_family; existing brand_color controls the palette. Add speaker_notes to each input slide when supplied (at most 4000 Unicode scalars; complete notes at most 8000). input.authoring.ledger_notes defaults to full for legacy output. summary puts speaker text before a readable authoring summary; none includes only speaker text. Both keep the complete creation input, excluding duplicated speaker_notes, in document.guided_record and PPTX Custom XML (1 MiB JSON record, 2 MiB total provenance XML checked after escaping at creation). Retrieve it explicitly with get_document; these modes are not privacy redaction. inspect_document scans the record; a confirmed clean copy with sources or notes removes it.',
	'For the guided path, run validate_guided_presentation, resolve unmet checks, then create_guided_presentation. Pass the input_id of the validation to create_guided_presentation, and to a further validation together with replace_slides holding only the slides you corrected, instead of sending the whole input again. A large deck goes in parts: validate the fields with the first slides and their evidence, then add_slides and put_evidence on the input_id of the call before. ready means compilable, not factual truth or Office parity. Without a design_preset compile_report is a fixed structured-layout shortcut; with or without one it is not the best path for exact recreation.',
	'For positioned native parts, use PartSpec.layout with show_title=false and an explicit body box (x, y, width, height). For graphs, GraphSpec.show_title=false removes the fixed title band; node.detail, text_align and heading_bold separate heading and detail presentation. Native part fitting enforces a 12px text floor and can reject a box that is too small. Keep layout when updating parts or graphs. Only add_graph accepts a top-level layout (PartLayout or null); update_graph has no layout field and preserves the existing PartLayout. Matrix and contrast data accept corner_label, at most 48 Unicode scalars, default empty; core omits empty labels from serialization.',
	'For cross-document reuse, import_slides takes an authored source_deck_id handle and selected source_slide_ids, reusing matching masters. Source and target must use the same canvas. close_source_deck=true releases the source handle after a successful import; at most 8 decks stay open, so close finished decks with close_deck or this option after exporting them. It does not support arbitrary native cross-package slide import; opening native bytes does not turn them into an authored source or permit origin rewriting.',
	'Graph node.label_fit defaults to wrap; shrink prefers a single line down to 12px while preserving hard newlines. A wrapped label that is still too tall for its node is drawn smaller, with a warning that gives both sizes. Node detail_fit defaults to wrap and keeps the detail size; shrink may reduce the detail down to 12px to avoid a short last line. Group header_color accepts RGB/theme colors and defaults to @dk1. Opt into create_graph include_diagnostics=true for {element,diagnostics}; false or omitted retains the bare native Element. Managed graph mutations and diagram parts return optional graphDiagnostics bound to the accepted revision/hash without another core request. Inspect status complete/partial/unavailable and at most 64 findings within 32 KiB: GRAPH_LABEL_BORDER_OVERLAP, GRAPH_LABEL_OVERLAP, GRAPH_EDGE_THROUGH_NODE (warning; an edge runs through a node that is none of its ends: move it or use the operation arrange), GRAPH_EDGE_LABEL_WRAPPED (info; an automatic edge label found no one-line position and was broken into lines: move the nodes apart or set label_placement), GRAPH_NODE_LABEL_WRAPPED (info), GRAPH_NODE_LABEL_SHRUNK (warning; info where label_fit is shrink), GRAPH_NODE_LABEL_SHRINK_LIMIT (warning), GRAPH_NODE_DETAIL_SHRUNK (info where detail_fit is shrink, else warning), GRAPH_NODE_PADDING (warning). Diagnostics are best-effort, never persisted in the document or history; unavailable does not mean no issues. Warnings do not block mutation, but explicit on_overlap=error remains fatal. Native element geometry remains authoritative; review the resulting slide.',
	'Graph titles are hidden when either GraphSpec.show_title or PartLayout.show_title is false; layout defaults never re-enable a hidden graph title. FONT_FALLBACK is aggregated per rendered element while retaining requested/used family details. IMAGE_ASPECT_DISTORTED flags a local picture-frame ratio differing by more than 5% from its cropped source; use contain/cover or explicitly confirm intentional stretching. Delivery layout checks omit unused design definitions, while explicit measure_layout still inspects them.',
	'Use preview_presentation for actual PNG/JPEG pages or a contact_sheet; choose at most eight unique zero-based indices under options.page_indices, e.g. options:{page_indices:[0]}; use the same nesting for preflight_presentation and finalize_presentation. Compact defaults are JPEG/640px; detail=full restores core PNG defaults. overflow=shrink can lower dimensions in at most three attempts while retaining selected pages. Inspect page_scope, quality_reduced, actual_max_dimension and PREVIEW_DOWNSCALED. Use overflow=error to forbid shrinking. include_images=false still renders; get_deck_summary reads revision/hash without rendering.',
	'preview_presentation and finalize_presentation bring the preflight of their pages in short; run preflight_presentation for the whole report, for information-level findings or for another min_font_size. Findings include geometry and readability heuristics, not guaranteed defects. Then weigh design_advice of the same report, the pieces about the whole deck first: it names what might make the deck better to look at and to follow. Run check_accessibility separately when needed.',
	'Before customer/PDF distribution, call set_references with explicitly approved publish:true URLs and stable slide_ids; inspect publication.excluded. Keep notes private unless explicitly approved. At 1280x720 reserve x32..1248/y616..672 for markers above y680 source/page labels. Markers search only the bottom quarter with at least 8px clearance. For dense imported slides explicitly select placement:appendix_only: no marker or footnote is added; separate appendix captions show current 1-based deck page numbers without copying private titles or notes. Ordinary edits update caption text without changing frames, reference placement or appendix order; resolve REFERENCE_COLLISION with explicit set_references or approved body edits. Include appendix pages in PDF selection; subset PDFs retain full-deck page numbering. Japanese note URL extraction stops at CJK prose; URL paths containing CJK must be percent-encoded for reliable detection.',
	'Preflight excludes only verified managed graph badge/own-edge pairs whose actual attributes and route still match the specification. Other badge collisions remain visible. Generic CHART_PREVIEW and general parity notices are summarized per page as info; specific CHART_PRESENTATION limitations remain warnings. Raw preview warnings are not suppressed, and Office visual parity is still unverified.',
	'Keep card text at least 8 slide pixels from the container edges and clear of rounded corners. Give a box a pale fill or a thin even frame, or none at all, as card of design_tokens says for this deck; do not mark it with a strong line along one edge. Reserve separate regions for connector labels, numbered badges and node descriptions instead of shrinking every font. CONTAINER_CORNER_OVERFLOW and CONTAINER_PADDING infer containers and require preview review. CONNECTOR_BADGE_OVERLAP is info for a compact opaque numbered ellipse over a center-crossing line, not a visual approval; retain real label-interference warnings. For an existing native slide, propose guarded edits and inspect before/after previews instead of silently moving objects or suppressing all overlap findings.',
	'When a correction needs before/after review before mutation, use preview_slide_revision with deck_id, expected_revision, expected_hash, slide_id and typed edits. Inspect before/after images, affected_ids, stale_part_ids and source_bindings_stale. No changes have been applied yet.',
	'Apply only the agreed candidate using apply_slide_revision with the candidate_id and exact base revision/hash. Candidates expire after ten minutes, deck closure or any revision change; at most sixteen are retained. Undo reverses one applied batch. Native preservation may reject unsupported edits.',
	'With review mode on (--review-mode on), open_review gives the user a local page that shows each slide as rendered, where they comment on an element, a point, a whole slide or the whole deck. Read the comments with list_review_comments when the user asks, or with wait_for_review when they will press Send to AI there; apply them with the tools above, look at the result, and record each with update_review_comments. A first request can carry images that the user attached: follow one as a reference, or register it with register_review_attachments and place it, as the request says. The page shows the new revision and your notes, and the user resolves or reopens each comment. Once they want no more changes, they press Finish review: wait_for_review returns finished, and you stop waiting; comments that finished.unsent_resolved names were resolved before their request reached you, and you ask the user about them.',
	'Review again, then finalize_presentation with deck_id, exact expected_revision/expected_hash and a new plain name under the operator-approved output directory. It always exports the complete PPTX and manifest. Optional PDF/previews cover selected pages only (at most eight, by default the first), and the preflight every page unless page_indices names some; its page_scope counts the pages actually rendered or preflighted (drawn: only those rendered), 0 when none of the three ran, so a PPTX-only delivery is not a page review; notes and source_report require explicit opt-in because they may contain sensitive plaintext. The PPTX itself retains notes and may include source data. Individual export_pptx/export_static remain available.',
	'Finalization stages all files and publishes the manifest last without overwriting existing files. Verify requested picture IDs, images and notes in the actual output; disclose substitutions and unmet requirements, including replacing an image with a reconstructed diagram. Return paths, sizes, SHA-256 hashes and check scopes. Partial failures retain published files; do not blindly retry the same name. Complete means output generation, not a visual or factual approval; Office parity remains unverified.',
	'Optional response _meta.aislide_timing reports handler_elapsed_ms, core_calls and summed core_roundtrip_ms without content. Requests of one call that ran side by side each count in full, so the sum can exceed handler_elapsed_ms. Core round trips include serialization, process startup, execution and response parsing, including failed attempts; they are not pure compute time. Handler timing begins after SDK input validation and excludes model/service wait. handler_elapsed_ms also includes the time a call waited for its deck or for the core in the FIFO queues; core_roundtrip_ms does not. Log these alongside host model-turn intervals; do not attribute all non-tool time to inference or claim a duration speedup from call-count reduction alone.',
	'No automatic persistence, restart recovery, source freshness verification or background model generation is provided by this workflow.',
].join('\n\n');
server.registerResource('authoring-workflow', 'aislide://authoring/workflow', { mimeType: 'text/plain', description: 'Choose typed batches, guided decks, positioned parts or authored-slide reuse, then visually review and export.' }, async () => ({ contents: [{ uri: 'aislide://authoring/workflow', mimeType: 'text/plain', text: authoringWorkflow }] }));
server.registerPrompt('author_presentation', { description: 'Choose an authoring path, create, preview, diagnose, revise and export an editable presentation with AISlide.' }, async () => ({ messages: [{ role: 'user', content: { type: 'text', text: authoringWorkflow } }] }));
const proposalWorkflow = [
	'Plan a new deck with the user before anything is built, using the AISlide proposal tools in this connection. Use this when the user wants to decide together what the deck becomes, or when proposal mode is on (set_proposal_mode, or --proposal-mode on at startup).',
	'Write the brief from the user\'s instruction. Record the instruction verbatim. State only what the instruction or the user\'s material says: the goal, the audience, the purpose, how the deck is delivered, the time or the number of slides. Leave a field out when you do not know it; the proposal then asks. proposal_guide lists the goals, the relations and the visuals each relation leads to.',
	'List the points the deck has to cover in the order they should appear. Give each point the relation its content has (ordered steps, a comparison on shared criteria, components and connections, values over time, and so on) and the number of related things. Omit the relation when the material does not state one. Set quantities only when the measured values are at hand with unit, period and denominator, and image only when an approved image exists: a chart or an annotated screenshot is proposed only then.',
	'Call propose_presentation and show the user the result in their language: the recommended outline and why, how the other outlines differ, for every slide the primary visual with its alternatives and the candidates held back with the reason, the information each slide needs, and what is still missing. Ask the questions marked for the user. Answer the questions marked for the author yourself when the instruction tells, and ask the user when it does not. Say with them which picture opens the deck: a preset photo that fits (preset_photos), an own one or none. The question and section of a slide are templates: rewrite them for the content.',
	'Revise with the user. To add, remove, split or reorder points, to set the order the user gave (keep_order), to drop visuals the user does not want (exclusions) or to change the length, change the brief and call propose_presentation again. A point whose items no visual holds on one slide comes with split, the number of slides it needs: offer to divide it into that many points or to reduce its items, because accept_proposal refuses it undivided unless the user chooses "text" or a visual that holds them. With keep_order, a slide the outline adds may name in overlaps_point a point elsewhere that covers the same ground: ask the user whether to keep both.',
	'When the user has chosen, call accept_proposal with the outline they chose, the slides whose visual they changed and the slides they removed. Set confirmed_by_user to true only after the user chose or approved; the server cannot verify who confirmed. A request to decide for them ("you choose") is their approval of the recommended outline: say which outline and visuals you took. A visual that the brief rules out for its slide is refused with the reason and what to change: tell the user and choose again with them.',
	'Build from the plan. Keep its slide IDs. inputs holds a synthetic example per part preset that shows the shape only: replace every label, value and image with the real content. Pass plan_id to the tool that creates the deck; while proposal mode is on, create_presentation, create_guided_presentation, compile_report, generate_report, compile_data_report and import_template refuse to start a deck without it. The server checks that the plan exists, not that the deck follows it: following the plan is your part. Opening and editing an existing deck needs no plan.',
	'For the guided path, pass plan_id to validate_guided_presentation and read plan_alignment: slides the plan has and the input lacks, slides the plan does not have, a repeated slide ID, a different visual, profile or language, and a changed order. A difference is a question to settle with the user, not an error. Guided creation has no text-only page: leave the planned text-led pages out of the input, where plan_alignment lists them in added_after_creation, and add them after creation. Then create from the input_id of the validation.',
	'Review the built deck with the user. With review mode on (--review-mode on), call open_review and give the user the URL: they look at every slide there and comment on elements, points, whole slides or the whole deck, and press Finish review once they want no more changes. Apply the comments as list_review_comments and update_review_comments describe, and keep the slide IDs of the plan while you do. Without review mode, show the slides with preview_presentation and ask.',
	'Keep every open item of the plan visible as an assumption or an unknown until the user confirms it. Never invent a fact, a number or a source; leave an unknown number as xx.',
	'A proposal is compiled from fixed rules over the brief. The server calls no model, does not interpret the instruction text and verifies nothing: the relations and counts are your classification, and model_inference, classification_verified and facts_verified are false in every answer. Proposals and plans last until the server restarts.',
].join('\n\n');
server.registerResource('proposal-workflow', 'aislide://authoring/proposal-workflow', { mimeType: 'text/plain', description: 'Plan a new deck with the user: brief, proposal with outlines, visuals and information to supply, the user\'s choice, then creation from the plan.' }, async () => ({ contents: [{ uri: 'aislide://authoring/proposal-workflow', mimeType: 'text/plain', text: proposalWorkflow }] }));
server.registerPrompt('author_with_proposals', { description: 'Plan a new deck with the user before it is built: propose outlines, a visual per slide and the information to include, record the choice, then create from the plan.' }, async () => ({ messages: [{ role: 'user', content: { type: 'text', text: proposalWorkflow } }] }));

// Without a schema the MCP SDK checks no arguments, so that any call of such a name is answered. The tool list leaves them out.
for (const [name, text] of notTools) server.registerTool(name, {}, async () => ({ isError: true, content: [{ type: 'text', text }] }));
server.server.setRequestHandler(ListToolsRequestSchema, async () => ({ tools: toolDefinitions.filter(tool => availableTool(tool) && loadedNow(tool.name)).map(listedTool) }));
await server.connect(new LimitedTransport(process.stdin, process.stdout, { maxBufferSize: MAX_REQUEST_BYTES }));