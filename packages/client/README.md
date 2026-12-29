# AISlide Client

This private, transport-independent client is shared by Studio and MCP. Rust owns schemas, layouts, transactions, validation, and PPTX behavior; the client only manages transport and bounded session history. It is not published to npm.

The normal file workflow is `client.openPresentation(id, pptxBase64)` and `session.exportPresentation()`. It uses one standard PPTX and retains the report, the sources and their bindings internally; `warnings` of the export say that the report is in the file, and `session.exportCleanCopy({ new_document_id, confirmed: true })` makes a copy to give away without them. Current native XML is always authoritative.

```js
const opened = await client.openPresentation('document-id', pptxBase64);
const session = opened.session;
const exported = await session.exportPresentation();
// exported.base64 is one .pptx, and all that has to be kept.
```

```js
import { AislideClient } from './packages/client/index.mjs';
import { requestCore } from './tools/core-client.mjs';

const client = new AislideClient(requestCore);
const source = await client.ingest({
  name: 'provided.csv', format: 'csv',
  base64: Buffer.from('Quarter,Value\nQ1,10\nQ2,12\n').toString('base64'),
});
const { session } = await client.createDataReport(crypto.randomUUID(), source, {
  title: 'Provided values', period: 'Synthetic example', table_index: 0,
  category_column: 0, value_columns: [1], row_start: 0, row_count: 2,
  chart_kind: 'column',
});
await session.transact([
  { op: 'replace', path: '/deck/slides/0/background', value: 'EDF3F0' },
], { expectedRevision: session.revision });
await session.undo();
const exported = await session.exportPresentation();
const { session: restored } = await client.openPresentation('restored', exported.base64);
console.log(restored.revision, restored.document.sources[0].sha256);
```

The transport is `(request, { signal }?) => Promise<JSON>`. The Node bridge runs the fixed compiled CLI without a shell. Studio supplies its same-origin development HTTP or Tauri IPC transport. An aborted or failed request never commits client state; calls are serialized per session.

`session.document` returns a clone. `session.revision`, `session.hash` and `session.slideCount` read one value without copying the document, and `session.view` is the document as the session holds it, for reading only: a copy of a deck with pictures takes tens of milliseconds. A session made with `copyResults: false` (or by a client made with it) resolves its changing methods to that same document instead of a copy; the caller must not change it. `transact()` uses RFC 6902 JSON Patch against `{deck, sources, bindings, parts?, report, origin?}`, with explicit revision and hash preconditions in Rust. Operations on a batch are atomic. Undo/Redo receipts also pass through the normal transaction checks; they are not authorization capabilities. History is limited to 30 receipts and an approximate serialized-size cap, and is not saved in the PPTX.

## Workspace Commands

作成時にテーマとフォントを決める例です。`Noto Sans JP` は日本語対応のインストール済みファミリーと確認できた場合に限り使い、なければ作成前に利用可能な名前へ置き換えます。`setup` はプリセット、明示テーマ（指定時）、フォントの順に revision 0 の初期状態へ適用され、フォントをインストールしません。タイトル位置・マスター・ヘッダー・フッターは最初に決めて再利用し、parts / graphs の後から一括再スタイルしません。

```js
const session = await client.createPresentation('workspace', '技術レビュー（架空例）', {
  setup: { design_preset: 'minimal', font_family: 'Noto Sans JP' },
});
await session.editSlides([
  { op: 'insert', id: 'icons', after: 'slide-1', title: 'Service icons' },
], { expectedRevision: session.revision });
await session.addAsset('icons', {
  id: 'provided-icon', base64: svgBase64, mime_type: 'image/svg+xml',
  alt: 'Provided service icon', size: 96,
}, { expectedRevision: session.revision });
await session.editElements('icons', [
  { op: 'duplicate', id: 'provided-icon', new_id: 'icon-copy' },
], { expectedRevision: session.revision });
await session.undo();
const exported = await session.exportPresentation();
const reopened = await client.openPresentation('workspace-reopened', exported.base64);
await reopened.session.editSlides([
  { op: 'duplicate', slide_id: 'icons', id: 'icons-copy' },
  { op: 'move', slide_id: 'icons-copy', index: 0 },
]);
```

`client.createAsset()` is stateless; `session.addAsset()` inserts under revision, cancellation and Undo guards. Accepted inert SVG is retained as a native SVG picture with an inspected transparent PNG fallback, not converted into editable shape paths. Arbitrary SVG, active content and external references are rejected. Native slide copies retain original XML and independently copy chart/workbook resources. Unsupported custom shows/sections or unsafe native copies fail without changing the session. Default `large` permits 256 slides / 32 MiB complete document; explicit `standard` retains 128 / 8 MiB and `legacy` 32 / 2 MiB. Constructor and create/open options accept `capacityProfile`; session operations preserve it. `setCapacityProfile()` verifies before changing the selection. `recoveryEnvelope` and `client.recoverSession()` preserve verified bounded Undo/Redo; an envelope of an earlier version is refused (`SESSION_FROM_EARLIER_VERSION`). `client.recoverPresentation()` takes a document alone and starts with an empty history.

## Partial Appearance and Table Updates

Use partial operations to change appearance without flattening mixed text or
deleting/re-adding the shape:

```js
await session.applyOperations([
  { op: 'set_surface', slide_id: slideId, ids: ['callout'], surface: { fill: '225566' } },
  { op: 'set_effects', slide_id: slideId, ids: ['callout'], effects: { glow: null } },
], { expectedRevision: session.revision, expectedHash: session.document.hash });
```

Omitted properties remain unchanged; `null` clears opacity, gradient or an
effect. `applyFormat` remains a format painter: text snapshots may unify mixed
run styles and expose `FORMAT_PAINTER_RUNS_UNIFIED` through `renderWarnings`.
Use `{kind:'filled',surface,effects}` to replace appearance only.

`editTable`'s `update_format` is partial: omitted tracks, cells and merges are
preserved. Supplied cell/merge arrays replace the whole array (`[]` clears it);
`null` clears a track. Use `replace_format` for explicit complete replacement.

`session.getSummary()` lists compact `masters` and `layouts` metadata without
copying design elements. Imported layouts include `source_id` (the inspected
package-part path) and the document `id`; use the document ID or an unambiguous
layout name with `assignLayout` and slide insertion. Each slide has its number of
`open_comments`, and `session.getSummary({ slideId })` lists the comments of that
slide beside its elements.

## Master Presets

For content-oriented authoring on a generated empty slide, reuse one style
object and let the core place the title, body and footer. Imported/nonempty
slides reject this operation; use existing explicit editing for those.

```js
const commonStyle = { title_size: 40, body_size: 24, padding: 24 };
await session.composeSlide('slide-1', {
  id: 'overview',
  spec: {
    title: 'Synthetic overview', footer: 'Synthetic, not measured', style: commonStyle,
    blocks: [{ kind: 'cards', items: [{ label: 'First', detail: 'Assumption' }, { label: 'Second', detail: 'Unverified' }] }],
  },
}, { expectedRevision: session.revision, expectedHash: session.getSummary({ limit: 0 }).hash });
await session.setRichText('slide-1', {
  id: 'overview-b0-c0', paragraphs: [{ runs: [{ text: 'One content source', style: { bold: true } }] }],
});
const graph = await client.layoutGraph({ version: 1, title: 'Synthetic flow',
  nodes: [{ id: 'first', label: 'First' }, { id: 'second', label: 'Second' }],
  edges: [{ id: 'flow', source: 'first', target: 'second' }],
});
```

The nodes are arranged along the arrows, and nodes that name one of the `groups`
stand in its frame; `columns` gives a plain grid in input order instead. Use a
`composeSlide` block `{kind:'graph',input:...}` to lay out and insert the graph
in one mutation without sending the resulting coordinates back.

Pattern mode fills a layout pattern instead of stacking blocks. Widths, type
sizes, spacing and theme colors come from `client.designTokens(deck)`, so a
preset deck keeps its master decorations and scale in Japanese or English. The
content decides how tall the boxes are and which of the type sizes the text
takes:

```js
const tokens = await client.designTokens(session.document.deck); // source: 'preset:trust' after setup
await session.composeSlide('slide-2', {
  id: 'pillars',
  spec: {
    title: '計画を支える三つの柱', footer: 'Synthetic example',
    pattern: { id: 'columns/3' },
    slots: {
      'column-1': { kind: 'cards', items: [{ label: '明確さ', detail: '1枚に1メッセージ。' }] },
      'column-2': { kind: 'metric', value: '42%', label: 'Synthetic share' },
      'column-3': { kind: 'text', paragraphs: [{ runs: [{ text: 'Start with the conclusion.' }] }] },
    },
  },
});
```

Undersized slots and overflowing text reject with the pattern fallback; text is
not reduced in ordinary text blocks. Native tables may fall back to caption
size; semantic recipes reject that fallback. Marker slots such as step arrows
and numbers are drawn by core.

Parts keep their existing fitting rules; ordinary composition text rejects
overflow without shrinking. `setRichText` derives plain text and retains strict canonical
validation. See [semantic contracts](../../docs/api.md#initial-setup-and-semantic-composition).

```js
const presets = await client.designPresets();
const session = await client.createPresentation('preset-example', 'Design review');
await session.applyDesignPreset('minimal', { expectedRevision: session.revision });
await session.assignLayout('slide-1', 'preset-two-columns');
const exported = await session.exportPresentation();
```

The seven presets define native masters/layouts, palette and font roles, side margins, gutters and content regions. Application retains existing slide content and original masters, except the unchanged master that every new deck starts with; custom or edited template conflicts fail before commit. Cover, section, statement and closing slides are set again for the new preset; `session.renderWarnings` then names the texts that got smaller or do not fit, and those that keep a look from PowerPoint which cannot be written anew. The normal session revision, cancellation and Undo guards apply. New blank slides inherit the selected preset master. New parts on `preset-visual-content` are fitted to the layout's visual region without moving existing content. Reopened documents can add a supported preset structure within native preservation and capacity limits; an existing dedicated preset structure must pass its compatibility checks before replacement.

## Semantic Recipes

Select by the information relationship, then preview actual supplied content
before applying. Recipes reuse the current design tokens, native parts and
normal transaction history; they are not model inference or quality scores.

```js
const candidates = await client.recommendRecipes({ relationship: 'layers', item_count: 2 });
const recipeSession = await client.createPresentation('recipes', 'Synthetic recipes');
const selection = {
  id: 'roles', variant: candidates.candidates[0].variant,
  input: {
    version: 1, title: 'Synthetic layer responsibilities',
    source_caption: 'Synthetic example, not product documentation',
    takeaway: 'Interpret evidence before acting.', notes: 'Supplied speaker notes.',
    data: { kind: 'layer_role_map', layer_heading: 'Layer', role_heading: 'Responsibility', layers: [
      { id: 'signals', label: 'Signals', role: 'Events and telemetry' },
      { id: 'actions', label: 'Actions', role: 'Approved response' },
    ] },
  },
};
const preview = await recipeSession.previewRecipe('slide-1', selection, { maxDimension: 1280 });
await recipeSession.applyRecipe('slide-1', selection, {
  expectedRevision: preview.base_revision, expectedHash: preview.base_hash,
  candidateHash: preview.candidate_hash,
});
await recipeSession.undo();
```

The catalog contains `layer-role-map`, `source-reading` (including a wide figure
above its readings), `activity-outcome`, `entity-instance-map` and
`screenshot-reading` (supplied source-relative callouts). Recommendations accept
reader goal, image dimensions and exact-position need, and may return
`no_suitable_recipe` with rejected alternatives. Inspect the reasons and decision
checks; supplied classification is not automatically verified.

For shared technical briefing chrome use
`client.componentStyles(session.document.deck, 'technical_briefing')` before
content. Set `component_profile:'technical_briefing'` on recipe inputs and
pattern compositions, and reuse the returned roles for manual elements. This
is optional and does not overwrite an imported template. Record the page's
reader question, actual relation, primary visual and selected/rejected reasons
in the existing planning ledger, not as arbitrary MCP arguments.

Preview leaves history and notes unchanged. Existing content, notes or native
source slides reject. Apply requires all preview anchors; changes after
preview, including Undo's newer revision, require another preview. Supplied
image bytes, alt text, source caption, takeaway and notes remain intact.
Text that cannot fit requires another variant or a split. Existing compact
part headings/conditions can be 13px; inspect the target reading environment.
`layout_checked` is not semantic truth, image-rights or Office visual-parity
verification. See [recipe contracts](../../docs/api.md#semantic-recipes).

## Proposal Planning

```js
const guide = await client.proposalGuide();
const brief = {
  version: 1,
  instruction: 'Explain our sign-in flow to new engineers in 20 minutes',
  language: 'en', goal: 'explanation', delivery: 'live', minutes: 20,
  points: [
    { id: 'flow', label: 'Sign-in flow', relation: 'sequence', items: 5, evidence: 'source' },
    { id: 'mfa', label: 'MFA types', relation: 'comparison', items: 3 },
  ],
};
const proposal = await client.proposePresentation(brief);
// Show proposal.outlines, proposal.points and proposal.questions to the user, then record their choice.
const recommended = proposal.outlines.find(outline => outline.recommended);
const selection = { outline_id: recommended.id, confirmed_by_user: true };
const plan = await client.acceptProposal(brief, selection);
const alignment = await client.proposalAlignment(brief, selection, input);
```

A proposal plans a new deck before it is built: two or three outlines (one when a single slide is asked for at most one point), a visual for each point with alternatives and the candidates held back with the reason, the information to supply, and the questions that remain. A visual is proposed only if it holds the `items` of the point on one slide; a point that no candidate holds comes back with `split`, the number of slides it needs. The caller writes the brief from the user's instruction; the core compiles the candidates from fixed rule tables. It calls no model, does not interpret the instruction text and verifies nothing, and every answer carries `model_inference:false`, `classification_verified:false` and `facts_verified:false`. `guide` lists the goals, delivery forms and relations a brief can use and holds the JSON Schemas of the brief and the selection.

`proposal.status` is `needs_input` while the brief has no `goal`; the proposal then holds the blocking question and no outline. `acceptProposal` returns the plan: the slides with the IDs `s1`, `s2` and so on, the chosen visual of each, the catalog's synthetic input example for every part preset in use, and the open items. `confirmed_by_user` must be `true`; the core records the caller's statement and cannot verify it. `acceptProposal` rejects a selection that the brief rules out, and the message says what to change: for example a preset that draws measured values or shows an image which the brief does not state to be at hand, a preset of an excluded family, a pie chart in a decision deck, a preset that does not hold the items of the point, or a point with `split` that the brief has not divided. `proposalAlignment` compares a `GuidedInput` with every slide of the plan by slide ID, visual, profile and language and returns the differences: `missing` lists the planned slides with a part or a decision table that the input lacks, `added_after_creation` the planned text-led pages, which guided creation cannot make, and `duplicated` the slide IDs that the input repeats. It does not compare the content of the slides.

The four calls keep no state: the brief and the selection are passed each time, and `brief_hash` and `plan_hash` identify them. The MCP server adds IDs, a bounded store and the opt-in mode that requires a plan before a new deck. See the [contract](../../docs/api.md#proposal-mode) and the [workflow with an example](../../docs/authoring/README.md#plan-with-the-user-first).

## Guided Authoring

```js
const profiles = await client.bestPracticeProfiles();
const guide = await client.bestPracticeGuide('consulting-decision');
const review = await client.validateGuidedPresentation(input);
if (!review.ready) throw new Error(review.issues.join('; '));
const created = await client.createGuidedPresentation('new-guided-document', input);
const exported = await created.session.exportPresentation();
```

`input` follows the `GuidedInput` schema returned with the guide; the complete [contract and four English profiles](../../docs/authoring/README.md) describe claims, logical ledger, body evidence paths, numeric source declarations and decision issues. [The executable MCP demo](../../tools/guided-demo.mjs) contains complete synthetic inputs for all four profiles.

Creation uses the shared core and returns a new session only on success. Early and late cancellation are rejected. Existing documents are never replaced, and file output is separate. `validation.ready` means compilable input, not verified source truth or a semantically justified conclusion. Review requirements and `model_inference:false` are explicit. The guide's 48 consulting patterns include manual/composed designs; only `native-part` and the consulting-specific `C02`/`C03` templates are automatic.

`input.authoring.ledger_notes` defaults to `full`, preserving the existing note text. `summary` puts supplied speaker text before a readable question/claim/evidence-reference summary; `none` includes only speaker text. Both retain the complete typed creation input (except duplicated speaker notes) in `created.session.document.guided_record` and PPTX Custom XML, including after native reopening. Speaker text is capped at 4000 Unicode scalars and complete notes at 8000; the separate record is capped at 1 MiB JSON and total provenance XML at 2 MiB, which summary/none creation checks after XML escaping. Overflow rejects without truncation. Records containing non-XML 1.0 characters or nesting deeper than 30 levels below the provenance root are rejected rather than saved unreopenable; CR/CRLF roundtrip unchanged, and removing `/guided_record` removes it from later PPTX output. `session.inspectDocument()` scans the record, and a confirmed clean copy with `sources` or `notes` removes it.

Notes and complete creation records need privacy review before redistribution: `none` does not redact evidence from the file. They are distinct from the live source bindings API. Subsequent normal edits can invalidate reasoning without rerunning guided validation or updating the creation snapshot. Part geometry and data remain editable through the usual native metadata and Undo safeguards.

## Metadata Parts

The catalog contains original layouts by category, each with a typed synthetic example. `list/rows`, `list-horizontal/columns` and `list-enumeration/grid` entries include optional `recommended`, `use_when` and `avoid_when` metadata for selecting frameless peer lists by purpose. Do not assume exactly three entries per category. Given an existing session and a slide with room for a part:

```js
const catalog = await client.partCatalog();
const preset = catalog.presets.find((entry) => entry.id === 'vertical-bar-graph/balanced');
const spec = structuredClone(preset.example);
spec.title = 'Quarterly volume';
spec.data.categories = ['Q1', 'Q2', 'Q3'];
spec.data.series = [{ name: 'Volume', values: [12, 24, 18] }];
const slideId = session.document.deck.slides[0].id;
await session.addPart(slideId, { id: 'quarterly', spec }, { expectedRevision: session.revision });
spec.data.series[0].values[0] = 16;
await session.updatePart(slideId, { id: 'quarterly', spec }, { expectedRevision: session.revision });
await session.undo();
const exported = await session.exportPresentation();
const reopened = await client.openPresentation('reopened', exported.base64);
console.log(reopened.session.document.parts[0].stale);
```

`client.createPart({id,spec,theme?})` returns a native group for preview without attaching semantic metadata. Use session `addPart`/`updatePart` for persistent metadata, revision guards and history. Root placement is retained on update. Native XML and embedded workbook changes make mismatching metadata stale; update then fails instead of replacing manual content. Deleting a part removes its metadata in the same undoable transaction. Data, source content and metadata remain document-private even though only one PPTX file is required. See the [API contracts](../../docs/api.md) for supported inputs and limits.

To retain manual edits but stop managing one part, use
`session.detachPart(slideId, { id }, { expectedRevision: session.revision, expectedHash })`.
It removes only the selected metadata record, including a stale record; figures,
source bindings and the immutable origin remain. The operation is atomic and has
one Undo entry. It does not regenerate or remove the figures. The MCP equivalent
is `detach_part({deck_id,expected_revision,expected_hash?,slide_id,id})`.
Signed, encrypted or edit-protected native packages reject detach and all other
native edits, including ordinary notes changes and slide insertion/removal.
Rejection errors identify the operation and detected protection marker; no-op
export remains byte-preserving. Classification labels are not removed or downgraded.

## Architecture Graphs

Given a session and an existing slide with room for a graph:

```js
const catalog = await client.graphCatalog();
const spec = structuredClone(catalog.examples[0].spec);
spec.title = 'Service architecture';
const slideId = session.document.deck.slides[0].id;
await session.addGraph(slideId, { id: 'architecture', spec }, { expectedRevision: session.revision });
await session.applyGraph(slideId, {
  id: 'architecture',
  operations: [{ op: 'move', ids: [spec.nodes[0].id], dx: 24, dy: 16 }],
}, { expectedRevision: session.revision });
const exported = await session.exportPresentation();
const reopened = await client.openPresentation('architecture-reopened', exported.base64);
console.log(reopened.session.document.parts.find((part) => part.element_id === 'architecture').stale);
await session.undo();
```

`client.createGraph({id,spec,theme?})` previews native elements; `client.transformGraph(spec,operations)` validates a candidate without modifying a session. Use `updateGraph` for a complete specification or `applyGraph` for node/edge/boundary operations. Both preserve root placement and reject stale metadata. Limits are in the [API contract](../../docs/api.md#architecture-graphs). A full official-MCP example is [tools/graphs-demo.mjs](../../tools/graphs-demo.mjs).

### Local Cloud Icon Catalog

`client.architectureIcons(options?)` returns all 1,498 compiled metadata entries, vendor notices and provenance even when the local pack is unavailable. `configured` means only that the local acknowledgment matches this exact catalog; it does not certify every image or grant redistribution rights. Setup is an explicit operator action described in the [cloud icon guide](../../docs/authoring/cloud-icons.md), never an API download.

```js
const catalog = await client.architectureIcons();
if (!catalog.configured) throw new Error(catalog.message);
const { icons } = await client.architectureIconAssets(['azure/entra/microsoft-entra-id']);
const { base64, mime_type, alt } = icons[0];
const icon = { base64, mime_type, alt };
const preview = await client.createGraph({ id: 'identity-graph', spec: {
    version: 1, title: 'Synthetic identity boundary',
    groups: [
      { id: 'cloud', label: 'Cloud', x: 24, y: 88, width: 700, height: 400, icon },
      { id: 'identity', label: 'Identity', parent: 'cloud', x: 48, y: 144, width: 600, height: 300 },
    ],
    nodes: [{ id: 'entra', label: alt, presentation: 'icon', icon, group: 'identity',
      x: 80, y: 200, width: 160, height: 140, font_size: 16 }],
  },
});
```

`presentation: 'icon'` requires an icon; omitted presentation keeps legacy Card output. Boundary `parent` and `icon` are optional, with at most 16 boundaries/four levels; all coordinates above are absolute, not parent-relative. Containment reserves 40px for the heading and 8px side/bottom padding. Ancestor moves affect descendants once; removal promotes children without moving their absolute bounds. Nested grid rejects. Native pictures, editable labels and connection anchors stay separate within one root, not nested PowerPoint groups. Use `session.addGraph` to commit; the resulting PPTX reopens offline without the pack. Limits remain in the [graph contract](../../docs/api.md#architecture-graphs).

Asset requests accept 1..60 distinct catalog IDs, preserve requested order and original PNG bytes (including 512px sources), and return `{ icons: ArchitectureIconAsset[] }`. Each asset adds `id`, actual `width` and `height`; pass only `base64`, `mime_type` and the full-service-name `alt` to strict `GraphIcon` inputs. Do not send the original PNG through `createGraphIcon`, which can thumbnail it. Read-only MCP tools are `architecture_icons` and `architecture_icon_assets` with the same limits.

Every batch verifies local consent and all selected size/hash/PNG/dimension checks before returning any assets. Limits are 1 MiB per PNG and 4 MiB total raw PNG bytes before Base64 encoding; oversized batches must be split. Existing transport/profile response limits still apply. No request can supply paths, provider URLs or alternate manifests. The host-only `AISLIDE_ICON_PACK_ROOT` selects an absolute local version directory; all ancestor symlinks and Windows reparse points are rejected. These portable path and opened-file checks are not an adversarial directory-handle sandbox; keep the cache user-owned and free from concurrent hostile modification. Runtime performs no network or file writes.

For a custom icon on an existing node, prepare the bytes using the graph-specific helper and replace the complete node specification:

```js
const icon = await client.createGraphIcon({
  base64: svgBase64, mime_type: 'image/svg+xml', alt: 'Service icon',
});
const graph = session.document.parts.find((part) => part.element_id === 'architecture').spec.data.graph;
const node = graph.nodes.find((entry) => entry.id === 'api');
await session.applyGraph(slideId, {
  id: 'architecture', operations: [{ op: 'put_node', node: { ...node, icon } }],
}, { expectedRevision: session.revision });
await session.undo();
```

The helper accepts supplied SVG/PNG/JPEG bytes and returns PNG/JPEG `GraphIcon` data fitted to 256px; it neither fetches a URL nor mutates the session. SVG is not retained as editable paths. Existing small raster bytes are preserved. Set `icon: null` on a complete `put_node` replacement to remove the icon; for an icon-mode node, also set `presentation: 'card'` in that same replacement. Native picture fingerprints participate in stale-metadata checks. `node tools/graphs-demo.mjs --icons` exercises all six node shapes with 18 icons across five slides, native icon replacement and byte-identical Undo.

## Design Helpers

Transactional design and insertion helpers apply to authored documents and the supported native subset of reopened presentations:

```js
const { design } = session.document.deck;
design.masters[0].name = 'Synthetic master';
const catalog = await client.objectCatalog();
await session.updateDesign(design, { expectedRevision: session.revision });
const slideId = session.document.deck.slides[0].id;
await session.assignLayout(slideId, 'title-content', { expectedRevision: session.revision });
const callout = await client.createObject({ id: 'callout', kind: 'shape', preset: 'wedgeRoundRectCallout' });
await session.applyOperations([{ op: 'add_elements', slide_id: slideId, elements: [callout] }], { expectedRevision: session.revision });
const theme = structuredClone(design.theme);
theme.colors.accent1 = 'B53055';
await session.applyTheme(theme, { expectedRevision: session.revision });
console.log(catalog.charts);
```

`slideDesign(design, slide)` answers what a slide is drawn with, without a request to the core: its `layout` (the first one for a slide that names none), `master`, `theme` and the `background` it shows. A color such as `@accent1` stands in `theme.colors.accent1`, or in `defaultThemeColors` in a deck without a design:

```js
import { defaultThemeColors, slideDesign } from './packages/client/index.mjs';
const { deck } = session.document;
const { theme, background } = slideDesign(deck.design, deck.slides[0]);
const color = background.startsWith('@') ? { ...defaultThemeColors, ...theme?.colors }[background.slice(1)] : background;
```

Other fonts can leave a text without room. After `applyTheme`, `setMasterTheme`, `updateDesign` and `applyDesignPreset`, `session.renderWarnings` names each text that got smaller or does not fit, or is `null`.

A deck from an outline keeps its report, also when its PPTX is opened again. `updateReport` takes a changed one and makes the slides of the changed sections anew, in the design that the deck has by then, or all of them in that of another preset (`designPreset`):

```js
const report = {
  title: 'Synthetic plan', subtitle: '', period: 'January 2027', source: 'Synthetic example',
  sections: [
    { title: 'Synthetic plan', layout: 'cover' },
    { title: 'One portal replaces three ways to ask', layout: 'columns', items: [{ label: 'One form', detail: 'It asks only for what the approver needs.' }, { label: 'One queue', detail: 'Everybody sees the state of a request.' }] },
  ],
};
const { session: outline } = await client.createReport('plan', report, { setup: { design_preset: 'trust' } });
const changed = outline.document.report;
const [first] = changed.sections[1].items.splice(0, 1);
changed.sections[1].items.push({ label: 'One owner', detail: 'The service desk answers for the time it takes.' });
const { issues, slides, overwritten, keptEdits } = await outline.updateReport(changed, { expectedRevision: outline.revision, remove: [first.id] });
```

`createReport`, `createDataReport` and `generateReport` answer with a session and the `issues` of the compiler, and take the same `setup` as `createPresentation`, except the preset `none` (`generateReport` has its fields in its `input`). The session keeps the report, in which each section, item and metric has an `id`: `s<n>` or `i<n>`, or the name that you gave it (lower-case letters, digits and hyphens). Change the report that the session keeps and send it with these IDs: they tell which slide, comment and link belongs to which section, whatever it says and wherever it stands. An entry without `id` gets that of the former one which it [surely is](../../docs/authoring/report-sections.md#changing-the-report-later), as in the outline that you compiled, and is new elsewhere; `adopted` lists these IDs. What goes is named in `remove`. Where an ID is in none of this, nothing is changed and the error lists it with its title.

Another `designPreset`, `theme` or `fontFamily` in the options makes all slides of the report anew. Otherwise a slide whose section says the same stays as it is, with everything that was edited on it, and so does a slide that somebody has added. `slides` has the IDs of those that were `kept`, `remade`, `added` and `removed`, and of the `own` ones. What was edited on a slide that is made anew stays where the report says the same there as before, and is replaced elsewhere, in one step that `undo` takes back: `keptEdits` and `overwritten` list the words, tables, charts, pictures and more, each `{ slide_id, element_id?, what, was }`. In a report from `createDataReport` a value stays linked to its cell as long as the changed report has it; `issues` tells how many links are gone. Each slide has the ID of its section, wherever it stands. An element that shows an item has the ID of that in its own, such as `s4-i7.card`, so it keeps it while the item comes to another place or gets other words. In another arrangement the item can have other elements, such as `s4-i7.label` and `s4-i7.detail` for that card. The ID of a removed slide or item is not given again, and `undo` brings it back. `parts` keeps the diagrams of the report editable as diagrams. The [layouts and their fields](../../docs/authoring/report-sections.md) are the same as in MCP; icons and pictures are given as data.

A [preset photo](../../docs/api.md#preset-photos) is given by its name in the place of the bytes, in every picture of a request. `presetPhotos` returns what each shows, its mood and tone, where words can stand, its author and its license:

```js
const { photos } = await client.presetPhotos();
const calm = photos.find((photo) => photo.name === 'sea');
const cover = { title: 'Synthetic plan', layout: 'cover', image: { base64: `photo:${calm.name}`, mime_type: 'image/jpeg', alt: '' } };
```

The deck then holds the picture itself, not the name.

`client.createObject()` returns a validated element without mutating a session. Session helpers hold the same busy guard across the core transformation and commit, retain undo receipts, and check cancellation before committing. Reopened designs support ID-based master/layout additions, removals and reassignment, with immutable origins and unknown-XML/reference guards. Ordinary native shapes and other objects are editable only within their represented subset; unsupported replacements fail rather than flatten content. See the [authoring model](../../docs/api.md#authoring-model) for rich text, visual styles, paths, master themes and fields.

`client.authoringCapabilities()` and `client.designCapabilities()` expose limits and supported subsets; the types of the methods describe their inputs. The object catalog has 24 chart kinds: 18 classic and six chartEx; see the [chartEx guide](../../docs/authoring/chart-ex.md) for the histogram Office/schema compatibility exception. The `color` of a chart series is optional: without it the core takes the next theme accent. New charts get a designed look in `options.style`, which the resulting document contains; see [the look of new charts](../../docs/authoring/chart-look.md). Full method signatures and payloads are in [index.d.mts](index.d.mts) and [types.ts](types.ts), including search/replacement, selection, image/table/vector editing, bounded Boolean operations, review and comments. See [capability discovery](../../docs/api.md#capability-discovery), [local proofing](../../docs/authoring/proofing-format-painter.md), [document fonts](../../docs/authoring/fonts.md) and [master fields and themes](../../docs/authoring/master-fields-themes.md) for scoped contracts rather than assuming general Office parity.

`exportPresentation()` rejects stale source bindings and measured text errors in newly authored documents. It returns PPTX base64, but does not itself write to disk. The native application and MCP use create-new publication.

`openPresentation(id, base64)` returns a session that keeps the original archive, and the warnings of the reader. Edits that the file cannot take fail before state commits. An opened document cannot detach or change its origin within a transaction; create a new document for authoring.

A saved PPTX and a recovery envelope can contain private input data. Store them with the same care as the sources. Unkeyed SHA-256 hashes prove neither identity nor factual truth.