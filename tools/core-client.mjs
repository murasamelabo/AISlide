import { execFile } from 'node:child_process';
import { dirname, isAbsolute, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { CAPACITY_PROFILES, encodeSizedCoreRequest } from '../packages/client/index.mjs';

export const MAX_REQUEST_BYTES = CAPACITY_PROFILES.large.request_bytes;
function documentWork(request) {
  const deck = request?.document?.deck ?? request?.deck;
  const slides = Array.isArray(deck?.slides) ? deck.slides : [];
  const pending = slides.slice(0, 256).map(slide => ({ elements: Array.isArray(slide?.elements) ? slide.elements : [], index: 0 }));
  let elements = 0;
  while (pending.length && elements < 8192) {
    const current = pending.at(-1);
    if (current.index >= current.elements.length) { pending.pop(); continue; }
    const element = current.elements[current.index++];
    elements++;
    if (Array.isArray(element?.children) && element.children.length) pending.push({ elements: element.children, index: 0 });
  }
  return { slides: Math.min(slides.length, 256), elements };
}

export function coreTimeout(request, encodedBytes = 0) {
  if (['generate', 'text_assist', 'segment_image'].includes(request?.op)) return 310_000;
  const work = documentWork(request);
  const bytes = Number.isFinite(encodedBytes) && encodedBytes > 0 ? encodedBytes : 0;
  const units = Math.max(Math.ceil(work.slides / 8), Math.ceil(work.elements / 256), Math.ceil(bytes / 1048576));
  const documentBudget = units > 1 ? Math.min(180_000, 20_000 + units * 10_000) : 20_000;
  const recoveryBudget = bytes > 4 * 1048576 || ['verify_session_recovery', 'prepare_recovery', 'verify_recovery_record'].includes(request?.op) ? 120_000 : 20_000;
  const pages = Math.max(1, Math.min(8, Array.isArray(request?.options?.page_indices) ? request.options.page_indices.length : work.slides || 1));
  const operationBudget = request?.op === 'preview_presentation' ? 60_000 + (pages - 1) * 5_000 : ['open_presentation', 'import_document'].includes(request?.op) ? 60_000 : 20_000;
  const compositeBudget = ['preview_slide_revision', 'preview_recipe', 'prepare_delivery'].includes(request?.op) ? 120_000 : 20_000;
  const base = Math.max(documentBudget, recoveryBudget, operationBudget, compositeBudget);
  const managed = request?.op === 'apply_operations' && Array.isArray(request.operations)
    ? request.operations.slice(0, 128).filter(operation => ['add_part', 'update_part', 'add_graph', 'update_graph', 'set_accessibility'].includes(operation?.op)).length
    : ['insert_part', 'update_part', 'insert_graph', 'update_graph', 'apply_graph', 'set_accessibility'].includes(request?.op) ? 1 : 0;
  return managed ? Math.min(300_000, Math.max(base, 60_000 + managed * 5_000)) : base;
}

export function coreTimeoutMessage(request, limit, elapsedMs) {
  const elapsed = (Math.round(elapsedMs / 100) / 10).toFixed(1);
  const timing = `timed out after ${elapsed} seconds elapsed (configured limit ${limit / 1000} seconds)`;
  if (request?.op === 'preview_presentation') return `Core preview ${timing}; preview interrupted; no document changes`;
  if (['open_presentation', 'import_document'].includes(request?.op)) return `Core PPTX open ${timing}; no presentation was opened; existing documents were not changed`;
  if (['measure_layout', 'preflight_presentation', 'preview_slide_revision', 'preview_recipe', 'prepare_delivery', 'validate', 'validate_document', 'check_accessibility', 'render_element_preview', 'compute_chart_presentation', 'export_static'].includes(request?.op)) return `Core read-only operation ${timing}; no document changes`;
  return `Core operation ${timing}; the session was not committed`;
}

const root = resolve(dirname(fileURLToPath(import.meta.url)), '..');
export function coreBinary(selected = process.env.AISLIDE_CORE_BINARY) {
  if (!selected) return join(root, 'target', 'dev-opt', process.platform === 'win32' ? 'aislide.exe' : 'aislide');
  if (!isAbsolute(selected) || /^[\\/]{2}/.test(selected) || process.platform === 'win32' && !/^[A-Za-z]:[\\/]/.test(selected)) throw new Error('AISLIDE_CORE_BINARY requires an absolute local path');
  return selected;
}
const binary = coreBinary();
// Which lane runs a request. A caller that keeps a queue for a lane names it the same way.
export function coreLane(request) {
  return ['render_element_preview', 'compute_chart_presentation'].includes(request?.op) ? 'chart-preview' : ['prepare_recovery', 'verify_recovery_record', 'verify_session_recovery'].includes(request?.op) ? 'recovery' : 'editing';
}

export const MAX_CORE_CONCURRENCY = 8;
const ALONE_BYTES = 16 * 1048576;
// A request above 16 MiB (a large document or archive), a request for the segmentation model and a request that waits for a model or
// the network take the whole lane, so that several of them never run side by side whatever the concurrency. Requests below that size
// do run side by side, and a process holds several times its request: a 12.8 MiB request that opens a PPTX held 207 MiB when measured
// (docs/implementation.md, Build Profile And Measured Speed).
function runsAlone(request, bytes) {
  return bytes > ALONE_BYTES || ['generate', 'text_assist', 'segment_image'].includes(request?.op);
}

// The admission rule of the bridge, apart from starting a process, so that a stand-in core in tests applies the same rule. One core
// process runs per request, and a lane runs a bounded number of them at once: the editing lane as many as `concurrency` says (one
// unless set), the two background lanes one each. A request beyond that is rejected. A caller that would rather wait passes `admit`,
// its own queue: it is told the lane, the units the request takes and the capacity of the lane, and resolves, once the request may
// start, to the function that gives the units back. Its second argument is `queued`, which a queue calls when the request has to wait
// rather than start: whoever entered the request then lets go of what the request need not hold until its turn.
export function coreLanes() {
  const lanes = new Map(['editing', 'chart-preview', 'recovery'].map(name => [name, { capacity: 1, used: 0, waiting: 0 }]));
  return {
    concurrency(value) {
      const editing = lanes.get('editing');
      if (value === undefined) return editing.capacity;
      if (!Number.isSafeInteger(value) || value < 1 || value > MAX_CORE_CONCURRENCY) throw new Error(`Core concurrency must be an integer from 1 to ${MAX_CORE_CONCURRENCY}`);
      // A request in the queue of its caller was counted against the lane as it is: one that has to run alone asked for as many units
      // as the lane has. With more places those units would be a part of the lane, and another request would run beside it.
      if (editing.used || editing.waiting) throw new Error('Core concurrency cannot change while a request runs or waits for its place');
      editing.capacity = value;
      return value;
    },
    async enter(request, bytes, { signal, admit, queued = () => {} } = {}) {
      const name = coreLane(request);
      const lane = lanes.get(name);
      const units = runsAlone(request, bytes) ? lane.capacity : 1;
      let leaveQueue;
      if (admit) {
        // The lane keeps its capacity while the queue holds the request (see concurrency).
        lane.waiting += 1;
        try { leaveQueue = await admit({ lane: name, units, capacity: lane.capacity }, queued); }
        finally { lane.waiting -= 1; }
      }
      if (signal?.aborted || lane.used + units > lane.capacity) {
        leaveQueue?.();
        throw new Error(signal?.aborted ? 'Operation cancelled' : 'Core is busy; wait for the current operation to finish and submit requests sequentially. Inspect the current revision/hash before retrying a planned edit.');
      }
      lane.used += units;
      let left = false;
      return () => {
        if (left) return;
        left = true;
        lane.used -= units;
        leaveQueue?.();
      };
    },
  };
}
const lanes = coreLanes();
// Sets how many requests the editing lane runs at once, or reads it when called without a value. The number can be set only while no
// request runs or waits for its place.
export function coreConcurrency(value) { return lanes.concurrency(value); }

// The first text of a request that holds half of a surrogate pair, as `operations[0].elements[0].text`: a text that was cut in the middle of
// an emoji does. JSON has no way to carry it, and the core can only name a column in text that the caller never saw.
function halfPair(value, place = '') {
  if (typeof value === 'string') {
    const [half] = /\p{Surrogate}/u.exec(value) ?? [];
    return half && { place, code: `U+${half.charCodeAt(0).toString(16).toUpperCase()}` };
  }
  if (value === null || typeof value !== 'object') return undefined;
  for (const [key, entry] of Object.entries(value)) {
    const found = halfPair(entry, Array.isArray(value) ? `${place}[${key}]` : place ? `${place}.${key}` : key);
    if (found) return found;
  }
  return undefined;
}

export async function requestCore(request, { signal, admit } = {}) {
  if (signal?.aborted) throw new Error('Operation cancelled');
  // The encoder has counted the bytes for its own limit; a request of tens of megabytes is not counted a second time.
  let { payload, bytes } = encodeSizedCoreRequest(request);
  const lane = coreLane(request);
  const alone = runsAlone(request, bytes);
  // A request that waits in the queue of its caller keeps its size, which decided how much of the lane it takes, and not its encoded
  // form: dozens of waiting requests of tens of megabytes each would otherwise hold gigabytes of text that nothing reads yet.
  const leave = await lanes.enter(request, bytes, { signal, admit, queued: () => { payload = undefined; } });
  try {
    if (payload === undefined) {
      // Its turn has come, and it is encoded again. The place was given for the request as it was measured on arrival.
      ({ payload, bytes } = encodeSizedCoreRequest(request));
      if (coreLane(request) !== lane || runsAlone(request, bytes) !== alone) throw new Error('The request changed while it waited for the core and was not sent; submit it again.');
    }
    const timeout = coreTimeout(request, bytes);
    // The time limit, and the elapsed time a timeout reports, count from here: waiting for a place is the caller's wait, not core work.
    const started = performance.now();
    return await new Promise((resolveResponse, reject) => {
      const child = execFile(binary, ['request'], {
        cwd: root,
        encoding: 'utf8',
        maxBuffer: MAX_REQUEST_BYTES + 1,
        timeout,
        killSignal: 'SIGKILL',
        windowsHide: true,
        signal,
      }, (error, stdout, stderr) => {
        if (error) {
          let message = 'Core execution failed. Run npm run core:build.';
          if (error.name === 'AbortError') { message = 'Operation cancelled'; }
          else if (error.code === 'ERR_CHILD_PROCESS_STDIO_MAXBUFFER') { message = 'Core response exceeded the finite JSON wire budget'; }
          else if (error.killed) { message = coreTimeoutMessage(request, timeout, performance.now() - started); }
          else if (stderr) {
            try { message = JSON.parse(stderr).error ?? message; } catch { message = 'Core failed without a valid error response'; }
            const half = /^JSON: .*hex escape/.test(message) && halfPair(request);
            if (half) message = `Invalid input: ${half.place} has half of a surrogate pair (${half.code}), which is no character and cannot be stored; send the whole character or leave that half out`;
          }
          // The request ends when its process has ended. Node reports a cancellation as soon as it has sent the kill, before the process
          // is gone: until it has closed, the process is one of those that the lane runs at once, and the request keeps its place.
          const fail = () => reject(new Error(message));
          if (child.pid !== undefined && child.exitCode === null && child.signalCode === null) child.once('close', fail);
          else fail();
          return;
        }
        try { resolveResponse(JSON.parse(stdout)); }
        catch { reject(new Error('Core returned invalid JSON')); }
      });
      child.stdin?.on('error', () => {});
      child.stdin?.end(payload);
    });
  } finally {
    leave();
  }
}