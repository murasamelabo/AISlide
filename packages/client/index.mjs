export const CAPACITY_PROFILES = Object.freeze({
  legacy: Object.freeze({ slides: 32, elements_per_slide: 256, elements_total: 2048, group_depth: 8, document_bytes: 2097152, request_bytes: 4194304, archive_bytes: 3144704, image_encoded_bytes: 3145728, unique_images: 128, raster_work_bytes: 67108864, json_nodes: 250000, json_depth: 64 }),
  standard: Object.freeze({ slides: 128, elements_per_slide: 256, elements_total: 8192, group_depth: 8, document_bytes: 8388608, request_bytes: 16777216, archive_bytes: 8388608, image_encoded_bytes: 6291456, unique_images: 128, raster_work_bytes: 134217728, json_nodes: 250000, json_depth: 64 }),
  large: Object.freeze({ slides: 256, elements_per_slide: 256, elements_total: 8192, group_depth: 8, document_bytes: 33554432, request_bytes: 100663296, archive_bytes: 16777216, image_encoded_bytes: 16777216, unique_images: 256, raster_work_bytes: 268435456, json_nodes: 250000, json_depth: 64 }),
});

function capacityProfile(profile = 'large') {
  if (!['legacy', 'standard', 'large'].includes(profile)) throw new Error('Unknown capacity profile');
  return profile;
}

function withProfile(request, profile) {
  return profile === 'large' && request.capacity_profile === undefined ? request : { ...request, capacity_profile: profile };
}

// The UTF-8 length of a text. Node counts it without making the bytes; a browser has no such call and encodes the text to count it.
const utf8Length = typeof globalThis.Buffer?.byteLength === 'function'
  ? text => globalThis.Buffer.byteLength(text, 'utf8')
  : text => new TextEncoder().encode(text).length;

export function encodeCoreRequest(request) { return encodeSizedCoreRequest(request).payload; }

// The encoded request with its UTF-8 length, for a transport that needs both: counting a request of tens of megabytes again takes
// milliseconds.
export function encodeSizedCoreRequest(request) {
  const profile = capacityProfile(request?.capacity_profile);
  const limits = CAPACITY_PROFILES[profile];
  let nodes = 0;
  let characters = 0;
  const visit = (value, depth) => {
    if (++nodes > limits.json_nodes || depth > limits.json_depth) throw new Error('JSON node/depth limit');
    if (typeof value === 'string') characters += value.length;
    if (characters > limits.request_bytes) throw new Error('Request exceeds capacity byte limit');
    if (value && typeof value === 'object') {
      if (Array.isArray(value) && value.length > limits.json_nodes - nodes) throw new Error('JSON node limit');
      for (const key of Object.keys(value)) { characters += key.length; visit(value[key], depth + 1); }
    }
  };
  visit(request, 0);
  const payload = JSON.stringify(request);
  const bytes = payload ? utf8Length(payload) : 0;
  if (!payload || bytes > limits.request_bytes) throw new Error('Request exceeds capacity byte limit');
  return { payload, bytes };
}

// The UTF-8 length of each Undo or Redo receipt as JSON, counted once: a receipt does not change while a session keeps it.
const receiptBytes = new WeakMap();
function receiptLength(receipt) {
  // As an entry of an array, which is how a history holds it: the brackets are not its own.
  const measure = () => utf8Length(JSON.stringify([receipt])) - 2;
  if (receipt === null || typeof receipt !== 'object') return measure();
  let bytes = receiptBytes.get(receipt);
  if (bytes === undefined) {
    bytes = measure();
    receiptBytes.set(receipt, bytes);
  }
  return bytes;
}

// The operations that give a whole deck another look. Their answers say what it leaves without room.
const REDESIGNS = new Set(['update_design', 'apply_theme', 'set_master_theme', 'apply_design_preset']);

// What an answer says beside the document. The edit has been made by then, so what cannot be read of it must not reject that: an accessor, which
// a transport of its own can give, counts as nothing said and is not run.
const said = (answer, key) => Object.getOwnPropertyDescriptor(answer, key)?.value;

// The colors of the default theme of the core (`Theme::default` in crates/aislide-core/src/design.rs), for a deck without a design and for a
// color that a theme lacks.
export const defaultThemeColors = Object.freeze({ dk1: '202525', lt1: 'FFFFFF', dk2: '586563', lt2: 'EDF3F0', accent1: '087F73', accent2: 'CF5847', accent3: '416CA5', accent4: 'C68B19', accent5: '677C54', accent6: '9A506B', hlink: '0066CC', folHlink: '734C8C' });

function luminance(color) {
  const [red, green, blue] = [0, 2, 4].map(at => parseInt(color.slice(at, at + 2), 16) / 255).map(value => value <= 0.04045 ? value / 12.92 : ((value + 0.055) / 1.055) ** 2.4);
  return red * 0.2126 + green * 0.7152 + blue * 0.0722;
}

// The WCAG contrast of two colors of six digits, as the core has it (`contrast_ratio` in review.rs).
export function contrastRatio(first, second) {
  const [darker, lighter] = [luminance(first), luminance(second)].sort((left, right) => left - right);
  return (lighter + 0.05) / (darker + 0.05);
}

// What the core draws a slide with (`layout_or_first`, `master_of`, `slide_theme` and `slide_background` in design.rs): the layout that the
// slide names, or the first one, with its master, the theme of that master or else of the design, and the background that the slide shows.
export function slideDesign(design, slide) {
  const layout = design?.layouts.find(({ id }) => id === slide?.layout_id) ?? design?.layouts[0];
  const master = design?.masters.find(({ id }) => id === layout?.master_id);
  const inherited = slide?.inherit_background ? layout?.background ?? master?.background : undefined;
  return { layout, master, theme: master?.theme ?? design?.theme, background: inherited ?? slide?.background };
}

// The beginning of a text for a summary.
function excerpt(text) {
  const characters = Array.from(text);
  return characters.length ? { text_preview: characters.slice(0, 160).join(''), text_truncated: characters.length > 160 } : {};
}

// The comments of a slide as a summary lists them, each thread before its replies: the modern ones and those that a file holds in the old form.
function slideComments(review) {
  const { comments = [], modern_threads } = review ?? {};
  const words = body => body.map(({ runs }) => runs.map(({ text }) => text).join('')).join('\n');
  const modern = (modern_threads ?? []).flatMap(thread => [thread, ...thread.replies].map(({ id, author, status, body }) => ({ id, format: 'modern', parent_id: id === thread.id ? null : thread.id, author: author.name, status, ...excerpt(words(body)) })));
  return [...modern, ...comments.map(({ id, parent_id = null, author, resolved, text }) => ({ id, format: 'legacy', parent_id, author, status: resolved ? 'resolved' : 'active', ...excerpt(text) }))];
}

export class AislideClient {
  #transport;
  #profile;
  #copyResults;
  // copyResults: false makes the sessions of this client answer a change with their own document instead of a copy (DocumentSession).
  constructor(transport, options = {}) {
    if (typeof transport !== 'function') throw new TypeError('A core request transport is required');
    this.#transport = transport;
    this.#profile = capacityProfile(options.capacityProfile);
    this.#copyResults = options.copyResults !== false;
  }
  #options(options) { return { ...options, capacityProfile: capacityProfile(options?.capacityProfile === undefined ? this.#profile : options.capacityProfile), copyResults: this.#copyResults }; }
  async request(request, options) {
    if (options?.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    const selected = options?.capacityProfile === undefined ? (request.capacity_profile === undefined ? this.#profile : request.capacity_profile) : options.capacityProfile;
    const result = await this.#transport(withProfile(request, capacityProfile(selected)), options);
    if (options?.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    return result;
  }
  authoringCapabilities(options) { return this.request({ op: 'authoring_capabilities' }, options); }
  previewInteractive(input, options) { return this.request({ ...input, op: 'preview_interactive' }, options); }
  compileInteractive(input, options) { return this.request({ ...input, op: 'compile_interactive' }, options); }
  powerpointAddinManifest(runtimeUrl, options) { return this.request({ op: 'powerpoint_addin_manifest', runtime_url: runtimeUrl }, options); }
  computeChartPresentation(input, options) { return this.request({ ...input, op: 'compute_chart_presentation' }, options); }
  renderElementPreview(element, theme, options) { return this.request({ op: 'render_element_preview', element, theme }, options); }
  textAssist(input, options) { return this.request({ op: 'text_assist', input }, options); }
  segmentationStatus(options) { return this.request({ op: 'segmentation_status' }, options); }
  segmentImage(input, options) { return this.request({ ...input, op: 'segment_image' }, options); }
  importProofingDictionary(input, options) { return this.request({ ...input, op: 'import_proofing_dictionary' }, options); }
  proofText(input, options) { return this.request({ ...input, op: 'proof_text' }, options); }
  inspectFont(base64, options) { return this.request({ op: 'inspect_font', base64 }, options); }
  inspectPptxFonts(base64, options) { return this.request({ op: 'inspect_pptx_fonts', base64 }, options); }
  inspectMasterSource(input, options) { return this.request({ ...input, op: 'inspect_master_source' }, options); }
  capacityProfiles(options) { return this.request({ op: 'capacity_profiles' }, options); }
  async verifyRecovery(document, options) {
    const verified = structuredClone(await this.request({ op: 'verify_recovery', document }, options));
    const pending = [verified];
    while (pending.length) {
      const value = pending.pop();
      if (value !== null && typeof value === 'object') { Object.freeze(value); pending.push(...Object.values(value)); }
    }
    return verified;
  }
  async recoverPresentation(document, options) {
    return new DocumentSession(this.#transport, await this.verifyRecovery(document, options), this.#options(options));
  }
  verifySessionRecovery(envelope, options) { return this.request({ op: 'verify_session_recovery', envelope, capacity_profile: envelope.capacity_profile }, options); }
  recoverSession(envelope, options) { return DocumentSession.recover(this.#transport, envelope, { ...options, copyResults: this.#copyResults }); }
  formatTextElement(input, options) { return this.request({ ...input, op: 'format_text_element' }, options); }
  replaceElementText(input, options) { return this.request({ ...input, op: 'replace_element_text' }, options); }
  setTableCellText(input, options) { return this.request({ ...input, op: 'set_table_cell_text' }, options); }
  editVector(input, options) { return this.request({ ...input, op: 'edit_vector' }, options); }
  searchText(deck, input, options) { return this.request({ op: 'search_text', deck, options: input }, options); }
  editImage(input, options) { return this.request({ ...input, op: 'edit_image' }, options); }
  inspectTemplate(input, options) { return this.request({ ...input, op: 'inspect_template' }, options); }
  async importTemplate(id, input, options) {
    const { document, warnings } = await this.request({ ...input, op: 'import_template', id, include_warnings: true }, options);
    return new DocumentSession(this.#transport, document, { ...this.#options(options), importWarnings: warnings });
  }
  ingest(input, options) { return this.request({ op: 'ingest', input }, options); }
  dataReport(source, mapping, options) { return this.request({ op: 'data_report', source, mapping }, options); }
  designDefaults(options) { return this.request({ op: 'design_defaults' }, options); }
  designCapabilities(options) { return this.request({ op: 'design_capabilities' }, options); }
  designPresets(options) { return this.request({ op: 'design_presets' }, options); }
  presetPhotos(options) { return this.request({ op: 'preset_photos' }, options); }
  designTokens(deck, options) { return this.request({ op: 'design_tokens', deck }, options); }
  componentStyles(deck, profile, options) { return this.request({ op: 'component_styles', deck, profile }, options); }
  objectCatalog(options) { return this.request({ op: 'object_catalog' }, options); }
  partCatalog(options) { return this.request({ op: 'part_catalog' }, options); }
  recipeCatalog(options) { return this.request({ op: 'recipe_catalog' }, options); }
  recommendRecipes(intent, options) { return this.request({ op: 'recommend_recipes', intent }, options); }
  layoutPatterns(options) { return this.request({ op: 'layout_patterns' }, options); }
  resolveLayoutPattern(input, options) { return this.request({ ...input, op: 'resolve_layout_pattern' }, options); }
  rankLayoutPatterns(input, options) { return this.request({ ...input, op: 'rank_layout_patterns' }, options); }
  partAspect(spec, options) { return this.request({ op: 'part_aspect', spec }, options); }
  bestPracticeProfiles(options) { return this.request({ op: 'best_practice_profiles' }, options); }
  bestPracticeGuide(profileId, options) { return this.request({ op: 'best_practice_guide', profile_id: profileId }, options); }
  validateGuidedPresentation(input, options) { return this.request({ op: 'validate_guided_presentation', input }, options); }
  async createGuidedPresentation(id, input, options) {
    if (options?.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    const result = await this.request({ op: 'create_guided_presentation', id, input }, options);
    if (options?.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    return { session: new DocumentSession(this.#transport, result.document, this.#options(options)), validation: result.validation, profile_id: result.profile_id, model_inference: result.model_inference };
  }
  proposalGuide(options) { return this.request({ op: 'proposal_guide' }, options); }
  proposePresentation(brief, options) { return this.request({ op: 'propose_presentation', brief }, options); }
  acceptProposal(brief, selection, options) { return this.request({ op: 'accept_proposal', brief, selection }, options); }
  proposalAlignment(brief, selection, input, options) { return this.request({ op: 'proposal_alignment', brief, selection, input }, options); }
  graphCatalog(options) { return this.request({ op: 'graph_catalog' }, options); }
  architectureIcons(options) { return this.request({ op: 'architecture_icons' }, options); }
  architectureIconAssets(ids, options) { return this.request({ op: 'architecture_icon_assets', ids }, options); }
  createGraphIcon(input, options) { return this.request({ ...input, op: 'create_graph_icon' }, options); }
  createGraph(input, options) { return this.request({ ...input, op: 'create_graph' }, options); }
  transformGraph(spec, operations, { theme, layout, ...options } = {}) { return this.request({ op: 'transform_graph', spec, operations, ...(theme && { theme }), ...(layout && { layout }) }, options); }
  layoutGraph(input, { theme, ...options } = {}) { return this.request({ op: 'layout_graph', input, ...(theme && { theme }) }, options); }
  createPart(input, options) { return this.request({ ...input, op: 'create_part' }, options); }
  createObject(input, options) { return this.request({ ...input, op: 'create_object' }, options); }
  createAsset(input, options) { return this.request({ ...input, op: 'create_asset' }, options); }
  async createPresentation(id, title = 'Untitled presentation', options) {
    const document = await this.request({ op: 'create_presentation', id, title, ...(options?.setup ? { setup: options.setup } : {}) }, options);
    return new DocumentSession(this.#transport, document, this.#options(options));
  }
  // A report as a new session, with what else the core says about it.
  async #reported(request, options) {
    const { document, ...answer } = await this.request(request, options);
    return { session: new DocumentSession(this.#transport, document, this.#options(options)), ...answer };
  }
  createReport(id, report, { setup, ...options } = {}) { return this.#reported({ op: 'compile', id, report, ...(setup && { options: setup }) }, options); }
  createDataReport(id, source, mapping, { setup, ...options } = {}) { return this.#reported({ op: 'data_report', id, source, mapping, ...(setup && { options: setup }) }, options); }
  generateReport(id, input, options) { return this.#reported({ op: 'generate', id, input }, options); }
  async openPresentation(id, base64, options) {
    const result = await this.request({ op: 'open_presentation', id, base64 }, options);
    return { session: new DocumentSession(this.#transport, result.document, this.#options(options)), warnings: result.warnings, format: result.format };
  }
  async createDocument(input, options) {
    const document = await this.request({ ...input, op: 'new_document' }, options);
    return new DocumentSession(this.#transport, document, this.#options(options));
  }
}

export class DocumentSession {
  #request;
  #document;
  #past = [];
  #future = [];
  #busy = false;
  #queue = [];
  #queueTimeoutMs = 0;
  #maxQueueSize = 32;
  #fieldWarnings = [];
  #importWarnings = [];
  #graphDiagnostics = null;
  #renderWarnings = null;
  #removedElements = null;
  #droppedReview = null;
  #textReplace = null;
  #referencePublication = null;
  #profile;
  #historyBoundary = null;
  #copyResults = true;
  // copyResults: false makes a method that changes the document resolve to the session's own document (see `view`) instead of a copy
  // of it: for a caller that only reads what comes back, such as a server that reports the new revision and hash.
  // importWarnings: what importTemplate has to say of the file that the document was made from.
  constructor(transport, document, options = {}) {
    this.#copyResults = options.copyResults !== false;
    this.#profile = capacityProfile(options.capacityProfile);
    this.#queueTimeoutMs = Number.isInteger(options.queueTimeoutMs) && options.queueTimeoutMs > 0 ? options.queueTimeoutMs : 0;
    this.#maxQueueSize = Number.isInteger(options.maxQueueSize) && options.maxQueueSize > 0 ? options.maxQueueSize : 32;
    this.#importWarnings = [...options.importWarnings ?? []];
    // The session decides which capacity profile holds, whatever the input of a method names.
    this.#request = (request, requestOptions, profile = this.#profile) => transport(withProfile(request, profile), requestOptions);
    this.#document = structuredClone(document);
  }
  static async recover(transport, envelope, { copyResults, ...options } = {}) {
    const client = new AislideClient(transport);
    const verified = await client.verifySessionRecovery(envelope, options);
    if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    const session = new DocumentSession(transport, verified.document, { capacityProfile: verified.capacity_profile, copyResults });
    session.#past = structuredClone(verified.past);
    session.#future = structuredClone(verified.future);
    session.#historyBoundary = verified.history_boundary;
    return session;
  }
  get capacityProfile() { return this.#profile; }
  get historyBoundary() { return this.#historyBoundary; }
  // The envelope over the session's own document and receipts, for a request, which only encodes it.
  #envelope() {
    return { format: 'aislide.session', version: 4, capacity_profile: this.#profile, document: this.#document,
      past: this.#past, future: this.#future, history_boundary: this.#historyBoundary };
  }
  get recoveryEnvelope() { return structuredClone(this.#envelope()); }
  setCapacityProfile(profile, options = {}) {
    capacityProfile(profile);
    return this.#run(async () => {
      const envelope = { ...this.#envelope(), capacity_profile: profile };
      await this.#request({ op: 'verify_session_recovery', capacity_profile: profile, envelope }, { signal: options.signal }, profile);
      if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
      this.#profile = profile;
      return this.#result();
    }, options);
  }
  get document() { return structuredClone(this.#document); }
  // The document as the session holds it, not a copy: for a caller that only reads it or hands it on to the core, since a copy of a
  // deck with pictures takes tens of milliseconds. It must not be changed. It stays as it is when the session moves on: a change
  // replaces the document of the session and leaves this one alone.
  get view() { return this.#document; }
  #result() { return this.#copyResults ? this.document : this.#document; }
  get revision() { return this.#document.revision; }
  get hash() { return this.#document.hash; }
  get slideCount() { return this.#document.deck.slides.length; }
  get canUndo() { return this.#past.length > 0; }
  get canRedo() { return this.#future.length > 0; }
  get busy() { return this.#busy; }
  get fieldWarnings() { return [...this.#fieldWarnings]; }
  get importWarnings() { return [...this.#importWarnings]; }
  get graphDiagnostics() { return structuredClone(this.#graphDiagnostics); }
  get renderWarnings() { return structuredClone(this.#renderWarnings); }
  get removedElements() { return structuredClone(this.#removedElements); }
  get droppedReview() { return structuredClone(this.#droppedReview); }
  get textReplace() { return structuredClone(this.#textReplace); }
  get referencePublication() { return structuredClone(this.#referencePublication); }

  getSummary({ offset = 0, limit = 16, slideId } = {}) {
    if (!Number.isSafeInteger(offset) || offset < 0 || !Number.isInteger(limit) || limit < 0 || limit > 32) throw new Error('Summary requires a nonnegative offset and limit 0..32');
    const { id, revision, hash, deck } = this.#document;
    const summary = { document_id: id, revision, hash, title: deck.title, width: deck.width, height: deck.height, slide_count: deck.slides.length,
      capacity_profile: this.#profile, can_undo: this.canUndo, can_redo: this.canRedo, busy: this.#busy,
      masters: (deck.design?.masters ?? []).map(({ id, name }) => ({ id, name })),
      layouts: (deck.design?.layouts ?? []).map(({ id, name, master_id, source_id }) => ({ id, name, master_id, ...(source_id === undefined ? {} : { source_id }) })) };
    if (slideId === undefined) return { ...summary, slides: deck.slides.slice(offset, offset + limit).map(slide => ({ id: slide.id, title: slide.title, element_count: slide.elements.length, has_notes: Boolean(slide.notes),
      open_comments: slideComments(slide.review).filter(({ parent_id, status }) => parent_id === null && status === 'active').length })),
      next_offset: limit > 0 && offset + limit < deck.slides.length ? offset + limit : null };
    const slide = deck.slides.find(value => value.id === slideId);
    if (!slide) throw new Error('Unknown slide ID');
    const stack = slide.elements.map(element => ({ element, parent_id: null })).reverse();
    const elements = [];
    let count = 0;
    while (stack.length > 0) {
      const { element, parent_id } = stack.pop();
      if (count >= offset && elements.length < limit) {
        elements.push({ id: element.id, type: element.type, parent_id, frame: { x: element.x, y: element.y, width: element.width, height: element.height },
          ...excerpt(typeof element.text === 'string' ? element.text : ''),
          ...(element.type === 'group' ? { child_count: element.children.length } : {}) });
      }
      count += 1;
      if (element.type === 'group') for (let index = element.children.length - 1; index >= 0; index -= 1) stack.push({ element: element.children[index], parent_id: element.id });
    }
    const comments = slideComments(slide.review);
    return { ...summary, slides: [], slide_id: slide.id, element_count: count, elements, comment_count: comments.length, comments: comments.slice(offset, offset + limit),
      next_offset: limit > 0 && offset + limit < Math.max(count, comments.length) ? offset + limit : null };
  }

  // A history keeps at most 30 receipts and 4 MiB of JSON: its brackets, its receipts and a comma between each two of them. The size
  // is added up from the size of each receipt, which is counted once, instead of encoding the whole history at every change.
  #retain(history, receipt) {
    if (!receipt) return;
    history.push(receipt);
    let bytes = 2 + history.length - 1;
    for (const kept of history) bytes += receiptLength(kept);
    while (history.length > 30 || bytes > 4 * 1024 * 1024) {
      bytes -= receiptLength(history.shift()) + (history.length ? 1 : 0);
      this.#historyBoundary = 'history_limit';
    }
  }
  async #run(action, { signal, queueTimeoutMs } = {}) {
    if (signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    const timeout = queueTimeoutMs ?? this.#queueTimeoutMs;
    if (this.#busy) {
      if (timeout <= 0 || this.#queue.length >= this.#maxQueueSize) throw new Error('Document is busy');
      await new Promise((resolve, reject) => {
        const entry = {
          wake: () => {
            cleanup();
            resolve();
          },
        };
        const remove = () => {
          const idx = this.#queue.indexOf(entry);
          if (idx >= 0) this.#queue.splice(idx, 1);
        };
        const onAbort = () => {
          cleanup();
          remove();
          reject(new DOMException('Operation cancelled', 'AbortError'));
        };
        const timer = setTimeout(() => {
          cleanup();
          remove();
          reject(new Error('Document is busy'));
        }, timeout);
        timer.unref?.();
        const cleanup = () => {
          clearTimeout(timer);
          signal?.removeEventListener('abort', onAbort);
        };
        signal?.addEventListener('abort', onAbort, { once: true });
        this.#queue.push(entry);
      });
      if (signal?.aborted) {
        this.#releaseQueue();
        throw new DOMException('Operation cancelled', 'AbortError');
      }
    } else {
      this.#busy = true;
    }
    try { return await action(); } finally { this.#releaseQueue(); }
  }
  #releaseQueue() {
    const next = this.#queue.shift();
    if (next) {
      next.wake();
    } else {
      this.#busy = false;
    }
  }
  async transact(operations, options = {}) {
    return this.#run(() => this.#commit(operations, options), options);
  }
  applyOperations(operations, options) { return this.#guardedAuthor('apply_operations', { operations }, options); }
  addElements(slideId, elements, options) { return this.applyOperations([{ op: 'add_elements', slide_id: slideId, elements }], options); }
  setFrames(slideId, frames, options) { return this.applyOperations(frames.map(({ id, frame }) => ({ op: 'set_frame', slide_id: slideId, id, frame })), options); }
  setTextStyle(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_text_style', slide_id: slideId }], options); }
  setTextPadding(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_text_padding', slide_id: slideId }], options); }
  setRichText(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_rich_text', slide_id: slideId }], options); }
  composeSlide(slideId, input, options) { return this.applyOperations([{ ...input, op: 'compose_slide', slide_id: slideId }], options); }
  setSlideBackground(slideId, color, options) { return this.applyOperations([{ op: 'set_slide_background', slide_id: slideId, color }], options); }
  setConnector(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_connector', slide_id: slideId }], options); }
  setPictureCrop(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_picture_crop', slide_id: slideId }], options); }
  setHyperlink(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_hyperlink', slide_id: slideId }], options); }
  setShapeAdjustment(slideId, input, options) { return this.applyOperations([{ ...input, op: 'set_shape_adjustment', slide_id: slideId }], options); }
  addPicture(slideId, input, options) { return this.applyOperations([{ ...input, op: 'add_picture', slide_id: slideId }], options); }
  updateChart(slideId, input, options) { return this.applyOperations([{ ...input, op: 'update_chart', slide_id: slideId }], options); }
  removeElements(slideId, ids, options) { return this.applyOperations([{ op: 'remove_elements', slide_id: slideId, ids }], options); }
  importSlides(source, input, options) { return this.#guardedAuthor('import_slides', { ...input, source }, options); }
  #guardedAuthor(op, input, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ ...input, op, document: this.#document, expected_revision: this.revision,
        expected_hash: options.expectedHash ?? this.#document.hash }, { signal: options.signal });
      return this.#accept(result, options);
    }, options);
  }
  async #commit(operations, options, redesign) {
    const result = await this.#request({ op: 'transaction', document: this.#document, transaction: {
      expected_revision: options.expectedRevision ?? this.#document.revision,
      expected_hash: this.#document.hash, operations,
    } }, { signal: options.signal });
    return this.#accept(result, options, redesign);
  }
  // redesign: the answer that made the deck of this edit, one of REDESIGNS. It has warnings of its own, which join those of the edit.
  #accept(result, options, redesign) {
    if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
    if (result.receipt) { this.#retain(this.#past, result.receipt); this.#future = []; }
    this.#document = result.document;
    this.#graphDiagnostics = graphDiagnosticsSnapshot(result, this.#document);
    this.#renderWarnings = renderWarningsSnapshot(result, this.#document, redesign);
    this.#removedElements = removedElementsSnapshot(result, this.#document);
    this.#droppedReview = droppedReviewSnapshot(result, this.#document);
    this.#textReplace = textReplaceSnapshot(result);
    this.#referencePublication = referencePublicationSnapshot(result);
    return this.#result();
  }
  #part(op, slideId, input, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      if (op === 'detach_part' && options.expectedHash !== undefined && options.expectedHash !== this.#document.hash) throw new Error('Hash conflict');
      const result = await this.#request({ ...input, op, document: this.#document, expected_revision: this.revision, slide_id: slideId }, { signal: options.signal });
      return this.#accept(result, options);
    }, options);
  }
  addPart(slideId, input, options) { return this.#part('insert_part', slideId, input, options); }
  updatePart(slideId, input, options) { return this.#part('update_part', slideId, input, options); }
  detachPart(slideId, input, options) { return this.#part('detach_part', slideId, input, options); }
  addGraph(slideId, input, options) { return this.#part('insert_graph', slideId, input, options); }
  updateGraph(slideId, input, options) { return this.#part('update_graph', slideId, input, options); }
  applyGraph(slideId, input, options) { return this.#part('apply_graph', slideId, input, options); }
  editElements(slideId, operations, options) { return this.#part('edit_elements', slideId, { operations }, options); }
  formatText(slideId, input, options) { return this.#part('format_text', slideId, input, options); }
  applyFormat(slideId, input, options) { return this.#part('apply_format', slideId, input, options); }
  setProofingLanguage(slideId, input, options) { return this.#part('set_proofing_language', slideId, input, options); }
  applyTextAssist(slideId, input, options) { return this.#part('apply_text_assist', slideId, input, options); }
  replaceTextContent(slideId, input, options) { return this.#part('replace_text_content', slideId, input, options); }
  updateParagraphs(slideId, input, options) { return this.#part('update_paragraphs', slideId, input, options); }
  updateRichNotes(slideId, paragraphs, options) { return this.#part('update_rich_notes', slideId, { paragraphs }, options); }
  updateAuxiliaryDesign(design, options) { return this.#author('update_auxiliary_design', { design }, options); }
  editTable(slideId, input, options) { return this.#part('edit_table', slideId, input, options); }
  applyImageEdit(slideId, input, options) { return this.#part('apply_image_edit', slideId, input, options); }
  addComment(slideId, comment, options) { return this.#part('add_comment', slideId, { comment }, options); }
  modernComment(slideId, operation, options) { return this.#part('modern_comment', slideId, { operation }, options); }
  setTableHeaders(slideId, elementId, policy, options) { return this.#part('set_table_headers', slideId, { element_id: elementId, policy }, options); }
  replyComment(slideId, parentId, comment, options) { return this.#part('reply_comment', slideId, { parent_id: parentId, comment }, options); }
  resolveComment(slideId, commentId, resolved, options) { return this.#part('resolve_comment', slideId, { comment_id: commentId, resolved }, options); }
  removeComment(slideId, commentId, options) { return this.#part('remove_comment', slideId, { comment_id: commentId }, options); }
  setAccessibility(slideId, elementId, metadata, options) { return this.#part('set_accessibility', slideId, { element_id: elementId, metadata }, options); }
  setReadingOrder(slideId, order, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ op: 'set_reading_order', document: this.#document, expected_revision: this.revision, slide_id: slideId, order }, { signal: options.signal });
      return { document: this.#accept(result, options), warnings: said(result, 'warnings') };
    }, options);
  }
  updateNotes(slideId, notes, options = {}) {
    return this.#run(() => {
      this.#expectRevision(options);
      const index = this.#document.deck.slides.findIndex((slide) => slide.id === slideId);
      if (index < 0) throw new Error('Unknown slide ID');
      return this.#commit([{ op: 'replace', path: `/deck/slides/${index}/notes`, value: notes }], options);
    }, options);
  }
  #author(op, input, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ ...input, op, document: this.#document, expected_revision: this.revision }, { signal: options.signal });
      return this.#accept(result, options);
    }, options);
  }
  replaceText(input, options) { return this.#author('replace_text', { options: input }, options); }
  replaceFont(from, to, options) { return this.#author('replace_font', { from, to }, options); }
  embedFont(input, options) { return this.#author('embed_font', input, options); }
  setFontUsage(sha256, licenseAcknowledged, options) { return this.#author('set_font_usage', { sha256, license_acknowledged: licenseAcknowledged }, options); }
  resizeCanvas(input, options) { return this.#author('resize_canvas', input, options); }
  updateReport(report, { designPreset, theme, fontFamily, remove, ...options } = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ op: 'update_report', document: this.#document, expected_revision: this.revision, report, ...(remove === undefined ? {} : { remove }), ...(designPreset === undefined ? {} : { design_preset: designPreset }), ...(theme && { theme }), ...(fontFamily === undefined ? {} : { font_family: fontFamily }) }, { signal: options.signal });
      return { document: this.#accept(result, options), issues: said(result, 'issues'), slides: said(result, 'slides'), overwritten: said(result, 'overwritten') ?? [], keptEdits: said(result, 'kept_edits') ?? [], adopted: said(result, 'adopted') ?? [] };
    }, options);
  }
  refreshFields(referenceDate, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ op: 'refresh_fields', document: this.#document, expected_revision: this.revision, reference_date: referenceDate, ...(options.referenceTime === undefined ? {} : { reference_time: options.referenceTime }), ...(options.locale === undefined ? {} : { locale: options.locale }) }, { signal: options.signal });
      const document = this.#accept(result, options);
      this.#fieldWarnings = [...(said(result, 'warnings') ?? [])];
      return document;
    }, options);
  }
  combineShapes(slideId, input, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ ...input, op: 'combine_shapes', document: this.#document, expected_revision: this.revision, slide_id: slideId }, { signal: options.signal });
      const document = this.#accept(result.transaction, options);
      return { document, clipboard: result.clipboard, effects: result.effects, changes: result.transaction.changes };
    }, options);
  }
  editSelection(slideId, operation, { clipboard, ...options } = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ op: 'edit_selection', document: this.#document, expected_revision: this.revision, slide_id: slideId, operation, ...(clipboard === undefined ? {} : { clipboard }) }, { signal: options.signal });
      const document = this.#accept(result.transaction, options);
      return { document, clipboard: result.clipboard, effects: result.effects, changes: result.transaction.changes };
    }, options);
  }
  #read(request, options = {}) {
    return this.#run(async () => {
      const result = await this.#request(request, { signal: options.signal });
      if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
      return result;
    }, options);
  }
  searchText(input, options) { return this.#read({ op: 'search_text', deck: this.#document.deck, options: input }, options); }
  textAssist(input, options) { return this.#read({ op: 'text_assist', input }, options); }
  textAiStatus(options) { return this.#read({ op: 'provider_status' }, options); }
  importProofingDictionary(input, options) { return this.#read({ ...input, op: 'import_proofing_dictionary' }, options); }
  proofText(input, options) { return this.#read({ ...input, op: 'proof_text' }, options); }
  copyFormat(slideId, input, options) { return this.#read({ ...input, op: 'copy_format', slide_id: slideId, document: this.#document }, options); }
  sampleSlidePixel(slideId, x, y, options) { return this.#read({ op: 'sample_slide_pixel', slide_id: slideId, x, y, document: this.#document }, options); }
  exportTemplate(kind, options) { return this.#read({ op: 'export_template', document: this.#document, kind }, options); }
  previewMasterImport(input, options = {}) {
    return this.#read({ op: 'preview_master_import', document: this.#document, expected_revision: options.expectedRevision ?? this.revision,
      expected_hash: options.expectedHash ?? this.#document.hash, input }, options);
  }
  importMasters(input, expectedCandidateHash, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ op: 'import_masters', document: this.#document, expected_revision: this.revision,
        expected_hash: options.expectedHash ?? this.#document.hash, input, expected_candidate_hash: expectedCandidateHash }, { signal: options.signal });
      return this.#accept(result, options);
    }, options);
  }
  previewRecipe(slideId, selection, { maxDimension, ...options } = {}) {
    return this.#read({ ...selection, op: 'preview_recipe', document: this.#document, slide_id: slideId,
      ...(maxDimension === undefined ? {} : { max_dimension: maxDimension }) }, options);
  }
  applyRecipe(slideId, selection, { candidateHash, ...options } = {}) {
    if (!Number.isSafeInteger(options.expectedRevision) || options.expectedRevision < 0
      || typeof options.expectedHash !== 'string' || !/^[0-9a-f]{64}$/.test(options.expectedHash)
      || typeof candidateHash !== 'string' || !/^[0-9a-f]{64}$/.test(candidateHash)) return Promise.reject(new Error('Recipe apply requires base and candidate preview anchors'));
    return this.#guardedAuthor('apply_recipe', { ...selection, slide_id: slideId, candidate_hash: candidateHash }, options);
  }
  exportStatic(input = {}, options) { return this.#read({ op: 'export_static', document: this.#document, options: input }, options); }
  previewPresentation(input = {}, options) { return this.#read({ op: 'preview_presentation', document: this.#document, options: input }, options); }
  preflightPresentation(input = {}, options) { return this.#read({ op: 'preflight_presentation', document: this.#document, options: input }, options); }
  setReferences(input, options) { return this.#guardedAuthor('set_references', { options: input }, options); }
  prepareDelivery(input = {}, options = {}) {
    return this.#read({ op: 'prepare_delivery', document: this.#document, expected_revision: options.expectedRevision ?? this.revision,
      expected_hash: options.expectedHash ?? this.#document.hash, options: input }, options);
  }
  previewSlideRevision(slideId, edits, { maxDimension, ...options } = {}) {
    return this.#read({ op: 'preview_slide_revision', document: this.#document, expected_revision: options.expectedRevision ?? this.revision,
      expected_hash: options.expectedHash ?? this.#document.hash, slide_id: slideId, edits, ...(maxDimension === undefined ? {} : { max_dimension: maxDimension }) }, options);
  }
  applySlideRevision(slideId, edits, { expectedRevision, expectedHash, candidateHash, ...options }) {
    return this.#run(async () => {
      const result = await this.#request({ op: 'apply_slide_revision', document: this.#document, expected_revision: expectedRevision,
        expected_hash: expectedHash, candidate_hash: candidateHash, slide_id: slideId, edits }, { signal: options.signal });
      return this.#accept(result, options);
    }, options);
  }
  checkAccessibility(options) { return this.#read({ op: 'check_accessibility', document: this.#document }, options); }
  inspectDocument(options) { return this.#read({ op: 'inspect_document', document: this.#document }, options); }
  listFonts(options) { return this.#read({ op: 'list_fonts', deck: this.#document.deck }, options); }
  exportCleanCopy(input, options) { return this.#read({ op: 'export_clean_copy', document: this.#document, options: input }, options); }
  editSlides(operations, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const result = await this.#request({ op: 'edit_slides', document: this.#document, expected_revision: this.revision, operations }, { signal: options.signal });
      return this.#accept(result, options);
    }, options);
  }
  #expectRevision(options) {
    if (options.expectedRevision !== undefined && options.expectedRevision !== this.revision) throw new Error('Revision conflict');
  }
  #transform(op, input, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const { deck: current, origin, parts } = this.#document;
      const redesign = REDESIGNS.has(op);
      // An opened presentation sends its file along: a text that cannot be written anew in it keeps its look, instead of stopping the change. The
      // warnings leave out the texts of the parts, which will be drawn again.
      const file = redesign ? { include_warnings: true, ...(origin ? { origin } : {}), ...(parts ? { parts } : {}) } : {};
      const answer = await this.#request({ ...input, ...file, op, deck: current }, { signal: options.signal });
      if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
      return this.#commit([{ op: 'replace', path: '/deck', value: redesign ? answer.deck : answer }], options, redesign ? answer : undefined);
    }, options);
  }
  // After these four renderWarnings names the texts for which the new look has too little room, and those that keep the one that they have in the file.
  updateDesign(design, options) { return this.#transform('update_design', { design }, options); }
  setMasterTheme(masterId, theme, options) { return this.#transform('set_master_theme', { master_id: masterId, theme }, options); }
  applyDesignPreset(presetId, options) { return this.#transform('apply_design_preset', { preset_id: presetId }, options); }
  applyTheme(theme, options) { return this.#transform('apply_theme', { theme }, options); }
  setDesignField(field, options) { return this.#transform('set_design_field', { field }, options); }
  assignLayout(slideId, layoutId, options) { return this.#transform('assign_layout', { slide_id: slideId, layout_id: layoutId, ...(options?.preserveFreeform === undefined ? {} : { preserve_freeform: options.preserveFreeform }) }, options); }
  addObject(slideId, input, options) { return this.#insert('create_object', slideId, input, options); }
  addAsset(slideId, input, options) { return this.#insert('create_asset', slideId, input, options); }
  #insert(op, slideId, input, options = {}) {
    return this.#run(async () => {
      this.#expectRevision(options);
      const index = this.#document.deck.slides.findIndex((slide) => slide.id === slideId);
      if (index < 0) throw new Error('Unknown slide ID');
      // The core makes a new object for a page of 1280 x 720 px and brings it to the page of this presentation, whatever page the input names.
      const { width, height } = this.#document.deck;
      const element = await this.#request({ ...input, op, page: { width, height } }, { signal: options.signal });
      if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
      return this.#commit([{ op: 'add', path: `/deck/slides/${index}/elements/-`, value: element }], options);
    }, options);
  }
  replaceDeck(deck, { sources, bindings, report, parts, ...options } = {}) {
    const operations = [{ op: 'replace', path: '/deck', value: deck }];
    if (sources !== undefined) operations.push({ op: 'replace', path: '/sources', value: sources });
    if (bindings !== undefined) operations.push({ op: 'replace', path: '/bindings', value: bindings });
    if (report !== undefined) operations.push({ op: 'add', path: '/report', value: report });
    if (parts !== undefined) operations.push({ op: 'add', path: '/parts', value: parts });
    return this.transact(operations, options);
  }
  async #restore(from, to, options = {}) {
    return this.#run(async () => {
      const receipt = from.at(-1);
      if (!receipt) throw new Error('Nothing to restore');
      const result = await this.#request({ op: 'undo_transaction', document: this.#document, expected_revision: this.#document.revision, receipt }, { signal: options.signal });
      if (options.signal?.aborted) throw new DOMException('Operation cancelled', 'AbortError');
      from.pop(); this.#retain(to, result.receipt); this.#document = result.document;
      this.#graphDiagnostics = null;
      this.#renderWarnings = null;
      this.#removedElements = null;
      this.#droppedReview = null;
      this.#textReplace = null;
      return this.#result();
    }, options);
  }
  undo(options) { return this.#restore(this.#past, this.#future, options); }
  redo(options) { return this.#restore(this.#future, this.#past, options); }
  exportPresentation(options = {}) { return this.#run(() => this.#request({ op: 'export_presentation', document: this.#document }, options), options); }
  exportPowerpointInteractive(input, options = {}) { return this.#run(() => this.#request({ op: 'export_powerpoint_interactive', document: this.#document, options: input }, options), options); }
  exportCopilotInteractive(input, options = {}) { return this.#run(() => this.#request({ ...input, op: 'export_copilot_interactive', document: this.#document }, options), options); }
}

export const FONT_LIMITS = Object.freeze({ face_bytes: 12 * 1048576, total_bytes: 24 * 1048576, faces: 8 });

function textReplaceSnapshot(result) {
  const changes = said(result, 'text_replace');
  if (!changes || typeof changes !== 'object') return null;
  try { return structuredClone(changes); } catch { return null; }
}

function referencePublicationSnapshot(result) {
  const publication = said(result, 'publication');
  if (!publication || typeof publication !== 'object') return null;
  const [supplied, published, excluded] = ['supplied', 'published', 'excluded'].map(key => said(publication, key));
  return [supplied, published, excluded].every(value => Number.isInteger(value) && value >= 0 && value <= 64) && supplied === published + excluded
    ? { supplied, published, excluded } : null;
}

// The core allows an ID 80 characters and counts Unicode scalars, while `length` counts UTF-16 units: an emoji has two. A warning about a cell of a table
// names it by the ID of the table with [row,column] after it.
const ID_CHARACTERS = 80, CELL_CHARACTERS = 16;
function withinCharacters(value, limit) {
  return typeof value === 'string' && (value.length <= limit || value.length <= 2 * limit && Array.from(value).length <= limit);
}

const MAX_RENDER_WARNINGS = 256;
// Joins the warnings of the edit and those of the redesign before it. `omitted` counts the ones after the first MAX_RENDER_WARNINGS.
function renderWarningsSnapshot(result, document, redesign) {
  const binding = { revision: document.revision, hash: document.hash };
  try {
    const data = (value, key) => {
      const property = Object.getOwnPropertyDescriptor(value, key);
      if (!property) return undefined;
      if (!Object.hasOwn(property, 'value')) throw new Error('Render warning accessor');
      return property.value;
    };
    const edit = data(result, 'render_warnings'), look = redesign && data(redesign, 'warnings');
    if (edit === undefined && (look === undefined || Array.isArray(look) && !look.length)) return null;
    const sources = [edit, look].filter(source => source !== undefined);
    if (!sources.every(Array.isArray)) throw new Error('Render warning array');
    const text = (value, limit) => {
      if (!withinCharacters(value, limit)) throw new Error('Render warning text limit');
      return value;
    };
    const warnings = [];
    for (const source of sources) for (let index = 0; index < source.length && warnings.length < MAX_RENDER_WARNINGS; index += 1) {
      const item = data(source, String(index));
      const page_index = data(item, 'page_index');
      if (!Number.isSafeInteger(page_index) || page_index < 0 || page_index > 255) throw new Error('Render warning page index');
      const scope = data(item, 'scope');
      warnings.push({ code: text(data(item, 'code'), 64), page_index, element_id: text(data(item, 'element_id'), ID_CHARACTERS + CELL_CHARACTERS),
        ...(scope === undefined ? {} : { scope: text(scope, 192) }), message: text(data(item, 'message'), 2048) });
    }
    const omitted = sources.reduce((count, source) => count + source.length, 0) - warnings.length;
    return { ...binding, status: omitted ? 'partial' : 'complete', warnings, ...(omitted ? { omitted } : {}) };
  } catch {
    return { ...binding, status: 'unavailable', warnings: [] };
  }
}

// Reports what remove_elements deleted beyond the requested IDs (group children, attached connectors).
function removedElementsSnapshot(result, document) {
  const binding = { revision: document.revision, hash: document.hash };
  try {
    const data = (value, key) => {
      if (!value || typeof value !== 'object') throw new Error('Removed element object');
      const property = Object.getOwnPropertyDescriptor(value, key);
      if (!property) return undefined;
      if (!Object.hasOwn(property, 'value')) throw new Error('Removed element accessor');
      return property.value;
    };
    const id = value => {
      if (!withinCharacters(value, ID_CHARACTERS)) throw new Error('Removed element ID limit');
      return value;
    };
    const ids = (value, limit) => {
      if (!Array.isArray(value) || value.length > limit) throw new Error('Removed element ID array limit');
      return Array.from({ length: value.length }, (_, index) => id(data(value, String(index))));
    };
    const source = data(result, 'removed');
    if (source === undefined) return null;
    if (!Array.isArray(source) || source.length > 128) throw new Error('Removed element array limit');
    const removed = [];
    for (let index = 0; index < source.length; index += 1) {
      const item = data(source, String(index));
      removed.push({ slide_id: id(data(item, 'slide_id')), requested: ids(data(item, 'requested'), 128), cascaded: ids(data(item, 'cascaded'), 256) });
    }
    return { ...binding, status: 'complete', removed };
  } catch {
    return { ...binding, status: 'unavailable', removed: [] };
  }
}

function droppedReviewSnapshot(result, document) {
  const binding = { revision: document.revision, hash: document.hash };
  try {
    const data = (value, key) => {
      if (!value || typeof value !== 'object') throw new Error('Dropped review object');
      const property = Object.getOwnPropertyDescriptor(value, key);
      if (!property) return undefined;
      if (!Object.hasOwn(property, 'value')) throw new Error('Dropped review accessor');
      return property.value;
    };
    const text = (value, limit) => {
      if (!withinCharacters(value, limit)) throw new Error('Dropped review text limit');
      return value;
    };
    const source = data(result, 'dropped_review');
    if (source === undefined) return null;
    if (!Array.isArray(source) || source.length > 256) throw new Error('Dropped review array limit');
    const dropped = [];
    for (let index = 0; index < source.length; index += 1) {
      const item = data(source, String(index));
      const kind = text(data(item, 'kind'), 32);
      if (kind !== 'table_headers' && kind !== 'accessibility') throw new Error('Dropped review kind');
      dropped.push({ slide_id: text(data(item, 'slide_id'), ID_CHARACTERS), part_id: text(data(item, 'part_id'), ID_CHARACTERS), element_id: text(data(item, 'element_id'), ID_CHARACTERS), kind, reason: text(data(item, 'reason'), 256) });
    }
    return { ...binding, status: 'complete', dropped };
  } catch {
    return { ...binding, status: 'unavailable', dropped: [] };
  }
}

function graphDiagnosticsSnapshot(result, document) {
  const binding = { revision: document.revision, hash: document.hash };
  try {
    const data = (value, key) => {
      if (!value || typeof value !== 'object') throw new Error('Invalid graph diagnostic object');
      const property = Object.getOwnPropertyDescriptor(value, key);
      if (!property) return undefined;
      if (!Object.hasOwn(property, 'value')) throw new Error('Invalid graph diagnostic accessor');
      return property.value;
    };
    const array = (value, limit, copy) => {
      if (!Array.isArray(value)) throw new Error('Invalid graph diagnostic array');
      const length = data(value, 'length');
      if (!Number.isSafeInteger(length) || length < 0 || length > limit) throw new Error('Graph diagnostic array limit');
      const copied = [];
      for (let index = 0; index < length; index += 1) copied.push(copy(data(value, String(index))));
      return copied;
    };
    const diagnostics = data(result, 'diagnostics');
    if (diagnostics === undefined) return null;
    const status = data(diagnostics, 'status');
    if (!['complete', 'partial', 'unavailable'].includes(status)) throw new Error('Invalid graph diagnostic status');
    let remaining = 32768;
    const text = value => {
      if (typeof value !== 'string' || value.length > remaining) throw new Error('Invalid graph diagnostic text');
      remaining -= value.length;
      return value;
    };
    const findings = array(data(diagnostics, 'findings'), 64, finding => {
      const severity = data(finding, 'severity');
      if (!['warning', 'info'].includes(severity)) throw new Error('Invalid graph finding severity');
      const bounds = array(data(finding, 'bounds'), 4, value => {
        if (!Number.isFinite(value)) throw new Error('Invalid graph finding bounds');
        return value;
      });
      if (bounds.length !== 4) throw new Error('Invalid graph finding bounds');
      const copy = { code: text(data(finding, 'code')), severity, graph_id: text(data(finding, 'graph_id')), entity_id: text(data(finding, 'entity_id')), element_ids: array(data(finding, 'element_ids'), 128, text), bounds, message: text(data(finding, 'message')) };
      const slideId = data(finding, 'slide_id'), lines = data(finding, 'lines'), fontSize = data(finding, 'font_size');
      if (slideId !== undefined) copy.slide_id = text(slideId);
      if (lines !== undefined) {
        if (!Number.isSafeInteger(lines) || lines < 1) throw new Error('Invalid graph line count');
        copy.lines = lines;
      }
      if (fontSize !== undefined) {
        if (!Number.isFinite(fontSize) || fontSize <= 0) throw new Error('Invalid graph font size');
        copy.font_size = fontSize;
      }
      return copy;
    });
    const normalized = { status, findings };
    if (utf8Length(JSON.stringify(normalized)) > 32768) throw new Error('Graph diagnostics byte limit');
    return { ...binding, ...normalized };
  } catch { return { ...binding, status: 'unavailable', findings: [] }; }
}