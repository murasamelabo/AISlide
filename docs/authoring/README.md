# Guided Authoring

For readable source URLs in customer/PDF deliveries, see [Distribution references](references.md).

For a whole deck from a list of sections, see [A deck from an outline](report-sections.md).

For the text size, colors, labels and highlighted categories of charts, see [The look of new charts](chart-look.md).

For local spelling, proofing-language assignment, synonyms, bilingual terms, and text-format reuse, see [Local proofing and format painter](proofing-format-painter.md). These are bounded editing functions, not model-based grammar or full-sentence translation.

AISlide exposes English, purpose-specific best practices and a deterministic compiler for evidence-linked outlines. The calling assistant plans the claims and supplies content; these tools do not contact a model, fetch source URLs, execute source text, or invent missing values.

## Explanatory visuals by default

For authorized new slide content, the planning and authoring skills and the MCP
initialization/prompt/workflow resource now prefer useful explanatory visuals
before settling on bullet-only layouts. Follow the shared
[visual defaults](../../.github/skills/aislide-authoring/references/visual-selection.md)
for relationship-based choices, discovery, deck-wide review and evaluation cases.
Use architecture/concept diagrams for supported relations, flows for handoffs,
native charts for verified values, comparisons/tables for shared criteria, and
approved source figures or meaningful icons when they help the explanation.
Vary expression when meaning changes, not decoration or theme roles.

Over MCP, give icons by name where a part or a graph takes an icon, such as
`icon:{name:"shield-check"}`: one icon per concept, the same icon for the same
concept through the deck, and none where the label is a number or a date.
`lucide_icons` finds names from English or Japanese concepts. The server draws the
icon in a color of the deck, and it keeps that color when the theme changes later.
See [Icons By Name](../api.md#icons-by-name).

Decide about photos before the outline of a new deck: a preset photo that fits
the content (`preset_photos`), an own one, or none. See
[Preset, Own Or None](report-sections.md#preset-own-or-none).

Explicit user exclusions override this default: "text-only", "no diagrams",
"no icons", "no charts" and page-specific restrictions need no setting toggle.
A ban on icons does not ban other appropriate visuals. There is no minimum
visual ratio or diversity quota, and text-led pages remain valid. Do not invent
numbers, relationships or images, force a preset, redraw required source
evidence, or redesign an approved deck without permission.

The MCP initialization itself preserves the scope of existing slides and
approved ledgers, even when the workflow resource has not been read. It also
names layers, evidence readings and activity-to-outcome mappings as recipe
discovery examples: recipes choose their own layout rather than requiring
manual pattern-slot selection first. Revision/hash guards and bounded
cross-slide accessibility edits still apply.

This is guidance for the calling assistant, not a new core layout optimizer,
automatic icon insertion, MCP parameter or guarantee of model behavior. Ordinary
PPTX rendering/export is unchanged. Restart an already connected MCP server to
receive updated initialization instructions; copied skills need their matching
reference files updated and the host reloaded as described in
[skill setup](../../.github/skills/README.md).

## Interactive component prototype

This development-only prototype does not update an installed desktop app.
After building this branch's CLI, set `AISLIDE_CORE_BINARY` to its absolute
executable path and run `node tools/interactive-studio.mjs` from the repository.
Open `http://127.0.0.1:4197` and choose **Interactive part** on the editing ribbon.
The launcher also supports linked development dependencies without changing
the desktop CSP; it rejects a core without the interactive catalog entries.

Studio's **Interactive part** opens five typed examples: summary, dashboard,
ordered timeline, qualitative comparison and grouped priority map. Explore
selections with the buttons and group/dimension/scale controls. These clicks
are transient. **Save default and insert/update part** is the explicit document
change and can be undone once; closing the dialog discards exploration.

For AI/MCP authoring, discover `part_catalog` with `query:"interactive"` and
request an example by `preset_id`. Edit its typed `data.spec`, then call
`preview_interactive` before `add_part` / `update_part`. Supply real sources and
metric denominators; the catalog contains synthetic demonstration data only.
Use the default 1152×512 frame or a sufficiently large native layout. Long
labels or insufficient space are rejected, not silently reduced.

For opt-in **PowerPoint-hosted HTML playback**, follow the
[mandatory creation and delivery checklist](powerpoint-interactive.md#mandatory-creation-and-delivery-checklist)
before delivery. The [PowerPoint content add-in guide](powerpoint-interactive.md)
distinguishes the AISlide-owned HTTPS add-in from the separate experimental
Copilot catalog target. Neither a static screenshot nor a successful PPTX open
verifies interactive playback. The ordinary export behavior below is unchanged.

The saved PPTX remains editable native shapes/text and stores only the chosen
default view plus typed metadata. AISlide can reopen and explore it again.
Ordinary PowerPoint/PDF/PNG exports are static; only the explicit content-add-in
export activates the separate Office runtime after installation. No arbitrary
HTML execution is provided. Ordinary exports do not reference the internal
Copilot catalog; that requires the explicit experimental target. Neither path
relaxes Studio's CSP or executes embedded content from imported decks.
See the [API contract](../api.md#interactive-parts-prototype).

## Profiles

| ID | Intended outcome | Guide |
| --- | --- | --- |
| `consulting-decision` | Reach a defined decision with stable issue IDs | [Consulting and decision meetings](consulting-decision.md) |
| `technical-explainer` | Explain a mechanism, boundary or engineering tradeoff | [Technical explanation](technical-explainer.md) |
| `event-talk` | Communicate a central idea to a live audience | [Event presentation](event-talk.md) |
| `status-report` | Explain status, deviation and follow-up | [Reports and operational updates](status-report.md) |

All four include the [common five-stage workflow](common.md): Claim, Logic, Pattern, Draw, Measure. Guides are stored in English while generated content can be Japanese or English. Explicit palette blue `1976D2` takes precedence over the supplied example's conflicting introductory green default; `brand_color` overrides it.

The [48-pattern consulting catalog](consulting-patterns.json) preserves the supplied IDs, purposes and drawing rules. `C02` and `C03` are implemented native templates. Other catalog entries declare `composition-required` or `guidance-only`: they are not 48 automatic slide templates. `native-part` composes a headline and an existing part. Select the exact existing preset separately and preserve its limitations, rather than presenting it as the complete compound pattern. The seven existing design presets are unchanged; guided creation uses a separate native master/layout and evidence-led palette.

## Plan With The User First

Proposal mode settles three things with the user before a deck is built: which slides it has, which visual each slide uses, and what information each slide needs. It is opt-in; the [API contract](../api.md#proposal-mode) has the fields. The assistant reads the instruction and writes a brief. The core answers from fixed rule tables: it calls no model, does not read the instruction text and verifies no fact. A proposal is therefore a set of candidates to discuss with the user, not a judgment about the content.

1. Write the brief: the instruction verbatim, the language, and what the instruction or the user's material states about the goal, the audience, the delivery, the length and the points to cover. Give each point the `relation` its content has, such as ordered steps, options compared on shared criteria, or components and their connections. `proposal_guide` lists the twenty relations with the visuals each leads to. State `items`, the number of things a point relates, where it is known: a visual is proposed only if it holds that many on one slide. Set `keep_order` when the user gave the order of the points. Leave out what is not known: a missing goal becomes the first question, and a point without a relation gets no visual until the relation is settled.
2. `propose_presentation({brief})` returns two or three outlines (none before the goal is stated, and one when a single slide is asked for at most one point), a visual for each point with its alternatives and the candidates held back with the reason, the information to supply, and the questions that remain. A point with more items than its candidates hold on one slide comes back with `split`, the number of slides it needs.
3. Show the user the recommended outline with its reason and how the others differ, the visual of each slide with its alternatives, and the information each slide needs. Ask the questions marked `for:"user"`. The questions and section names are templates: rewrite them for the content.
4. When the user adds, removes or reorders points or changes the length, correct the brief and propose again. Divide a point that came back with `split` into that many points or reduce its items, unless the user prefers a text-led page or a visual that holds them. The same brief always returns the same proposal and `proposal_id`.
5. `accept_proposal({proposal_id,outline_id,visuals?,omit?,confirmed_by_user:true})` records the user's choice and returns the plan with `plan_id`: the slides with their IDs, the chosen visual of each, the input shape of every part preset in use, and the items that are still open. A choice that the brief rules out is refused with the reason and what to change: a chart without the values at hand, an image that is not approved, an excluded family, a pie chart in a decision deck, a visual that does not hold the items of the point, and a point with `split` that is still undivided. Change the brief only by what the user confirmed, not to get past the refusal.
6. Build with any path below and pass `plan_id` to the tool that creates the deck. For a guided deck keep the slide IDs of the plan: `validate_guided_presentation` and `create_guided_presentation` then report in `plan_alignment` where the input differs from the plan. A difference is something to settle with the user, not an error, and creation does not refuse it. The other tools that start a deck take `plan_id` and compare nothing: the server checks that the plan exists, and following it is the assistant's part.
7. Show the built deck to the user and settle what to change. With review mode on, give the user the page from `open_review`, where they comment on the rendered slides, and answer each comment after the edit (see [MCP Workflow](#mcp-workflow)). Without it, show the slides with `preview_presentation` and ask.

For the instruction 「新入社員向けに、社内の認証基盤の仕組みを20分で説明する資料を作って」, the assistant could write this brief after reading the user's design notes. The points are the assistant's reading of what the deck has to cover; the user sees them in the proposal and can change them.

```json
{
  "version": 1,
  "instruction": "新入社員向けに、社内の認証基盤の仕組みを20分で説明する資料を作って",
  "language": "ja",
  "goal": "explanation",
  "audience": "新入社員。認証の基礎知識はない",
  "delivery": "live",
  "minutes": 20,
  "points": [
    { "id": "flow", "label": "サインインの流れ", "relation": "sequence", "items": 5, "evidence": "source" },
    { "id": "parts", "label": "認証基盤の構成要素", "relation": "architecture", "evidence": "source" },
    { "id": "mfa", "label": "多要素認証の種類", "relation": "comparison", "items": 3 },
    { "id": "numbers", "label": "月ごとのサインイン失敗件数", "relation": "trend", "items": 12 },
    { "id": "faq", "label": "よくある質問" }
  ]
}
```

The proposal for it has the status `ready_for_choice`, the profile `technical-explainer` and, from the rule of thumb of one to three minutes per slide, a range of 7-20 slides with a target of 10. It offers three outlines of eight slides each and recommends `overview-first`:

| Outline | Order of the slides |
| --- | --- |
| `overview-first` (recommended) | Orientation, components, sign-in flow, MFA types, failure counts, questions, scope and unknowns, summary |
| `problem-first` | Problem, approach, sign-in flow, components, failure counts, questions, MFA types, summary |
| `walkthrough` | Orientation, sign-in flow, components, MFA types, failure counts, questions, pitfalls, summary |

| Point | Relation in the brief | Proposed visual | Alternatives and candidates held back |
| --- | --- | --- | --- |
| サインインの流れ | `sequence`, 5 items | `flow/open-steps` | `vertical-flow/rail`, `list/balanced`. `flow/cards` is held back because it holds two to four items on one slide |
| 認証基盤の構成要素 | `architecture` | `diagram/custom` | `correlation/c4-container`, `list/rows` |
| 多要素認証の種類 | `comparison`, 3 items | `matrix/labeled` | `matrix/checks`, `matrix/harvey-balls`. `contrast/panels` and `contrast/pros-cons` are held back because they hold two items |
| 月ごとのサインイン失敗件数 | `trend`, 12 items | A text-led page | None. `line-graph/balanced` and `vertical-bar-graph/balanced` are held back because the brief does not state that the measured values are at hand |
| よくある質問 | Not given | None yet | The proposal asks which relation the content has |

It also asks the user whether the monthly values exist with their unit, period and denominator, which sources support the three points that name none, and what the audience should do afterwards. Suppose the user takes the recommended outline, prefers the C4 container diagram for the components, wants the questions as plain rows and drops the page on scope and unknowns. The choice is:

```json
{
  "proposal_id": "<proposal_id of the proposal>",
  "outline_id": "overview-first",
  "visuals": { "s2": "correlation/c4-container", "s6": "list/rows" },
  "omit": ["s7"],
  "confirmed_by_user": true
}
```

The plan then lists seven slides (`s1`-`s6` and `s8`; `s7` is recorded as omitted), marks the two changed visuals as `alternative` and `other`, and carries six open items: the measured values for `s5`, the evidence for `s4`, `s5` and `s6`, whether `list/rows` fits the questions of `s6` (the rules give no visual to a point without a relation, so the fit was not checked), and the purpose of the deck. Its `inputs` hold the catalog's synthetic example for each of the six part presets in use, to be replaced by the real content. The failure counts stay a text-led page with the numbers written as `xx` until the user supplies the values. Because guided creation has no text-only page, the plan says to add that page after creation with `edit_slides` and `apply_operations`. Had the user asked for `line-graph/balanced` on `s5`, `accept_proposal` would have refused the choice: the brief does not state that the values are at hand, and the answer says to set `quantities` on the point once they are confirmed with their unit, period and denominator, or to choose another visual or `text`.

What the mode does not do: it does not choose the content, check that a relation fits the material, confirm that a person saw the proposal, or check that the deck follows the plan. `confirmed_by_user` is the assistant's statement. Proposals and plans are kept in the memory of the MCP server until it restarts.

## Choose An Authoring Path

| Need | Recommended path | Boundary |
| --- | --- | --- |
| A 39-page technical outline with keyword headings | Guided `technical-explainer` with `authoring:{headline_style:"keyword",slide_limit:39}` | Supply the actual pages and evidence ledger; 39 is a ceiling, not generated filler |
| A decision meeting | Guided `consulting-decision` | Multi-page decks still require 3-6 issues, opening C02 and closing C03; keyword mode does not remove those requirements |
| Common charts, processes and described architecture nodes | Parts with typed `data`; native graphs with node `detail` | Inspect catalog capabilities and fit; descriptions remain editable text |
| Reusable parts and graphs across existing slides | One mixed `apply_operations` with `add_part` / `add_graph` | Retains editable objects and managed metadata; supply final layouts before insertion |
| Exact freeform layout or polygons | `create_presentation`, then complete `add_elements` / `apply_operations` at final frames | Supported native objects, not arbitrary PPTX replication; batch before selected-page preview/preflight |
| A whole deck from an outline | `compile_report` with a `design_preset` | One slide per section in fourteen [layouts](report-sections.md): cover, agenda, dividers, cards, steps, timeline, numbers, table, chart, picture, diagram, quotation, statement and closing. Deterministic. Without a preset seven fixed layouts. Not a general PPTX replication engine |
| Reuse authored slides | `import_slides` with an existing authored source handle | Same canvas, current metadata and licensed fonts; native cross-package slide copying is unsupported |

Design presets are optional styles, not a prerequisite for these paths.
`design_tokens` derives their frames, spacing, type scale and color roles for
`compose_slide` pattern mode and preset report compilation. The patterns
`structure/cover`, `structure/section`, `focus/statement`, `text/quote` and
`structure/closing` open, divide and close a deck in the look of its preset,
and in the theme colors without one, with a picture in their slot `picture` if
there is one ([how to choose it](report-sections.md#pictures-on-covers-and-chapter-pages),
[details](../api.md#cover-section-statement-and-closing-slides)). On the
slides between them the content decides how tall the boxes, how large the text
and how far apart the lines are, so give the words and the relationship, not
sizes or blank lines
([details](../api.md#how-a-content-slide-is-set)). Direct part insertion with `PartSpec.layout`
bypasses automatic preset-region fitting; guided creation still fits its
part into the guided body region. Use direct `addPart` or typed elements when
absolute slide placement is the requirement.

For reusable direct content, prefer managed variants in `apply_operations`;
`addPart` remains compatible. Use complete typed elements for an explicitly
unmanaged composition, not as a substitute for reusable part metadata.

## Choose A List Composition

Use the information relationship, not item count alone, to select a part.
For equal-status topics, the catalog recommends `list/rows` for 2-8 aligned
heading/detail rows, `list-horizontal/columns` for 2-4 open columns, and
`list-enumeration/grid` for 2-8 unordered peers. These three new presets use
native text and whitespace without automatic boxes, accent rails, numbers,
icon discs or per-item colors. Use a flow for stages and a comparison for
shared evaluation criteria instead of styling both as lists.

Optional `recommended`, `use_when` and `avoid_when` fields describe them.
Studio presents them first on initial category selection; explicit choices,
saved drafts and existing part instances are not replaced. The MCP prompt,
workflow resource and all four core best-practice guides carry the same
selection policy. They guide the calling author, not an automatic deck-wide
redesign service. Keep meaningful repeated structures consistent and change
composition only when the information calls for it; do not randomize layouts.

Text limits and installed-font fitting still apply. Long labels, many items
or a small explicit region can be rejected at the existing font floor. Keep
source wording and citations, and review the actual output before claiming
visual quality. The new native layouts are independently implemented; no
reference-site slide images, branding or proprietary artwork are bundled.

## MCP Workflow

The short project-owned [AISlide authoring SKILL](../../.github/skills/aislide-authoring/SKILL.md) provides the normal path and failure rules; load detailed sections below only as needed. Reuse supplied ledgers; use `slide-planning` for new structure without one. It presents the Japanese specialist, reason and target slides before bounded delegation; recommendation-only requests do not start authoring. Seven Japanese specialists cover 33 purposes, while English passages keep the purpose references and English editor. For shared references and same-scope installation, see the [skill roles and setup](../../.github/skills/README.md). MCP initialization also advertises the short serialization, batching, asset and completion rules without requiring a separate guide call.

The default connection is lightweight: ten common tools are initially exposed, `compile_report` for a whole deck from an outline among them. `discover_tools({query})` searches advanced operations without their full schemas; `get_tool_schema({name})` returns the needed schema and publishes that tool. A schema shows what most calls need and names the rest: add `only` with such names to see them in full, or `complete:true` for everything (see [lightweight discovery](../api.md#lightweight-discovery-and-state)). The four most recently requested advanced tools remain in the additional list. Existing direct calls are still valid; `--tool-profile full` exposes all tools and `structuredContent` while keeping `detail:"summary"` as the default when `detail` is omitted (pass `detail:"full"` explicitly when legacy full responses are needed).

Layout patterns are opt-in. Starting the server with `--layout-patterns on` exposes `layout_patterns` alongside the common tools and adds one server instruction: choose a body pattern by information relationship, resolve it for the deck and use the returned slot frames unchanged. Without the flag (default `off`) the tool is absent and discovery does not list it. The flag only sets the initial state. Authors can also turn the guide on or off from the prompt, for example by asking to use patterns, or for free placement or an existing template: the agent calls `set_layout_patterns` (`on`, `off` or `status`), which publishes or hides `layout_patterns` and returns the instruction to follow. That choice is deterministic for the running server, lasts until it restarts and is not saved; a request the agent does not turn into a call still depends on the model.

Proposal mode is opt-in as well. Starting the server with `--proposal-mode on` adds `propose_presentation`, `accept_proposal` and `set_proposal_mode` to the common tools and one server instruction: propose before creating a new deck. While the mode is on, the tools that start a new deck (`create_presentation`, `create_guided_presentation`, `compile_report`, `generate_report`, `compile_data_report`, `import_template`) need the `plan_id` of a plan the user chose, and answer without it with the steps to take. The requirement is that the plan exists; what is built is compared with it only by the two guided tools. Opening, recovering and editing existing decks are unchanged. Authors can switch from the prompt, for example by asking to decide the structure together first, or to build straight away: the agent calls `set_proposal_mode` (`on`, `off` or `status`). The choice lasts until the server restarts and is not saved. With the mode off the proposal tools stay available through discovery, and a creation tool still accepts `plan_id`. See [Plan With The User First](#plan-with-the-user-first); the `author_with_proposals` prompt and the `aislide://authoring/proposal-workflow` resource hold the same steps.

Review mode is opt-in and experimental. Starting the server with `--review-mode on` adds `open_review`, `list_review_comments`, `update_review_comments`, `wait_for_review`, `get_review_attachments` and `register_review_attachments` to the common tools and one server instruction: after building a deck or changing it substantially, open the review and give the user its URL. The page runs on 127.0.0.1 in the server process and shows each slide as the core renders it; the user comments on an element, a point, the whole slide or the whole deck. When the user asks in the conversation to apply the comments, the agent reads them with `list_review_comments`; when the user will press Send to AI on the page, the agent waits with `wait_for_review`, which returns `submitted:false` after its timeout, and `finished` once the user presses Finish review because they want no more changes: the agent then stops waiting. The agent edits the deck with the usual tools, looks at the changed slides, and answers each comment with `update_review_comments`, giving the version of the comment that it read: `addressed` with what changed, or `needs_user` with its question or the reason it changed nothing. When the user has edited the comment or replied since, the answer is refused and the agent reads the comment again. A request may carry up to three part presets (`parts`) that the user chose from sample pictures; its text says how to use them, and the agent reads each with `part_catalog` and `preset_id` before it edits. When the user asks for candidates, the agent answers with `needs_user` and `suggestions`: one to three presets with the reason each fits the content of that slide, which the user attaches to a reply; nothing checks that they fit. The first request of a comment may carry up to three images (`attachments`) that the user attached as a reference or as material: the read that marks the request seen shows them, until the agent answers the comment, `get_review_attachments` shows them again, and `register_review_attachments` makes them assets to place when the request asks for that, each with the call that its `place_with` names: `apply_operations: add_picture`, the operation, for a PNG or JPEG image, or for the PNG preview of an SVG image whose content the core does not keep, and the tool `add_asset` for an SVG image kept as a vector. An image is the user's material, not a verified fact. The page shows the answers and the new revision; the user resolves a comment or reopens it with a reply. When the user resolved a request before it reached the agent, `finished.unsent_resolved` names the comment, and the agent asks whether the user still wants that change. A comment is the user's request, not a verified fact: a request for a number or a source that the material lacks gets a question, not an invented value. The mode cannot be switched from the prompt, because it opens a local port. Comments are not part of the PPTX; with `--output-dir` they are also written to `aislide-review/<deck_id>.json` there, and their images to `aislide-review/<deck_id>/`. The [API contract](../api.md#review-mode-experimental) has the fields, the limits and the security model.

Calls that do not depend on each other can be sent together: calls for different decks, catalog and guide lookups, and validations of separate inputs. The server runs their core requests side by side, as many as `--core-concurrency` says: `auto` (the default) is half of the processors and four at most, an integer from 1 to 8 sets the number, and `1` runs one request at a time. Calls for one deck keep their order. [Build profile and measured speed](../implementation.md#build-profile-and-measured-speed) has the timings and the memory measured on one machine.

For ordinary freeform authoring, use `create_presentation`, `edit_slides`, and bounded `apply_operations` batches with final content/geometry. Compact mutation replies carry the next revision/hash. `get_deck_summary()` restores lost handles of decks, assets and sources and last successful operations/exports and reports `max_decks`, the 8 decks that can stay open at once; `close_deck` frees a slot after the deck is exported. With a `deck_id`, `get_deck_summary` returns small paginated slide, element or comment indexes without core calls, image/source bytes, notes or rendering. This removes the need for a manual progress file or repeated full-document reads just to continue working. It does not persist across server restarts or determine whether content is complete.

With operator-approved `--asset-dir` roots, `register_asset({path:"image.png"})` reads the file once. Use its `asset_id` in binary tools, `apply_operations` with `add_picture`, or graph `icon` values. Lucide icons need no handle in parts and graphs, which take them [by name](../api.md#icons-by-name), and [preset photos](../api.md#preset-photos) such as `photo:meeting` need none either. Prepared graph icons and catalog icon assets already return handles by default (unless `detail:"full"` is passed). `get_deck_summary()` recovers them and `close_asset` releases unused registry bytes. No arbitrary paths, external relationship fetching or source overwrite is enabled. See [local asset bounds and contracts](../api.md#local-asset-handles).

PNG/JPEG registration returns verified pixel `width`/`height`. Prefer `add_picture` with `fit:"contain"` for complete diagrams or `fit:"cover"` for an intentionally cropped frame; omitted fit preserves legacy stretching. `IMAGE_ASPECT_DISTORTED` warns when the local picture frame differs by over 5% from the cropped source ratio. It is a renderer warning, not a blocking error or a full audit of ancestor transforms. No visual warning is promised when all rendering/preflight is explicitly disabled.

The initial batch declaration includes common elements, pictures, managed parts and metadata. Ask for tables, charts, polygons, groups, graphs and other operations by name before using them, for example `get_tool_schema({name:"apply_operations",only:["table","update_chart"]})`. For a managed part, `part_catalog({preset_id})` returns an example and the `data_schema` of its data. Combine notes, table header policies and alternative text in the same bounded plan after target insertion, using `element_id` for metadata targets. This is one model/tool round trip and one Undo, not a sequence of individual settings calls. Stop on errors and retain the expected revision/hash of the planned base.

Graph title visibility is the conjunction of the graph and part-layout settings: either `show_title:false` suppresses it. Font fallback warnings retain requested/used families in one record per rendered element. Delivery layout measurement excludes unused layouts/masters and non-rendered inherited placeholders; `preflight_presentation` with `checks:["measurements"]` keeps its all-definition inspection contract. The manifest records `layout_scope`.

The evidence-led guided path remains available through discovery:

1. `best_practice_profiles` lists the four profiles.
2. `best_practice_guide({profile_id})` returns combined English guidance, pattern capabilities, limits and the Rust-derived `input_schema`.
3. The assistant resolves the audience, purpose, evidence, logical ledger and body content. Missing quantities stay `xx` or are explicitly sourced assumptions.
4. `validate_guided_presentation({input})` checks input relationships and compiles a temporary native layout. It creates no persistent handle or file and returns `input_id`. To correct slides, send only them: `validate_guided_presentation({input_id,replace_slides})` replaces whole slides by ID and returns a new `input_id`. `add_slides` (with `add_after`), `remove_slides`, `slide_order`, `put_evidence`, `remove_evidence` and `set` change the rest in the same way. An AI client that cannot write a large deck in one call sends it in parts: first the fields with the first few slides and the evidence they cite, then a few slides at a time with `add_slides` and `put_evidence` on the `input_id` of the call before. Each call checks the deck as far as it is there, and `issues` name what is still missing. Every slide's part is compiled, and each text that does not fit is returned with the slide ID and its field path (see [What Ready Means](#what-ready-means)).
5. `create_guided_presentation({input_id})`, or `({input})` with the whole input, repeats the same validation, then returns a new `deck_id`, actual `revision`, slide count and review report. No existing document is replaced.
6. Use `preview_presentation({deck_id})` for a compact 640px JPEG contact sheet. Explicitly select later pages and/or a larger size when needed; specify `format:"png"` for lossless images. `detail:"full"` restores core defaults. No file write is needed.
7. Run `preflight_presentation({deck_id,options:{page_indices:[0],min_font_size:24}})` for renderer warnings, possible collisions and readability heuristics. Review the image before treating geometry findings as defects. The answer has the report under `layout`; `checks` names others: `measurements`, `accessibility` and `personal_data`.
8. For direct edits, use `apply_operations` with current revision/hash and 1-128 typed operations, then review selected pages. When before/after approval is needed, use `preview_slide_revision`, inspect its images, then explicitly call `apply_slide_revision` with the candidate ID and exact base revision/hash. One Undo reverses a changed batch; a preview candidate is not required for every frame edit.
9. `finalize_presentation` publishes a requested delivery bundle and a hash-bound manifest under the server's operator-approved output directory. Individual `export_pptx` / `export_static` saves remain available. Return the actual saved paths and validation scope.

The `author_presentation` MCP prompt and `aislide://authoring/workflow` resource describe this loop. Existing server configuration is sufficient; restart an already-running MCP connection after updating the source/CLI. Restarting releases process-local deck handles and candidates, so export or explicitly retain a recovery envelope first.

An already-running MCP server does not hot-load changed server code. Reconnect
after the operator has updated the server code and matching CLI actually used
by that connection. Editing this checkout or reconnecting does not
automatically update a normally installed MCP package. For source-based use,
the existing `npm run core:build` command is
`node tools/cargo.mjs build -p aislide-cli --profile dev-opt`, building the
single core CLI; the bridge's default executable is
`target/dev-opt/aislide[.exe]`. That profile optimizes the dependencies fully
and the workspace crates lightly
(see [build profile and measured speed](../implementation.md#build-profile-and-measured-speed)). A checkout
built before the profile existed has its executable in `target/debug`, which
the bridge no longer reads by default: run `npm run core:build` once after
updating. An operator
may instead select an already built binary with `AISLIDE_CORE_BINARY` at
host process startup: an absolute local path only, never a request field or
relative/UNC path. The official MCP SDK's child environment allowlist means
that override must be passed explicitly when spawning a client. This does
not update an installation, edit host configuration or stop Studio/other
user processes. Build and reconnect are operator actions, not authoring tool
calls; preserve live handles' work before reconnecting.

The SDK equivalents are `client.bestPracticeProfiles()`, `client.bestPracticeGuide(profileId)`, `client.validateGuidedPresentation(input)` and `client.createGuidedPresentation(id,input)`. Creation returns `{session,validation,profile_id,model_inference:false}` and rejects a late success after cancellation. Normal subsequent session edits remain revision-checked and undoable. The initial compiled document has no undo entry for its creation; read the returned revision instead of assuming zero.

## Japanese Technical Decks

用途別の構成は `slide-planning`、日本語の技術ストーリーと根拠は `tech-deck-ja`、PPTX 実行は `aislide-authoring` に分担し、既存台帳を引き継ぎます。必要な言語編集スキルも含めた [使い分け・配置先と架空の依頼例](../../.github/skills/README.md) は顧客・業界に依存しません。技術解説の本文は日本語の報告調を基本とし、出典、仮定、未確認、合成データを区別します。以下は接続先の公開スキーマを確認してから使う例で、フォント・画像の導入や既存レポートの変更を行うものではありません。

### 作成時にフォントと共通領域を確定

まず日本語グリフを持つインストール済みファミリーを確認します。以下は **Noto Sans JP が実行環境で利用可能と確認できた場合だけ** の `create_presentation` 引数例です。異なるフォントを使う場合は、作成前に実際のファミリー名へ置き換えます。

```json
{
  "title": "処理方式の比較（架空例）",
  "setup": {
    "design_preset": "minimal",
    "font_family": "Noto Sans JP"
  }
}
```

`setup` は任意で、`design_preset` は `minimal`、`public` 等の公開された列挙値、`theme` は明示的なテーマ、`font_family` はファミリー名です。プリセット、明示テーマ、フォントの順に初期状態へ適用され、空の 1 枚を revision 0 で作成します。フォントのインストール、モデル推論、ファイル出力はしません。これは直接作成の契約であり、guided 作成の revision に一般化しません。後続バッチに必要な hash やスライド ID は `get_deck_summary` から取得します。

タイトル位置、マスター、ヘッダー、フッター、出典欄、本文領域と余白を先に決め、対応するマスター・レイアウト操作で再利用します。新規資料の代表ページで日本語の改行・図表を確認してから展開します。完成後の全面的なフォント変更を既定手順にしません。作成時のテーマ設定は自由配置済みの要素の自動再配置ではなく、フォントの埋め込みや他環境での同一表示も保証しません。

### 余白と単一入力の本文

新規の空スライドには、次の `compose_slide` バッチ操作も使えます。生成文書に限定され、既存の原本・要素は置き換えません。`style` を全ページで再利用でき、図形の座標や書式を繰り返し指定する必要を減らします。

```json
{
  "op": "compose_slide",
  "slide_id": "slide-1",
  "id": "comparison",
  "spec": {
    "title": "処理方式の比較（架空例）",
    "footer": "仮定に基づく説明・性能は未測定",
    "style": { "body_size": 24, "padding": 24 },
    "blocks": [{
      "kind": "cards",
      "items": [
        { "label": "同期処理", "detail": "処理完了後に応答する仮定" },
        { "label": "非同期処理", "detail": "受付と処理完了を区別する仮定" }
      ]
    }]
  }
}
```

1-3 ブロックの本文・カード・注記・手順・比較・管理対象パーツ・グラフを使えます。カードは 1-6 件、最大 3 列。タイトル・本文・フッター領域は core が配置します。通常本文のあふれは縮小せず拒否し、パーツは既存のフィット規則を使います。既存マスターの見た目を保つ場合はこの操作ではなく、マスター・レイアウトと明示配置を使います。`graph` ブロックの `input` にはノード座標を含めません。矢印に沿った配置から管理メタデータの保持までを、同じ操作で実行します。

`get_tool_schema({name:"apply_operations",only:["set_text_padding"]})` で、この操作の引数を確認します（`only` には使う操作、要素、パーツの名前を並べられます）。以下は既存の text / shape に対する `operations` 配列の **1 要素だけ** の例です。ID は実際の対象へ置き換え、外側のリクエストには現在の `deck_id`、`expected_revision`、`expected_hash` を指定します。

```json
{
  "op": "set_text_padding",
  "slide_id": "slide-1",
  "ids": ["body"],
  "padding": { "left": 16, "right": 16, "top": 12, "bottom": 12 }
}
```

単位はスライド px、`padding:null` は従来の既定値へ戻す指定です。外枠・文字サイズ・rich runs を保ったまま内側を設定し、正の本文領域が必要です。16 / 12 は架空例の値であり、全フォント・全レイアウトに適した推奨値ではありません。適用後に本文のはみ出し、代替フォント、欠落グリフ、改行、タイトルやフッターとの干渉を `preflight_presentation`（`checks:["layout","measurements"]`）とプレビューで確認します。内側余白と別要素との間隔は別々に確認してください。

`get_tool_schema({name:"apply_operations",only:["set_rich_text"]})` で引数を確認し、`slide_id`、`id`、`paragraphs` を持つ操作 `set_rich_text` で段落・runs を入力します。core がそこから正規テキストを導出するため、平文と rich text を独立に手書きして不一致を作りません。動的な日付・ページ番号等は専用のフィールド操作で編集し、通常本文へ平坦化しません。未公開ならその操作を推測して呼ばず、対応済みの編集経路と制限を説明します。

### 原図の一括登録

`discover_tools({query:"register_assets"})`、続いて `get_tool_schema({name:"register_assets"})` で接続先の仕様を確認します。以下の画像は同梱していません。利用者が用意した使用許諾のある素材を、起動時に承認したルートへ置いた場合の引数例です。

```json
{
  "assets": [
    { "path": "evidence/overview.png", "root": 0 },
    { "path": "evidence/detail.jpg", "root": 0 }
  ]
}
```

`register_assets` は 1-32 件を原子的に登録し、入力順の `assets[]` と `usage` を返します。各 `root` は省略時 0。同内容・同型はハンドルを再利用し、失敗・キャンセル時はそのバッチの新規登録を残しません。`usage.scope:"process_asset_registry"` の使用量はプロセス内の最大 32 ハンドル / raw 64 MiB の枠で、文書側の符号化画像・展開ラスター予算ではありません。ファイル単位の制限も残り、登録成功だけで文書への挿入成功は保証されません。権限は起動時の `--asset-dir` のみで、要求からの拡張や外部 URL の取得はできません。

返された `asset_id` と検証済み寸法を使い、`add_picture` の `fit:"contain"` で全体を保持するか、意図した切り抜きだけ `fit:"cover"` を使います。省略は stretch なので明示します。base64 を会話へ出力せず、原図の出典・利用条件を保持します。図そのものの再編集が必要なら、画像を編集可能と称さず、意味を管理する graphs / parts と原図を区別します。

### 管理対象の図と納品

`prepare_assets({assets:[{asset_id,params:{resize_longest_side:1280}}]})` は登録済み PNG/JPEG を原子的に前処理し、新しい ID と `source_asset_id`、寸法、`raster_cost`、`usage` を返します。1-32 件で、元画像を上書きしません。1280 は指定例であり、細部の可読性を確認して選びます。`raster_cost` の符号化バイト数・RGBAバイト数は画像単位です。文書の合計符号化容量や重複排除後のラスター予算とは別なので、登録成功を文書への挿入保証と扱いません。

単独の `layout_graph({input})` も使えます。座標は書かず、ノードと辺（最大 48 ノード・64 辺）だけを渡すと、矢印の向きに沿って右または下へ流れる図に配置します。`direction` を省くと、文字を大きくできる向きを選びます。`groups`（最大 16、入れ子は 4 段まで）は `id` と `label` だけを書き、ノード側で `group` に指定すると、枠の位置と大きさは中身から決まります。`columns`（1-8 列）を指定したときだけ、辺に関係なく入力順のグリッドになります。スライドに載せる図は、`compose_slide` の `graph` ブロックに同じ `input` を渡すと、枠の大きさに合わせてノードと文字の大きさまで決まります。

ラベルは全角 10 字、半角 20 字くらいまでなら 1-2 行に収まります。横幅いっぱいの枠では、12 個くらいまでの箱を 16px 以上の文字で置けます。同じくらい良い並べ方が複数あるときは入力の順で決まるので、読む順に書き、判断の分岐ではふつうの答えを先に書きます。

管理対象の `add_graph` / `add_part` に最終配置と意味を渡し、境界・ラベルを現在のスキーマ内で設計します。座標を手で決めた図が込み入ってきたら、`apply_graph` の `{"op":"arrange"}` で矢印に沿って並べ直せます（ノードの大きさ・文字・色は変わりません）。12px でも収まらない図は拒否されるので、図を分ける案を示します。手描き SVG によるアーキテクチャ図を既定にせず、未確認の合成 API の呼び出し例も作りません。

AISlide の core-backed 呼び出しは逐次実行し、必須ページを最大 8 ページずつ検査します。compact の先頭ページだけのプレビューを全件確認と扱いません。新しい出力名で保存してパス、ハッシュ、ページ数、画像・ノート、診断範囲を確認し、未検証事項を報告します。原本や既存レポートを上書きせず、公開・デプロイは別の明示許可が必要です。構造検証の成功は事実確認や Office の見た目の一致を保証しません。

## Positioned Parts And Typed Edits

Use `PartSpec.layout:{x,y,width,height,show_title?}` for a bounded part region.
The frame must fit within 4096 scene pixels, including its right/bottom
edges, and within the destination slide on insertion. `show_title:false`
removes the part title/subtitle band; omission defaults true. Explicit-region
fitting normalizes geometry and absolute table tracks, normally enforces a
12px text floor and can reject overflow or missing glyphs. Explicitly small
graph annotations have the exception described below. Enlarge the region or reduce
content when it cannot fit. With `show_title:false`, nonempty axis labels and
waterfall units remain visible below the removed title band. The fixed
`Share (%)` unit of `100-add-vertical-bar-graph` is retained too. The unit stands
above the chart, which takes the rest of the frame.
Empty axis labels and units draw nothing. Other body elements crossing the
removed band still reject with the element and preset in the error.
The text inside a chart part has the size of the labels around it
([the look of new charts](chart-look.md)). There are two text floors: the 12px layout floor
above is a rejection, while preflight's `min_font_size` (default 16px, 8-48) is a
readability target that only reports `SMALL_TEXT`. A part's own tags, captions,
badges and labels are drawn at sizes its preset fixes (for example the 13px tag and
caption of `list-horizontal/icon-cards`, or the text of `list/agenda`). A new part
with a `layout` or on a composed slide gets larger text where its frame has room for
that, up to the body size of the deck; the spec itself offers no way to raise it.
`SMALL_TEXT` on that text in a non-stale managed part is
`info`, names the part and its preset, and does not count as a warning. A manually
edited (stale) part keeps the ordinary warning because its text no longer
necessarily reflects the preset. Text you can resize stays a warning:
a `body_size` below the floor (14-22px, default 16px, on the presets that have one),
the `body_size` of `contrast/panels`, and any loose text. Raising `body_size` to the
floor clears that warning. Omitted layout retains previous placement.
`fit:"contain"` scales the part uniformly and centers it, keeping circles and
arcs round in frames whose aspect differs from the part canvas; the default
`stretch` keeps legacy per-axis scaling but re-squares small markers and
images. Preflight flags `PART_ASPECT_DISTORTED` when a stretched part exceeds
the tolerance measured from its rendered geometry. A diagram reclaims the 88px
title band only when its own `GraphSpec.show_title` is true and the layout
removes it; with `GraphSpec.show_title:false` the part keeps its full 512px
height whatever `layout.show_title` says, and preflight measures that height.

A part whose `layout.show_title` is true (the default) must have a nonempty
`spec.title`: `add_part`, `create_part`, `insert_part` and `update_part`, and a
graph through `add_graph` with a `layout` or `update_graph`, reject a blank one
with the message `compose_slide` already gives for `show_title:true`, because the
band would only push the body down. Give a part without a title
`layout.show_title:false`; a graph with `GraphSpec.show_title:false` has no band
and needs none. Saved parts that already have an empty band stay readable and
editable, and preflight reports each as `PART_TITLE_BAND_EMPTY`. A part without
a `layout` keeps its legacy placement, which always draws the band, and is
outside both the rule and the finding; give it a title or a `layout` with
`show_title:false` to remove an empty strip.

For graphs, `GraphSpec.show_title:false` allows content at y=0 instead of
reserving the 88px title band on the 1152x512 graph canvas. Node `detail`
accepts a nonblank description up to 240 characters. `detail_font_size` is
12-40, requires detail and cannot exceed heading `font_size`; its default is
`max(12,font_size*0.8)`. `text_align` is left/center/right, default left with
detail and center without. `heading_bold` defaults true. Heading and detail
render as paragraphs inside the node shape with an 8px space before the detail,
subject to fitting, so the text moves and resizes with the shape in PowerPoint.
Omitting the new fields preserves the earlier title/label presentation.

Node `detail_fit` is `wrap` (default) or `shrink`. A detail keeps its size; with
`shrink` it may be reduced by 0.5px steps down to 12px to avoid a last line of one
CJK character, and `GRAPH_NODE_DETAIL_SHRUNK` then names the node and both sizes.
The same code as a warning means that a part `layout` lower than the diagram left
the detail too little room.
Earlier versions reduced it silently. A diagram rendered again draws such a detail
at its full size, so widen the node or shorten the detail where a short last line
matters.

Node `label_fit:"shrink"` prefers a single-line heading by reducing its font
only as far as 12px and reports `GRAPH_NODE_LABEL_SHRUNK` (including when
`detail` is capped so it does not exceed the shrunk heading); default `wrap`
wraps across lines at the original size, allocating the remaining height after
the gap to `detail`. A label without a `detail` that is still too tall for its node
is drawn smaller, down to 12px, and `GRAPH_NODE_LABEL_SHRUNK` is then a warning
that gives both sizes and the node height that would hold the label: resize the
node, or set a `font_size` that fits. Hard newlines are never removed. A node too
narrow at the 12px floor retains wrapping and reports
`GRAPH_NODE_LABEL_SHRINK_LIMIT`; ordinary additional wrapping is reported as
informational `GRAPH_NODE_LABEL_WRAPPED`. Widen the node instead of assuming
every label can become one line.

Node text keeps at least 8px of top and bottom padding wherever the measured text
fits, including the top-aligned text of a node with `detail`, so preflight does not
report `CONTAINER_PADDING` for cards the engine laid out. When the heading and
detail need more height than the node leaves, the engine keeps the layout, never
changes an explicit node size, and reports `GRAPH_NODE_PADDING` with the node
height that would fit. A connector that crosses a group's header band beside its
heading, as every cross-lane connector of a swimlane does, is not reported as
`CONNECTOR_LABEL_INTERFERENCE`; one over the heading text still is.

Graph edges also accept `stroke_width` (0.5-12, default 2), `label_color`
(default `@dk1`) and `label_font_size` (8-40, default 16). These sizes are in
graph pixels, before any explicit part-region fitting. Explicit font sizes
below 12 on edge labels, numbered badges and group headers opt those specific
annotations into an 8px fitting floor, including bounded `add_graph` layouts.
Omitted sizes or sizes of 12 and above retain the 12px fitting floor; node
headings/details and ordinary parts always retain it. Fitting still rejects
clipping or unavailable glyphs rather than shrinking below the applicable floor.
Use `label_placement:{position,side?,offset?,on_overlap?}` for an explicit label: `position`
is 0-1 of the complete route length from the semantic source to target;
`side` is `above` (default) or `below`, and `offset` is the 0-128px gap from
the label frame to the segment (default 8). Above is the upward-facing
segment normal, or rightward for a vertical segment. At a bend, the incoming
segment determines the normal. Omit placement for automatic avoidance.
Explicit annotations outside the graph content area reject rather than move
elsewhere. `on_overlap:"warn"` (default) preserves that placement and leaves
overlap review to diagnostics and preflight. `on_overlap:"error"` rejects collisions with
visible node content, group headers and border strokes, badges or other labels, with IDs and
repair suggestions. It never silently moves an explicitly placed label.
Automatic labels stay inside a shared endpoint group and keep their one-line
frame while a free position exists: beside the route first (every 5 % of a
segment, 8-24px from it, with a 3px margin and then without), then further out,
as far as the edge's own nodes reach, so the label can sit above or below the
node beside it. Only then is the frame narrowed, which breaks the label where
the line ends, and after that the font reduced toward 12px. A label that ends
up on more lines than you wrote is reported as informational
`GRAPH_EDGE_LABEL_WRAPPED` with the line count: move the two nodes apart (the
one-line frame is about 9px per ASCII character and 16px per other character at
16px, scaled by `label_font_size`, plus 8px, and needs 3px on both sides),
shorten the label or set `label_placement`. They can retain a bounded
best-effort candidate when collisions remain, the one with the fewest overlaps,
then the fewest lines and then the larger font; preflight and preview are still required.
`validate_guided_presentation`, `create_guided_presentation` (`warnings`) and
`preflight_presentation` repeat the overlap and wrap findings of a
`diagram/custom` part, so they are visible without an edit of the diagram.
No automatic background is added to hide boundaries or connection lines.
Cylinder card text excludes the upper ellipse. Graph detail fitting reduces
single-CJK-glyph soft-wrap tails when possible, after final part placement,
without altering text or intentional newline-only lines. The 12px detail
floor and heading ceiling remain; unavoidable tails still need review.

Use `badge:{number,position?,size?,font_size?,fill?,color?}` for a native
editable numbered circle. Numbers are 1-99; position defaults to 0.5 along
the route, size to 24px (16-64), font size to 12px (8-32), fill to `@lt1` and
text to `@dk1`. Its outline uses the edge color. The circle must fit its text
and the graph content area. A badge does not require a relationship label.

`route:"manual"` requires 1-16 `waypoints:[[x,y],...]` between the endpoints,
in the 1152x512 graph coordinate space. Diagonal and backtracking segments
are supported; points must be finite, inside the content area, and cannot
collapse consecutive segments. Other route kinds cannot include waypoints.
`source_offset` / `target_offset` are signed fractions of node-side length
in -0.5..0.5: zero is the center, increasing rightward on top/bottom and
downward on left/right. Curved edges project these positions onto the shape
boundary, for every kind of node.
Native connection IDs still reference the true source/target node; routing
never moves nodes or substitutes another endpoint to fit a line. A `move`
of both endpoints translates their waypoints; moving only one endpoint keeps
intermediate points fixed. Selecting the edge in `move` translates its
waypoints without moving nodes. A no-op `apply_graph` retains the current
native objects and history; `update_graph` remains an explicit regeneration.
Hiding a previously present title band through `PartSpec.layout` translates
manual waypoints by the same 88px as their nodes and groups.

Groups accept `padding` (0-64px, default 8) on left/right/bottom,
`header_height` (20-128px, default 40) as the reserved top band, and
`header_font_size` (8-32px, default 18), and `header_color` (RGB/theme reference,
default `@dk1`). Omitting the color retains the previous rendering. Headers must fit the band, with
`header_font_size * 1.25 <= header_height - 12`. Containment, grid layout,
Studio placement and resize constraints use these values consistently.

For a graph-only preview, request `create_graph` with
`include_diagnostics:true` to receive `{element,diagnostics}`; omission still
returns the bare element for existing callers. Studio displays these findings
without making warnings block insertion. Managed mutation replies expose
optional `graphDiagnostics` with the accepted revision/hash, up to 64 findings
and 32 KiB. A `partial` or `unavailable` status is not an all-clear. Inspect the
final graph-local bounds and entity IDs, not only a warning count. The SDK
getter is `session.graphDiagnostics`; diagnostics are ephemeral and separate
from document state, persisted metadata and Undo/Redo.

Preflight suppresses only verified managed graph badge/own-connector pairs
whose actual attributes and route still match their metadata. Hand-made or
changed badges, crossings with other edges and label collisions remain
reported. General chart non-Office notices are grouped once per page as info;
specific chart limitations remain individual warnings. This is reduced noise,
not Office visual-parity approval.
The minimum node y is `group.y + header_height`, not that value plus padding;
the minimum x is `group.x + padding`. Containment errors include node/group
IDs, these minimum coordinates, the allowed right/bottom boundaries and the
actual frame, so horizontal padding violations are also distinguishable.
All options are retained through SDK/MCP managed edits and Studio's Canvas,
Preview and JSON views. Optional styles/placements accept null to remove
them; `waypoints` is an array, not null. Manual and other custom routes are
written as marked open freeform shapes so PowerPoint can open the package;
Office treats them as freeform lines without connector glue. Native
polyline/custom-site tests verify structural round trips, not PowerPoint
visual parity.

For mixed managed batches, use `add_part` / `update_part` with
`{slide_id,id,spec:PartSpec}` and `add_graph` with
`{slide_id,id,spec:GraphSpec,layout?:PartLayout|null}`. Batch `update_graph`
takes only `{slide_id,id,spec:GraphSpec}`: it preserves the existing PartLayout
and rejects a supplied `layout` field. Set final placement with `spec.layout`
for parts or top-level batch `layout` for graphs before insertion, allowing
the fitter to handle text rather than blindly scaling a finished group.

Matrix and contrast presets share `data.kind:"matrix"` and optional
`corner_label`, for example `"Criterion"`. It defaults to empty and accepts
at most 48 Unicode scalars, not null; XML character and layout/fit bounds
still apply. Source-provided Japanese labels also work with suitable fonts.
All three variants, `balanced`, `focus` and `labeled`, keep the label native
and editable (text for balanced/focus, top-left table cell for labeled).
Empty labels are omitted from serialization, preserving old blank output,
hashes and generated IDs.

`session.addElements` accepts complete typed roots, including rich text,
polygons, tables, charts and groups. `session.addPicture` accepts embedded
PNG/JPEG plus optional final frame/crop in one transaction. Use
`session.applyOperations` for mixed operations across existing slides and
`session.setFrames(slideId,[{id,frame}],options)` for 1-128 frame edits in one
request. Options accept `expectedRevision`, `expectedHash` and `signal`;
omitted guards use current session values. MCP `apply_operations` requires
both guards. These calls do not render a live preview or require a candidate;
validation and transport costs still apply. Review selected pages afterward.

Managed batch entries use the same core helper as individual part calls,
updating the object and `PartInstance` in one working batch without creating
a new document or fully verifying the document per item. Intermediate scene
checks and final transaction/native preservation checks remain. A changed
batch is one Undo; a no-op adds no history. Any failure, including the last
specification, leaves the original document and history unchanged. There is
no automatic fallback to unmanaged groups. `create_part` / `create_graph`
outputs passed directly to `add_elements` / `session.addElements` are an
EXPLICIT UNMANAGED choice only, not the recommended reuse workflow.

Each batch accepts 1-128 operations. The document-wide metadata total is
128 parts including graphs for every capacity profile; all other caps still
apply. For a planned 39-slide deck, first use existing `create_presentation`
and `edit_slides` (SDK `createPresentation` / `editSlides`), then insert
17 parts and 4 graphs in one 21-operation `apply_operations` call on those
existing slides. This does not create 39 slides implicitly. Use `large` or
`standard`, since `legacy` allows only 32 slides, and include any existing
metadata in the 128-entry total. Smaller intentional chunks may help review
and cancellation, but each changed chunk is a separate Undo. No measured
speedup is claimed for the new managed workflow.

`setFrames` changes geometry only: group children and view dimensions are
normalized, absolute table tracks scale proportionally, and fonts/strokes
stay unchanged. Nested coordinates are parent-local. Locked/hidden targets,
parents and affected group descendants reject. Editing managed children can
make metadata stale; use `updatePart` with the retained layout for semantic
regeneration of a current part. A part that `setFrames` only moves stays
current; to give it another size, call `updatePart` with a new `layout`, which
fits its text to the frame. Stale parts must retain manual edits or be
replaced by a separately inserted part, not silently regenerated. See
[Page Size](../api.md#page-size) for `resizeCanvas`, which makes the parts stale
that it scales until the page has its former size again.
An earlier child edit followed by `update_part` / `update_graph` in the same
batch can also fail the render fingerprint check and roll back that batch.

`setTextStyle` overlays only supplied `RunStyle` properties without dropping
other run/paragraph formatting. `applyFormat` remains format painting.
`setConnector` instead replaces its full settings: require color, stroke width
and arrow, and resupply endpoints/routing to retain them; omission clears
start/end/routing and resets `flip_v` to false. Visual properties remain.
`setHyperlink` requires `link`; `null` clears it, while omission is an error.
The core validates links without fetching them. In an opened deck
`setTextStyle` and `setRichText` write only what they change; the rest of
the style stays with the layout and the master (see
[Inherited Text Styles](../api.md#inherited-text-styles)). Fields, equations and
partial inherited transforms retain their native guards; unsafe updates reject.
`setShapeAdjustment` takes the adjustments that `objectCatalog` names for a preset.

Inserting a slide with an explicit layout fills every title placeholder with
the supplied title; an empty title clears their sample text. The other
placeholders have the sample text of a layout that was made in AISlide, which
`preflight_presentation` reports as `SAMPLE_TEXT` until it is replaced, and are
empty on a layout that came from a file. `rename` still changes only the slide's
displayed title, not existing text boxes.

### Visual Layout Safety

Run selected-page `preflight_presentation` and inspect `preview_presentation`
before delivery. Diagnostics do not edit the document. Findings have `info`,
`warning` or `error` severity; information is not an automatic visual approval.

The same report has `design_advice`: what might make the deck better to look at
and easier to follow, such as a missing cover, three text slides in a row, boxes
that are mostly empty, a second headline or a title that jumps from slide to
slide (the codes and their limits are in the [API reference](../api.md)). Read the
pieces about the whole deck first: a cover, an agenda or a diagram in place of the
third text slide changes more than the repair of one slide. Take up what serves
the reader and leave the rest. A piece of advice is no reason to invent content or
to add decoration, and a deck with some of it open is not a faulty deck.
`finalize_presentation` returns the number of pieces as `checks.design_advice`.
Studio shows the advice for all slides in **Review document** > **Design**.

- `CONTAINER_CORNER_OVERFLOW` warns when an element frame enters the curved
  corners of a likely rounded container. Keep pictures, badges and colored areas
  inside the curve. Do not mark a card with a strong line along one edge: a pale
  area, a thin frame that is alike on all sides or white space holds its words
  together, and `card` of `design_tokens` names the one that the deck uses.
- `CONTAINER_PADDING` warns when text has less than 8 slide pixels of clearance
  from a likely container's transformed rounded boundary. Enlarge or reflow
  the layout instead of shrinking all text; the curved corners also need clearance.
  What counts is where the words stand: a text box may be as wide as the band
  behind it when its line stands in the middle, and so may a card whose words
  are centered. Only a card with words at its edge is judged by its `padding`.
- `CONNECTOR_BADGE_OVERLAP` is informational only for a compact, opaque,
  numbered ellipse painted after a line that crosses near its center. A
  transparent badge, foreground line, ordinary label or grazing line retains
  `CONNECTOR_LABEL_INTERFERENCE`, as does a soft edge on the badge or its
  parent group. A line that an opaque rectangle or ellipse covers below the words,
  such as the disc behind a number, is no finding. Reserve separate label, badge
  and node-text regions, then review the actual drawing.

Container ownership is inferred from the smallest earlier visible rounded
rectangle in the same drawing scope whose rectangular frame contains the
element frame. Rotation, flips, nested transforms and explicit corner adjustment
are considered. The frame corners of shapes, pictures and tables are not painted
pixel bounds, and arbitrary shapes, partly external elements or intended overlays need human review.
Hidden or fully transparent, unoutlined containers do not create these warnings.
The existing 8-page, 1024-visible-object and 256-finding budgets remain.

For imported or unmanaged content, use guarded edits and before/after previews
before applying a repair. Do not silently infer semantic roles, change reading
order, move user content or globally suppress overlap findings. These checks
are heuristics, not Office visual parity or accessibility certification.

### Text And Decorative Colors

Presets keep `@accent1`-`@accent6` for rules, fills, markers and outlines. Text
takes an accent only while it is readable on the color behind it, and otherwise
the preset draws that text in `@dk1`. The check is WCAG 2 contrast against the
background the preset actually paints (`@lt1`, `@lt2`, or the accent fill under
light text): 3:1 for text of 24px or more and for bold text of 56/3px or more,
4.5:1 for other text. A palette whose accents already meet the ratio renders as
before; a pale brand color changes only the text, never the decoration. Group
headings (`data.kind:"groups"`) are always `@dk1`, and the accent stays on the
rule above them. Guided decks draw the 12px source and page annotations in
`@dk2` (`5F6F78`), at least 4.5:1 on `@lt1` and on `@lt2`.

The same rule holds for the numbers, names, messages and emphasized sentences of
composed slides, for the header of a table and for the words on a heading in the
accent color. It applies when a part, a composed slide or a guided deck is
created or regenerated and when a deck gets another theme or preset, which also
gives an accent color back that can be read again. Opening or saving a deck
changes no color. `@dk1` is not checked
against a custom `@lt1`/`@lt2`, so a theme with unusual neutrals is outside this
guarantee, and `accessibility` and `layout` remain separate checks of
`preflight_presentation`.

### Regeneration Feedback

A batch with `set_accessibility` uses at least 65 seconds, with larger documents receiving
the size-aware budget below. Ordinary small requests retain 20 seconds;
document-scale writes and read-only work receive finite additional time.
Progress is opt-in through an MCP progress token:
the server reports elapsed time every five seconds, never an invented completion
percentage or document content, and stops on completion or cancellation.
Use a client deadline longer than the core budget; progress does not override
a client's hard total timeout. This is not a measured speed improvement.

Create the target first, then send `set_accessibility` with its slide/element
IDs in `apply_operations`, in the same batch behind the target or in a later one, which has its
own Undo. An icon or image of a part definition can declare `decorative`
inline ([Accessibility Of Managed Parts](#accessibility-of-managed-parts)).
A picture that is marked as a decoration and then gets an alternative text, in
whatever way, is a decoration no longer, because screen readers and the PDF would
leave the text out. The mark stays only where `set_accessibility` sets
`decorative:true` beside the `description`. An empty text sets no mark.
After a timeout, inspect the current document/recovery state before deciding
whether to retry. Do not fall back to unmanaged groups to bypass a timeout.

Managed parts and graphs go along with a theme that is applied later and stay
current ([Parts With Boxes](../api.md#parts-with-boxes)). Apply it before adding
icons all the same: the picture of an icon keeps the color that it was drawn in.
A part that was edited by hand is stale and keeps its fixed colors.

All three Venn variants accept `layout.show_title:false`. The three-set
`venn/focus` body starts at 80px rather than the usual 88px, so titleless
placement maps its full 432px body into the requested frame. Default/title-visible
generation is unchanged. Other preset clipping guards remain, including chart
labels that enter the title band. Review intended overlaps visually; do not
globally suppress preflight warnings because some overlaps are intentional.

The reported 52-slide PowerPoint comparison and accessibility results are user
feedback, not a new independently reproduced visual or accessibility qualification.

### Accessibility Of Managed Parts

Settings are kept under the IDs of the elements. `update_part` and `update_graph` are one core step, and what it keeps depends on how
the part names its children:

- **Diagrams** (`diagram/custom`) name them after the part and the IDs of the nodes, edges and groups, as in `flow.graph-n-client`
  (`n` node, `ni` its icon, `e` edge, `et` its label, `eb` its number, `g` group, `gi` its icon). Other words,
  sizes, places or another `layout` leave these names as they are, so settings, review comments and links stay. A picture also keeps
  a description set with `set_accessibility` (it lives in the picture's `alt`) unless the definition's own `alt` changed. Settings of
  removed nodes, edges and groups are dropped and reported in `dropped_review`.
- **An ID stands for one node, edge or group.** Keep it when you change the words, and give a new entry an ID of its own. Numbering
  the nodes anew (`n1`, `n2`, …) after one was added in front leaves everything on another node; the update then warns with
  `GRAPH_IDS_RENUMBERED` where a label has the ID of another entry. An entry with another ID is a different one, so nothing is guessed.
- **Lists** (`list/icon-rows`, `list/agenda`, `flow/open-steps`, `vertical-flow/rail`, `flow/milestones`) name them after the part and the IDs of
  their entries, as in `plan.i2.text` (`text`, `disc`, `icon`, `box`, `pill` for the note of an agenda item, `rule` below a row and `line` to the axis).
  The line between two steps is `plan.i2.to.i3`, and what belongs to the part itself `plan.title`, `plan.subtitle`, `plan.band`,
  `plan.message` or `plan.axis`. The core gives the IDs. Send them back with `update_part`, and settings, review comments and links stay with
  their entry in other words and behind a new one; without IDs an entry is known only while its words stay the same. The answer names entries that were taken for new ones
  (`PART_ENTRIES_NEW`) and labels with the ID of another entry (`PART_ENTRY_IDS_MOVED`). [The rules](../api.md#ids-of-the-entries-of-a-list)
  are in the API guide.
- A copy made with `edit_elements` (`duplicate`) or `edit_selection` (`paste`) has names under its own ID. A diagram or a list that was
  detached and ungrouped leaves its names on the slide, so another one there needs another ID.
- A diagram or a list in a deck that has a digest in these names (`part-…-ni-b`) gets the names above when it is updated. The settings of its
  children are dropped and reported at that update; make them again.
- **Other parts**, also `flow/swimlane` and the architecture presets, have a digest of the definition in the names of their children, so
  a changed definition gives them new IDs and nothing can be matched: settings on children that are gone are
  dropped (the update no longer fails because of them), and pictures declare `decorative` in the definition instead.
- A description on a picture is not a manual edit: it does not make the part stale.
- `decorative: true` on an icon or image of a definition (a node or group icon, and the icons and images of the presets that take
  them; `alt` must then be empty) marks the picture drawn from it decorative. `add_part`, `update_part`, `add_graph`,
  `update_graph` and guided creation record that each time the part is drawn, so it needs no `set_accessibility` and survives
  updates. The definition is authoritative for what it declares: a setting cleared by hand comes back while the definition still
  declares it, and removing `decorative` from the definition takes the decoration back. An empty `alt` without `decorative` is
  still reported as `image_alt_missing`; nothing treats an empty `alt` as a decoration.
- An icon by name is written with `decorative: true` unless the input gives it an `alt`, because the label beside it says what it
  means. The check `accessibility` lists it once for a person to confirm (`decoration_meaning_unverified`), as it does every decoration.
- Guided creation, a report and `compose_slide` describe the groups and charts that they draw, by the title of the part or else of the
  slide and what is in them. `update_part` writes the descriptions of the part's root group and charts again from the new
  definition, and any other edit of what a description tells writes that one again. What a description has from the definition alone, such as the
  cells of a matrix or the messages of a sequence, follows only the definition, and a drawing that was detached keeps its description. They carry `generated: true`, which `get_document` returns and `apply_transaction` takes back
  unchanged. A description changed with `apply_transaction` or `set_accessibility` is the user's, even one changed back to the core's
  text: the mark goes, and no edit changes that text. The PPTX does not store the mark. Opening a presentation gives it back to
  each description that is still exactly what the core writes for what is there, in the Japanese
  or the English form.
- A report and `compose_slide` declare the first row of a table as its header (`first_row`), and a part that draws a matrix
  declares `both`. A policy that somebody has set stays.
- The descriptions follow the language of the guided input, and in a deck without one the words on the slide: Japanese ones give the
  Japanese form. `language: "ja"` gives Japanese text
  (`題名。ラベル：利用者、アプリ。つながり：1. 利用者からアプリへ：開く。`); every other language gives the English form
  (`Title. Labels: User; App. Connections: User -> App (open)`). A diagram's connections leave out what has no label: an
  unlabeled edge is written without `()`, an unlabeled node leaves its end out (`from User (open)`, `to App (open)`,
  `利用者から：開く`, `アプリへ：開く`), and an edge between two unlabeled nodes is its label alone. An edge that would leave only
  one node's name, or nothing, is not listed, and a diagram without any listed edge has no connections section. A
  `flow/sequence` part names its participants and then its messages by number in the order they are sent
  (`題名。参加者：利用者、アプリ。メッセージ：1. 利用者からアプリへ：開く。2. アプリから利用者へ（応答）：表示。`,
  `Title. Participants: User; App. Messages: 1. User -> App (open); 2. App -> User, reply (show)`); a message of a
  participant to itself reads `アプリの内部処理：確認` and `App -> itself (check)`, and its reply to itself
  `アプリの内部処理（応答）：確認` and `App -> itself, reply (check)`. The presets for plans, decisions and structures
  (`gantt-chart/schedule`, `flow/milestones`, `matrix/checks`, `matrix/quadrant`, `matrix/swot`, `contrast/pros-cons`,
  `list/checklist`, `layer/stack`, `tree/org-chart`, `list/code`) say what the figure says instead of listing its labels: who
  reports to whom, which requirement an option meets, when a task starts, ends and what stands of it. `update_part`
  writes a description again in the language of the creation record where the document keeps one (`ledger_notes` `summary` or
  `none`), and otherwise in the language the description is in.
- A setting that names a missing element is rejected with the element and the slide, `accessibility target missing: <id> is not an
  element of slide <slide>`; `set_accessibility` with `metadata:null` for that `element_id` removes it.
- The update is one transaction, so a failed update leaves the document unchanged. In a batch, a `set_accessibility` placed before
  the update applies before it, and one placed after it addresses the elements that the update has drawn.

### Managed Batch MCP Acceptance

These three stages use actual registered MCP tools and synthetic content,
not a measured benchmark or factual architecture. JSON blocks are
`tools/call` params, ready to submit after substituting named placeholders.
Replace quoted `<..._INTEGER>` placeholders with **unquoted JSON integers**;
handles and hashes remain strings. Always obtain current guards from the
immediately preceding response or `get_document({deck_id})`, which returns
the document directly, including `revision`, `hash`, `deck` and `parts`.
On a deck with pictures or an opened file the whole document can be above
the 8 MiB that one answer carries; `get_document({deck_id, binary:"omit"})`
then returns the same document with every base64 value left out and
listed in `omitted.binary`.
Do not reuse guards across mutations. No shell script or new client helper
is required.

1. **Create the blank deck and destination slides.** Call
`create_presentation({title:"Synthetic managed example",capacity_profile:"large"})`,
retain its returned `<DECK_ID>`, then call `get_document({deck_id:"<DECK_ID>"})`
to obtain `<BLANK_SLIDE_ID>` from `deck.slides[0].id` and the current revision.
Submit this `edit_slides` call, then read `get_document` again for the new
revision/hash. There are now two existing destination slides.

```json
{
  "name": "edit_slides",
  "arguments": {
    "deck_id": "<DECK_ID>",
    "expected_revision": "<CURRENT_REVISION_INTEGER>",
    "operations": [
      {"op":"insert","id":"request-path","after":"<BLANK_SLIDE_ID>","title":"Synthetic request path"}
    ]
  }
}
```

2. **Insert both managed variants in one batch and inspect metadata.**
Submit the following using the guards just read. The optional standard
progress token is outside `arguments`; omit `_meta` to disable notifications.
The part and graph use explicit slide layouts, not a later frame-scale pass.

```json
{
  "name": "apply_operations",
  "_meta": {"progressToken":"synthetic-managed-example"},
  "arguments": {
    "deck_id": "<DECK_ID>",
    "expected_revision": "<CURRENT_REVISION_INTEGER>",
    "expected_hash": "<CURRENT_DOCUMENT_SHA256>",
    "operations": [
      {
        "op":"add_part", "slide_id":"<BLANK_SLIDE_ID>", "id":"comparison",
        "spec": {
          "version":1, "preset":"matrix/labeled", "title":"Synthetic comparison",
          "layout":{"x":64,"y":144,"width":1152,"height":512,"show_title":true},
          "data": {
            "kind":"matrix", "corner_label":"Criterion",
            "rows":["Input","Output"], "columns":["Option A","Option B"],
            "cells":[["Sample A","Sample B"],["Draft A","Draft B"]]
          }
        }
      },
      {
        "op":"add_graph", "slide_id":"request-path", "id":"flow",
        "layout":{"x":64,"y":144,"width":1152,"height":512,"show_title":false},
        "spec": {
          "version":1, "title":"Synthetic request path", "show_title":false,
          "nodes":[
            {"id":"caller","label":"Caller","x":80,"y":160,"width":320,"height":160,"font_size":24},
            {"id":"service","label":"Service","x":730,"y":160,"width":320,"height":160,"font_size":24}
          ],
          "edges":[{"id":"request","source":"caller","target":"service","source_port":"right","target_port":"left"}]
        }
      }
    ]
  }
}
```

Read `get_document({deck_id:"<DECK_ID>"})`: `parts` must contain `comparison`
and `flow`, with their slide IDs, retained `spec.layout`, render fingerprints
and `stale:false`. The graph entry uses preset `diagram/custom`. Call
`get_document({deck_id:"<DECK_ID>",slide_id:"request-path",id:"flow"})` to inspect
its `spec` (the graph is `spec.data.graph`) and stale status. There is no `get_parts` or `get_part` tool.
One `undo({deck_id:"<DECK_ID>"})` would remove both inserted objects and their
metadata, but retain the slides; if checking Undo, `redo` before exporting.
Review `preview_presentation` and `preflight_presentation` with
`options:{page_indices:[0,1]}` separately. A metadata check is not visual
approval.

3. **Save, reopen and semantically update the retained part.** Call
`export_pptx({deck_id:"<DECK_ID>",filename:"synthetic-managed-example.pptx"})`
with a new filename under the operator-approved output directory. It returns
`path`, `bytes` and `sha256`, not file bytes. The caller supplies that exported
file's base64 to `open_pptx({base64:"<EXPORTED_PPTX_BASE64>",capacity_profile:"large"})`;
no tool argument reads arbitrary paths. Retain the new `<REOPENED_DECK_ID>`.
Read `get_document` on that handle to verify both metadata entries and their
layouts survived, and read
`get_document({deck_id:"<REOPENED_DECK_ID>",slide_id:"request-path",id:"flow"})`
to verify its spec and `stale:false`. Stop on unexpected stale metadata or
missing IDs; do not reconstruct unmanaged groups automatically. Then send
`update_part` with the reopened revision and hash and the retained part's
slide ID. It takes a complete spec, not a patch.

```json
{
  "name":"apply_operations",
  "arguments": {
    "deck_id":"<REOPENED_DECK_ID>",
    "expected_revision":"<REOPENED_CURRENT_REVISION_INTEGER>",
    "expected_hash":"<REOPENED_CURRENT_HASH>",
    "operations": [{
      "op":"update_part", "slide_id":"<REOPENED_COMPARISON_SLIDE_ID>", "id":"comparison",
      "spec": {
        "version":1, "preset":"matrix/labeled", "title":"Synthetic comparison revised",
        "layout":{"x":64,"y":144,"width":1152,"height":512,"show_title":true},
        "data": {
          "kind":"matrix", "corner_label":"Criterion",
          "rows":["Input","Output"], "columns":["Option A","Option B"],
          "cells":[["Sample A","Sample B"],["Revised A","Draft B"]]
        }
      }
    }]
  }
}
```

Read `get_document` again: verify the changed cell, current metadata and
unchanged graph, then export to a different new filename to retain the edit.
Reopening restores supported metadata, not the earlier in-memory Undo stack;
this semantic update creates its own Undo entry. Protected/encrypted input,
stale source bindings and unsupported native changes retain their rejection
rules. These instructions do not claim that this sequence or PowerPoint
rendering has been executed as part of the documentation update.

SDK callers use the same operations array with existing
`session.applyOperations(operations,{expectedRevision,expectedHash,signal})`;
the four managed members are part of `AuthoringOperation`, not a new method.

### Time Budgets And Progress

The Node core bridge starts with 20 seconds. It counts at most 256 slides
and 8192 nested elements and uses U = max(ceil(slides/8), ceil(elements/256),
ceil(encoded bytes/1MiB)). For U > 1 the document budget is
min(180, 20 + 10*U) seconds. Requests greater than 4MiB and recovery checks
receive at least 120 seconds. PPTX open/import receives at least 60 seconds;
preview receives at least 60 + 5*(page count - 1), up to 95 seconds for eight
pages. Before/after revision previews and delivery preparation receive at
least 120 seconds. The base is the maximum of these applicable budgets. See the
[API timeout contract](../api.md#managed-timeouts-and-progress).
For N top-level add/update part/graph and `set_accessibility` entries in
`apply_operations`, the budget is `min(300, max(base, 60 + N * 5))` seconds.
Individual core insert/update part/graph, `apply_graph` and
`set_accessibility` count as one. With the ordinary
base, 1 / 21 / 128 managed entries receive 65 / 165 / 300 seconds; non-managed
requests keep the base and existing AI operations keep 310 seconds. These
are limits, not latency guarantees, unlimited execution or retry loops.

Opt in through standard `_meta.progressToken`, received by the server as
`extra._meta`. Mutation tools (including normal frame/note edits), imports
and slow preview/inspection tools send an initial elapsed-time notification and
then one on a five-second timer when no notification is in flight. There is
no estimated percentage or `total`, and messages contain no private slide
or source content. Notifications stop on completion, failure or abort;
notification failure does not fail the mutation. SDK `AbortSignal` remains
supported. A client's overall timeout may need to cover the server budget
plus transport margin, with progress reset enabled where supported; some
clients ignore progress entirely. Progress does not extend the server limit.
Timeout errors include both the configured limit and measured bridge elapsed
time; process startup/termination and serialization can add to wall time.
Preview failures say that preview was interrupted without document changes.
After a client timeout inspect current guards before another mutation, not
an automatic retry or unmanaged fallback. The core remains request-based,
without a new persistent stateful core or differential protocol.

### SDK Example

Pass an already configured `AislideClient` to this complete helper. It creates
one synthetic technical page, applies two edits in one Undo, and returns the
session plus in-memory selected-page review results. It does not save files.
Reuse the inline authoring options with your real 39-page outline; the example
does not claim to contain 39 pages or factual system evidence.

```js
export async function createSyntheticTechnicalExample(client) {
  const graph = {
    version: 1, title: 'Synthetic request path', show_title: false,
    nodes: [
      { id: 'caller', label: 'Caller', detail: 'Sends a synthetic request.',
        x: 80, y: 120, width: 320, height: 180,
        font_size: 24, detail_font_size: 18,
        text_align: 'left', heading_bold: true },
      { id: 'service', label: 'Service', detail: 'Handles the synthetic request.',
        x: 730, y: 120, width: 320, height: 180,
        font_size: 24, detail_font_size: 18,
        text_align: 'left', heading_bold: true }
    ],
    edges: [{ id: 'request', source: 'caller', target: 'service',
      source_port: 'right', target_port: 'left', label: 'request' }]
  };
  const input = {
    version: 1, profile_id: 'technical-explainer', language: 'en',
    title: 'Synthetic technical example', audience: 'Engineers',
    purpose: 'Demonstrate editable authoring with synthetic content.',
    governing_message: 'The synthetic caller sends a request to a service.',
    authoring: { headline_style: 'keyword', slide_limit: 39 },
    evidence: [{ id: 'fixture', kind: 'assumption',
      reference: 'Synthetic example; not measured system behavior.',
      statement: 'Assume a caller sends a request to a service.' }],
    slides: [{
      id: 'request-path', section: 'Synthetic example', headline: 'Request path',
      sentence_form: 'explanation', pattern_id: 'native-part',
      question: 'What is the synthetic request path?',
      parent_message: 'governing', transition: 'Introduce the path',
      parallel_basis: 'Component role',
      part: { version: 1, preset: 'diagram/custom', title: graph.title,
        layout: { x: 64, y: 144, width: 1152, height: 498, show_title: false },
        data: { kind: 'diagram', graph } },
      support: [{ clause: 'Request path',
        body_paths: ['/data/graph/nodes', '/data/graph/edges'],
        evidence_ids: ['fixture'] }]
    }]
  };
  const validation = await client.validateGuidedPresentation(input);
  if (!validation.ready) throw new Error(validation.issues.join('\n'));
  const { session } = await client.createGuidedPresentation('synthetic-tech', input);
  const base = session.document;
  const slide = base.deck.slides[0];
  const headline = slide.elements.find(element =>
    element.type === 'text' && element.text === input.slides[0].headline);
  if (!headline) throw new Error('Expected the guided headline text');
  await session.applyOperations([
    { op: 'add_elements', slide_id: slide.id, elements: [
      { type: 'polygon', id: 'synthetic-marker', x: 24, y: 70,
        width: 20, height: 24, points: [[0, 0], [1, 0.5], [0, 1]],
        fill: '@accent1', stroke: '@accent1', stroke_width: 1 }
    ] },
    { op: 'set_text_style', slide_id: slide.id,
      ids: [headline.id], style: { color: '@accent1' } }
  ], { expectedRevision: base.revision, expectedHash: base.hash });
  const preview = await session.previewPresentation({ page_indices: [0] });
  const preflight = await session.preflightPresentation({
    page_indices: [0], min_font_size: 16
  });
  return { session, validation, preview, preflight };
}
```

Inspect the returned image and findings, then export through the session or
the existing delivery workflow. `session.undo()` reverses the complete final
batch, not creation. A passing guided validation or selected-page preflight
does not certify factual truth, all pages, or PowerPoint visual parity.

## Reuse Authored Slides

MCP `import_slides` takes the target `deck_id`, `expected_revision`,
`expected_hash`, an existing authored `source_deck_id`, 1-128 distinct
`source_slide_ids`, a `prefix` of 1-24 ASCII letters/digits/underscore/hyphen,
and optional `after` target slide ID (omitted/null appends). SDK equivalent:
`session.importSlides(sourceSession.document,{source_slide_ids,prefix,after},options)`.
Source and target canvas dimensions must match. Matching design is reused;
supported notes, part metadata, evidence bindings and referenced sources are
retained. Review their content before redistribution. All source embedded
fonts require embedding/editing license consent and compatible family/style
bytes; existing font and target capacity budgets apply.

Source `origin` must be absent (`None`); opening a native file does not satisfy
that rule. Arbitrary native cross-package copying is unsupported, and native
targets still enforce preservation. Parts that were changed by hand, stale
bindings, native part/slide references, modern comment threads, conflicting
source hashes and differing source notes/handout masters reject. A part that is
stale only because its page got another size comes along. Target compiled-report
metadata is cleared. A successful import is one Undo and leaves the source
unchanged.
This is slide reuse, not the separate master-import workflow below; MCP
accepts handles, not source paths or arbitrary source document JSON.

The source handle stays open after an import and counts toward the MCP limit
of 8 open decks (`get_deck_summary()` reports it as `max_decks`). When a deck is built
in parts and merged, set `close_source_deck:true` to release the source after
a successful import, or release it later with `close_deck`. The option needs a
source other than the target, closes nothing when the import fails, and drops
the source's Undo history and any unsaved work, so export the source first if
you still need it.

## Import Masters From PPTX Or POTX

Studio's **Import masters** ribbon command adds reusable masters and layouts
to the open presentation. It is separate from **Document setup > Templates**,
which creates a replacement document from POTX or THMX.

1. Choose a local PPTX or POTX in **Master source file**.
2. Select **Existing masters** to bring a master's supported layouts, theme
  and common artwork, or **Sample slides** to turn selected slides into
  reusable layouts. Select up to eight entries and supply a name.
3. Use **Preview masters** and choose each **Preview layout** for inspection.
4. Choose **Add masters**. Existing slides are unchanged. Use **Slide layout**
  to apply a new layout, or **Edit masters and layouts** to edit it. Undo
  reverses the complete import in one step; save a new PPTX or export POTX
  to retain the imported design.

Sample-slide text and graphics remain fixed layout content unless they are
already represented text placeholders. AISlide does not infer placeholder
roles or replace text automatically. Notes, comments, source bindings and
embedded fonts are not copied. Source fonts must already be available locally
or embedded separately with the required license acknowledgement. Selected
sample slides retain visible master/layout artwork and their own modeled
elements; they do not become additional ordinary presentation slides.

The source and destination must have the same scene dimensions. Imports stay
within the document's existing limits of eight masters and 48 layouts, plus
its selected archive/document capacity profile. Changing the file, mode,
selection, name or active document invalidates the preview. Cancel, stale
revision/hash, and rejected input leave the presentation and Undo unchanged.

This is an editable-subset import, not arbitrary Office template compatibility.
The core checks source shapes, background, text styles, theme and relationships
against what can be reproduced without loss. Unknown extensions, unsupported
theme effects or resource structures are rejected with a reason rather than
flattened or silently removed. A design does not say how large body text is on
the master: AISlide writes the size that most bodies on its layouts have. A
source with its body style and another size there is therefore rejected with
both sizes. Sample layouts also reject placeholder
stacking that could change against later artwork, and connectors to excluded
placeholders or other layers. Signed, labelled, encrypted, protected and
macro-bearing sources are rejected. No external relationship is fetched or
imported content executed. Original files are never overwritten; preview is
not Office visual-parity verification.

For MCP, call `inspect_master_source({kind:"potx",base64})`, select importable
IDs, then call `preview_master_import` with the current `deck_id`,
`expected_revision`, `expected_hash` and this input:

```json
{
  "kind": "potx",
  "base64": "<caller-supplied file bytes in base64>",
  "source_sha256": "<hash returned by inspection>",
  "mode": "masters",
  "ids": ["<selected source master ID>"],
  "prefix": "brand-2026",
  "name": "Reusable brand"
}
```

After reviewing the returned design and `preview_slides`, call `import_masters`
with the same base/input and `expected_candidate_hash` from the preview.
Use `mode:"slides"` with inspected slide IDs for sample layouts. The prefix is
1-32 ASCII letters, digits, underscores or hyphens and must not collide with
existing imported IDs. These operations return JSON, not image blocks or files;
the same design is rendered in Studio. SDK equivalents are
`client.inspectMasterSource`, `session.previewMasterImport`, and
`session.importMasters(input,candidateHash,options)`. No source library or
automatic local persistence is created by importing.

## Input Contract

`GuidedInput` contains `version:1`, `profile_id`, `title`, `audience`, `purpose`, `governing_message`, `language` (`ja` or `en`), optional six-digit `brand_color`, optional `authoring`, `evidence`, optional `issues`, and `slides`.

Omitting `authoring` retains the previous layout and typography. Supplying `{}` enables contextual defaults: projection for `event-talk`, reading for the other profiles. Supplying only `headline_style`, `slide_limit` and/or a `ledger_notes` mode does not activate typography overrides. All sizes below are scene pixels, not PowerPoint points.

| Authoring setting | Values | Default when authoring is supplied |
| --- | --- | --- |
| `context` | `reading`, `projection` | Profile-dependent |
| `body_font_min` | 12-40 | Reading 16, projection 24 |
| `headline_font_size` | 28-64 | Reading 34, projection 40 |
| `density` | `comfortable`, `compact` | Comfortable; changes body margins and paragraph spacing |
| `spacing` | `standard`, `relaxed` | Standard; changes body gap and text line spacing (1.15 or 1.3 times the text size) |
| `font_family` | Explicit nonempty family, at most 100 characters | Existing Yu Gothic theme |
| `headline_style` | `sentence`, `keyword` | Sentence; keyword waives Japanese consulting headline length and adjacent sentence-form variation only |
| `slide_limit` | Integer 32-128 | 32; actual slide count must be 1 through the selected ceiling |
| `ledger_notes` | `full`, `summary`, `none` | Full; legacy note text is unchanged. Summary for an MCP input with icons by name |

The effective body floor applies recursively to text, shape labels and table text, including rich runs and scaled groups. The text inside a chart part follows it too. Citations and page numbers are not governed by that floor. The section label above the headline is 18px in a 28px frame. A body floor above 18px (projection, or a higher `body_font_min`) raises the label to the floor and grows its frame upwards, so that a preflight at the same floor does not report the label on every slide. The label stays a label: it is raised only up to three quarters of the headline size (rounded down to a whole pixel) and never above 34px, the largest size whose line fits between the top margin and the headline; a floor above that cap leaves the label at the cap. A floor of 18px or less, and an input without typography settings, leave the label as it was. Dense content that does not fit rejects instead of silently shrinking below the floor. A part is drawn on its 1152x512 canvas and then fitted to the body frame, which scales the padding inside its boxes and its text with it, by the smaller of the two axis factors for the text: the font size of each element, the sizes written on rich runs (the heading and detail of a diagram node are such runs) and paragraph spacing given in points, such as the 8px before a node's detail. A node text asked at 27px is therefore drawn at about 24px in the 458px-high projection body, before the body floor raises what falls below it; guided creation does not leave a run below 12px that was at least 12px on the canvas. After the fit, the painted text boxes of every kind of part (a diagram's nodes, the row boxes of `before-after/shift`, the cards of other presets) get back the 8px padding that `preflight_presentation` asks of them (`CONTAINER_PADDING`), wherever the text still fits. `add_part` on a `preset-visual-content` layout and `update_part` of a part without `layout` do the same after they scale a part into its frame. A frame that a part sizes from its text follows the raised text: the pill of a `before-after/shift` column heading is as tall as the raised heading takes, measured as the layout check will measure it, so a heading that fits at 13px does not overflow once authoring raises the text. The same holds for the time or page pill of `list/agenda` (drawn at the raised size, as wide and as tall as that text takes) and for `flow/swimlane`: its task boxes, decision diamonds and event ellipses get the height that the longest name of their kind takes at the raised size, up to the free height of the lane, and the frame of a flow label is sized for the raised text, so a label of four full-width characters stays on one line. The width of a step follows the number of columns and the height of a lane the number of lanes, so the room is limited: at 24px (projection) with three lanes a task box holds two lines of about 3 full-width characters at seven columns, 4 at six, 5 at five and 6 at four or fewer; four or five lanes leave a task box one line, and a decision diamond holds one line of 2 to 4 characters with three or four lanes and nothing with five. At 16px (reading) with three lanes a task box holds four lines of about 4 characters at seven columns and of 9 at four. A step name beyond that is rejected, and the message gives those numbers; use fewer columns or lanes, shorter names or `diagram/custom`. Without typography settings these frames are drawn as before. Large headlines reserve two lines; decision tables and schedules reserve the citation region. `update_part` draws a part of the deck with these settings again, also after saving and reopening: the part keeps them as `text_finish`, and text that does not fit at the body floor is refused as at creation. They are no restyling policy for anything else: elements and parts that are added to the deck later keep the sizes they ask for. Use previews and diagnostics after edits.

That exemption is about the body floor. `preflight_presentation` runs its own check against `options.min_font_size` (default 16) and would flag the 12px source line and page number that guided creation draws on every slide, which the guided input cannot resize. It therefore reports those two text boxes (`source` and `page` on a slide that uses the `guided-content` layout) as `SMALL_TEXT` information instead of a warning. The information level lasts while the element still has the generated size: editing its wording, saving and reopening the PPTX, and duplicating the slide keep it, whereas an element whose size (or the size of any run) was changed, same-named text on a slide of another layout or in a hand-made deck, and every other text below the floor remain warnings. Raise the element's font size yourself when you want it checked against the floor. The two notices say the same on every slide, so each is one finding for all the selected pages: `affected_page_indices` and `affected_slide_ids` list the pages and `page_index` and `slide_id` name the first of them, as for the findings about a template's own text. Eight selected pages therefore give two findings, not sixteen. A source line or page number that was resized is not part of that finding; it is checked on its own page. Other guided text is not covered: the section label is checked like any other text, and is reported when `min_font_size` is above the size it was drawn at (18px, or the body floor up to the cap described above).

Evidence entries have `id`, `kind` (`source`, `assumption`, `unknown`), `reference`, `statement` and an optional `label`. Put a precise source locator or an assumption's method in `reference`; use a concise supporting statement, especially when it must fit an executive-summary cell. The source line at the foot of each slide lists `[ID] reference` for the evidence the slide cites, at a fixed 12px in a 1052x48px frame. Give an entry a `label` (one line, 1-60 Unicode scalars, such as a document name; the input schema that `best_practice_guide` returns states this as `minLength`, `maxLength` and `pattern`) to show `[ID] label` there instead; the notes keep the full `reference`. A line that does not fit falls back to the evidence IDs followed by a pointer to the notes (`（詳細はノート）`, `(details in the notes)`) when `authoring.ledger_notes` is `full` or `summary`, and the review carries a `SOURCE_LINE_SHORTENED` warning naming the evidence. With `ledger_notes:"none"` the references are not in the notes, so the line is not shortened: it is reported as a `LAYOUT_TEXT_OVERFLOW` of the `source` field with the `evidence_ids` it lists. These declarations are not authenticated source documents or the SDK's live data bindings.

Each slide contains `id`, `section`, `headline`, `sentence_form`, `pattern_id`, `question`, `parent_message`, `transition`, `parallel_basis`, `support`, optional `numbers`, optional `speaker_notes`, and a `part` for `native-part`. The parent is `governing` or an earlier slide ID. Supported sentence forms are causal, conditional, contrast, causal-focus, evaluation, proposal, explanation, comparison and outcome.

### Presenter Notes And Creation Records

| `authoring.ledger_notes` | Presenter note order | Complete ledger and evidence |
| --- | --- | --- |
| `full` (default) | Existing profile/audience/purpose, JSON ledger/evidence, caution, then speaker text | Existing notes; output remains unchanged |
| `summary` | Speaker text first, separator, readable question/claim/evidence references and human-review caution | `document.guided_record` and PPTX Custom XML |
| `none` | Only the supplied speaker text; empty if absent | `document.guided_record` and PPTX Custom XML |

The full ledger repeats the pictures of a slide as base64, and notes hold 8000
characters, about one icon. An MCP input with [icons by name](../api.md#icons-by-name)
gets `summary` when it sets no `ledger_notes`; set `summary` or `none` yourself
when a slide has prepared pictures. This choice alone changes no typography.

For example, use `authoring:{ledger_notes:"summary"}` with your own per-slide
`speaker_notes`. Generated summary headings and the human-review caution follow
`language` (supplied speaker text, questions, claims and references are not
translated); references preserve the declared `source`, `assumption` or
`unknown` classification. Raw ledger/evidence JSON is not placed in
summary/none notes.

The per-slide speaker-text budget is **4000 valid Unicode scalars**, not UTF-16
code units or UTF-8 bytes. The completed note budget is **8000 scalars**, including
generated summaries, labels, line breaks and separators. `full` shares this
budget with the full JSON, `summary` with the readable summary, and `none` uses
only the supplied text. Validation rejects overflow without truncation or
dropping evidence. The full creation record uses a separate **1 MiB serialized
JSON** budget, in which an image of a part counts as the short reference that the
file keeps in its place; the image itself counts in the image and document limits
of the capacity profile. The existing **2 MiB total provenance XML** export/read
limit also applies. XML escaping can make a record much larger than its JSON form, so
summary/none creation encodes the actual provenance (record, part metadata and
object identities) and rejects input that would exceed 2 MiB instead of creating
an unsavable document. Later edits that enlarge part metadata still meet the same
limit at export. Record storage does not consume the note budget.

`guided_record:{version:1,input}` contains the complete typed creation input
except duplicated `speaker_notes`. Its `input.slides` holds the original
per-slide ledger, including support and numeric declarations; `input.evidence`
holds all declared evidence. It participates in document hashing, transactions,
Undo and recovery. Native PPTX save/open retains it in
`customXml/aislide-provenanceN.xml` (`urn:aislide:provenance:3`). Retrieve it via
MCP `get_document({deck_id})` or SDK `session.document.guided_record` after creation
or reopening. It is a creation snapshot, not continuously synchronized or proof
that edited content remains supported. Existing `full` documents do not gain a
new record automatically. Guided content checks run only at creation; stored or
transactionally edited records are validated for structure, version, size,
absence of duplicated speaker notes and storability: every string and object key
must contain only XML 1.0 characters (no NUL, other C0 controls except tab/LF/CR,
or U+FFFE/U+FFFF) and values may nest at most 30 levels below the provenance
root (the record itself is level 1). Export additionally re-reads the generated
provenance XML and rejects it unless it reproduces the metadata exactly, so a
saved PPTX stays reopenable. CR, CRLF and whitespace in object keys are written
as character references and roundtrip unchanged. These structural checks do not
rerun content rules, so later rule changes do not make saved files unopenable.
Removing `/guided_record` by transaction also removes it from the PPTX that
`export_presentation` writes, including documents
opened from a PPTX that carried a record; this reflects current state and does
not erase earlier files or history. Only Custom XML whose root element uses the
AISlide provenance namespace (compared after XML character-reference decoding,
so `urn:aislide:provenance:&#51;` matches; or an unreadable part named
`customXml/aislide-provenanceN.xml`) is treated as AISlide metadata and validated;
a [record of another version](../api.md#records-of-other-versions) is not read, and the first edit removes it;
unrelated Custom XML stays opaque, is preserved and does not count toward the
2 MiB provenance limit.

These modes change note presentation, **not privacy retention**. `none` still
keeps source/assumption statements, original part input and possibly embedded
media inside the PPTX. Review the complete file and record before redistribution;
hiding notes or choosing `none` is not redaction. The minimal delivery
`source_report` is not a replacement for retrieving this creation record.
For documents with a record, the delivery manifest explicitly sets
`privacy.pptx_includes_guided_record:true`; the minimal source report also
identifies that retention without duplicating the complete input.
The check `personal_data` of `preflight_presentation` scans record text (`surface: "guided_record"`) and part
definitions (`surface: "part_metadata"`, current deck and embedded origin) for
masked candidates, counts the record under `definition`, and discloses
`aislide_provenance`, `managed_parts` and `stale_parts` counts there
without returning content or paths. An explicitly confirmed `export_clean_copy`
removes the record when `definition`, which is what it takes without
`categories`, or `notes` is selected (because `full` notes carry the same
evidence), and always detaches `stale` managed part definitions so
replaced pre-edit text is not retained in the clean archive. `definition` also
removes all other metadata of AISlide (slides remain editable as native
elements, while managed `update_part`/`update_graph` regeneration is
detached and reported in `warnings`).

Support entries contain `clause`, `body_paths` and `evidence_ids`. Ordered clauses must reconstruct the whole headline after whitespace normalization. Native-part paths refer to populated `/data` within `PartSpec`, not its title. C02/C03 paths refer to populated `/issues`. Pointers select the actual content offered as support; their existence does not prove the claim.

Number declarations have `{path,value,evidence_id}`. For example:

```json
{
  "support": [{
    "clause": "We should prioritize the larger exposure because it doubles the baseline.",
    "body_paths": ["/data/series/0/values"],
    "evidence_ids": ["fixture"]
  }],
  "numbers": [
    {"path":"/data/series/0/values/0","value":12,"evidence_id":"fixture"},
    {"path":"/data/series/0/values/1","value":24,"evidence_id":"fixture"}
  ]
}
```

These are synthetic test values, not factual business data. Numeric quantities in part data need exact path/value declarations with source or assumption evidence. Geometry and structural/index fields are excluded across all parts (`x`, `y`, `width`, `height`, `font_size`, `detail_font_size`, `stroke_width`, `version`, `from`, `to`, `start`, `end`, `longitude`, `latitude`), along with part-scoped layout, placement and step-badge fields below `/data`: `icon_cards|fact_columns|kpi_cards` `/data/columns`; `icon_cards|icon_rows|shift_rows|step_cards|rail_steps|fact_columns|agenda|screenshot_callouts` `/data/body_size`; `comparison_panels` `/data/panels/*/body_size`; `interactive` `/data/spec/initial_state/dimension`; `swimlane` `/data/steps/*/lane` and `/data/steps/*/column`; `journey` `/data/highlight`; `code` `/data/callouts/*/line`; and `diagram` `/data/graph/groups/*/padding`, `/data/graph/groups/*/header_height`, `/data/graph/groups/*/header_font_size`, `/data/graph/edges/*/label_font_size`, `/data/graph/edges/*/bend`, `/data/graph/edges/*/waypoints`, `/data/graph/edges/*/source_offset`, `/data/graph/edges/*/target_offset`, `/data/graph/edges/*/label_placement/position`, `/data/graph/edges/*/label_placement/offset`, `/data/graph/edges/*/badge/position`, `/data/graph/edges/*/badge/size`, and `/data/graph/edges/*/badge/number` (a display step number on an edge badge, not an exemption for quantitative numbers elsewhere). Some values need a declaration although their key is a place or an index on other parts, or although they are text: a date with its text as the value, on `schedule` `/data/today`, `/data/tasks/*/start`, `/data/tasks/*/end` and `/data/milestones/*/date`, on `milestones` `/data/events/*/date` and on `checklist` `/data/items/*/due` (days such as `2027-05-15` and months such as `2027-05`; `Q3` or `Week 3` is wording), and a position on `quadrant` `/data/items/*/x` and `/data/items/*/y`. Their factual meaning, along with dates, amounts and counts embedded in prose, remains a review responsibility. Unknown evidence cannot justify a numeric chart value. Use `xx` in qualitative content instead of fabricating a chart bar.

Limits: guided authoring defaults to 1-32 slides; explicit `authoring.slide_limit` accepts 32-128. At most 64 evidence entries, 6 decision issues, 8 support clauses per page, 16 body paths and evidence references per clause, and 256 numeric declarations per page are allowed. Existing core part limits and the selected fixed capacity profile also apply; default large is 96 MiB wire / 32 MiB complete document. Standard and legacy remain smaller, so legacy cannot accommodate 39 slides even with the grammar opt-in. The capacity profile alone does not expand the guided input grammar. Long citations or text that cannot fit are rejected rather than clipped or silently omitted. Source/reference strings are inert, not fetched.

## Decision Templates

A multi-page consulting deck starts with `C02` and ends with `C03`, with 3-6 shared decision issues. Each issue has `id`, `question`, `requested_decision`, `criterion`, `owner`, `due`, `evidence_ids` and `analysis_slide_ids`. Analysis references must resolve to actual `native-part` pages, not the summary or close.

C02 shows issue, requested decision, the cited evidence statement, and analysis page numbers. C03 shows the same issue IDs, decision and owner, timing, and criterion, plus a compact immediate schedule. Both use purpose-sized columns in editable native text/fill/rule groups; they are not rasterized or equal-width PowerPoint table cells. Their values can be edited as normal native elements, but the whole decision grid does not have part metadata for automatic regeneration.

In default sentence mode, Japanese consulting headlines target one 36-character line; 30-56 characters are accepted and longer ones reserve a two-line area. The compiler rejects more than two numeric runs, forbidden dashes/self-reference, and three adjacent identical sentence-form declarations. Keyword mode waives only the Japanese length and adjacent-form variation checks; valid sentence-form names, whole-headline support, evidence, numeric declarations and the other checks remain required. It cannot fully recognize Japanese grammatical completeness, whether a number merely counts items, or whether a judgment is warranted; these checks remain in the guide. Body resizing normalizes child geometry/fonts in the native group, with a 12-core-unit font floor corresponding to the reference's 18px at 1920x1080. Event profiles enlarge key labels where their frames allow; this is not automatic projection-legibility certification.

## What Ready Means

### Visual Review And Revisions

Preview and preflight accept 1-8 unique zero-based page indices. MCP preflight and compact MCP preview select the first eight when omitted and report selected/unselected counts in `page_scope`. The preview defaults to a 640px JPEG contact sheet and a 384KiB image budget. Explicit options override those defaults. Core/SDK and MCP `detail:"full"` select all pages only if there are at most eight. Maximum bounds remain 160-1600px, 2MiB combined encoded images and 4MiB response. Images are returned directly, not as disk paths; `include_images:false` hides them but still renders.

Core/SDK and full-detail preview default to `format:"png", overflow:"shrink"`. Encoded-byte overflow
alone retries at 75% and 56.25% of the requested edge, minimum 160px, at most
three distinct attempts in total. No pages are omitted. The response reports
`requested_max_dimension`, `actual_max_dimension`, `quality_reduced` and a
`PREVIEW_DOWNSCALED` warning when reduced. Use `overflow:"error"` for strict
resolution or `format:"jpeg"` (lossy quality 90) for photo-heavy pages. Other
errors never trigger silent retry. `include_images:false` still renders;
use `get_deck_summary` instead when only the current revision/hash is needed.

Preflight returns stable slide/element IDs, `scopes` (slide/master/layout), transformed bounds, severity, evidence category and repair suggestions. Renderer warnings include actual shape-padding/table clipping and font/glyph warnings. Geometry checks flag possible text-frame overlap, connector/label interference and off-slide objects; for a text-bearing shape with explicit `format.padding`, these two checks use the padded text area rather than the whole shape. Font floor and density are heuristics. Background containment and attached endpoint nodes are excluded. A selected page may have at most 1024 visible objects; more fail explicitly. A report lists at most 256 findings; beyond them the least severe are left out and `findings_left_out` counts them, so check fewer pages at a time. Orphan lines, semantic truth, full accessibility and Office parity remain separate checks.

`preview_slide_revision` requires `deck_id`, `expected_revision`, `expected_hash`, `slide_id` and 1-16 typed `edits`. Supported edits are `translate`, `align`, `set_text_frame`, `replace_text`, `update_part`, and `update_graph`. `update_part` and `update_graph` take a complete `PartSpec` or `GraphSpec`; `authoring_capabilities` describes the edit shapes in `visual_authoring.revision_edit_schema` and leaves those two specs to the `schema` that `part_catalog` (through MCP, `detail:"full"` without filters) and `graph_catalog` return. Translation/alignment target up to 32 top-level IDs; text edits may target nested IDs, with frame coordinates in the parent space. Frame changes retain font size. Locked/hidden targets, stale managed updates and unsafe native edits reject. Editing part children can mark their metadata stale, which is reported rather than silently regenerated.

The returned `candidate_id` refers to at most 128KiB of immutable edit instructions. Sixteen candidates are retained in memory, for ten minutes, until a document revision changes or its handle closes. There is no disk persistence. `apply_slide_revision({deck_id,candidate_id,expected_revision,expected_hash})` recomputes and verifies the candidate hash before one atomic commit. Wrong-document, stale, expired and already-consumed candidates fail. No-op application adds no Undo entry. Unrelated slides and the immutable source are retained. Preview does not mutate the document/history; cancelled SDK operations reject late results before committing.

`ready:true` means the typed input, references and measured native text layout are compilable. It does **not** mean semantic truth, causal entailment, complete argumentation, universal absence of visual collisions, or Office parity. Every response retains `semantic_truth_verified:false`, `office_visual_parity:false`, and explicit `review_required` items. `ready:false` includes unmet checks; creation rejects that input without returning a handle.

Part and slide problems are collected over all slides and returned together, so one validation shows every text that does not fit instead of the first. Each is a sentence in `issues`, led by the input's slide ID and, when the preset names the text, its JSON Pointer in that slide's part, in the same form as `support.body_paths`: `r2 / /data/rows/0/from: before-after/shift text "…" does not fit at its fixed font size (rows[0].from: measured 37px > available 35px, over by 2px); …`. The same problems are in the optional `diagnostics` array, which is absent when there are none: `{code, slide_id, preset?, path?, field?, evidence_ids?, message, measured_px?, available_px?}` with `code` one of `PART_TEXT_OVERFLOW` and `PART_MISSING_GLYPHS` (the part alone, at its fixed size), `LAYOUT_TEXT_OVERFLOW` and `LAYOUT_MISSING_GLYPHS` (the layout check of the finished slide, after the part is fitted to its frame and its text is raised to the body floor), `PART_INVALID` (the part could not be created) and `SLIDE_INVALID`. A text of the finished slide is named like a text of the part when the preset names it (`r2 / /data/rows/1: list/icon-rows text "…" does not fit on the finished slide (…); shorten the text, split the slide or, where authoring raises the text size, lower authoring.body_font_min`, `r1 / headline: …`); a text that the slide draws itself has `field` (`section`, `headline`, `source`, `page`), and the source line also the `evidence_ids` it lists. `flow/swimlane` names its texts too (`/data/steps/2/label`, `/data/lanes/0`, `/data/flows/3/label`), and for a step or lane name that does not fit the finished slide its message gives what the frame holds in place of the general advice, measured on the finished frame as the layout check measures text: `s3 / /data/steps/0/label: flow/swimlane text "…" does not fit on the finished slide (steps[0].label: measured 166px > available 76px, over by 90px); at 24px a task box of this swimlane (3 lanes, 7 columns) holds 2 lines of about 3 full-width characters; shorten the step name, use fewer columns for wider boxes, use fewer lanes for taller boxes, draw the flow as diagram/custom or, where authoring raises the text size, lower authoring.body_font_min`. A name within those numbers is accepted. A flow label that finds no free place gets advice without numbers, because its room depends on the routes around it. `flow/sequence` names its texts (`/data/participants/1/label`, `/data/messages/3/label`) and gives capacity the same way: `… (messages[1].label: measured …); at 24px a message label of this sequence (3 participants) holds one line of about 15 full-width characters, the room between two neighbouring lifelines; shorten the label, use fewer participants for wider gaps or, where authoring raises the text size, lower authoring.body_font_min`, and for a name `at 24px the box of a participant of this sequence (6 participants) holds 2 lines of about 6 full-width characters; …`. More messages than the height holds are a `PART_TEXT_OVERFLOW` at the first message without room (`/data/messages/9`): `flow/sequence messages do not fit: at 24px this frame holds 9 of the 10 messages below the participants, …; use at most 9 messages, split the sequence across slides, enlarge the part frame or, where authoring raises the text size, lower authoring.body_font_min`. A text that its preset does not name (a diagram, a table cell, a decision table) is given by what it says. A diagram node or group that is outside the canvas is `PART_INVALID` with its `path` (`/data/graph/nodes/2`) and every violated condition with its values. Several texts of one part are all listed, in drawing order, and the order follows the input's slide order. The slide ID comes from the input, never from an element ID such as `guided-part-2-…`. An input that fails its other checks still gets the diagnostics of its parts after those checks, and a layout that does not fit is still reported for the slides that compiled. At most 200 problems are listed; a final issue gives the number left out. `validate_guided_presentation` and `create_guided_presentation` share this check, and a failed creation stores nothing. `create_part` and `add_part` keep reporting the first text that does not fit.

The optional `warnings` array has the same shape and lists what does not stop creation, so `ready` is not affected: `SOURCE_LINE_SHORTENED` (see the evidence `label` above) and `SMALL_TEXT` for a diagram's edge label, edge badge or group heading that is drawn below the body floor, because the diagram keeps those at the size it draws them. Its `path` is the field to change (`/data/graph/edges/0/label_font_size`), and its message gives the drawn size and the size to ask for, the floor divided by the scale the part is drawn at; for a badge or a group heading it also gives the `badge.size` or `header_height` that size needs, because `validate` rejects a font that its badge or header band cannot hold (for a badge, the layout check of the finished slide also counts the text insets, which do not scale with the diagram). The scale follows the part's frame, so look at the preview. `preflight_presentation` words the same finding for the created slide. A `diagram/custom` part also lists what the diagram finds about the finished slide, the findings that an edit of the diagram returns as `graphDiagnostics`: `GRAPH_LABEL_OVERLAP` and `GRAPH_LABEL_BORDER_OVERLAP` (an edge label over a node, another label or a group border), `GRAPH_EDGE_LABEL_WRAPPED` (an edge label that found no one-line position and was broken into lines), `GRAPH_NODE_LABEL_SHRINK_LIMIT`, `GRAPH_NODE_LABEL_SHRUNK` and `GRAPH_NODE_DETAIL_SHRUNK` (a node text that is drawn smaller than it asks for, because the node has no room for it) and `GRAPH_NODE_PADDING`. Their `path` is the edge label, the node or its text size (`/data/graph/edges/1/label`, `/data/graph/nodes/0`, `/data/graph/nodes/0/font_size`), the message names the edge or node and the diagram, and `preflight_presentation` reports the same codes for the created slide (the padding as `CONTAINER_PADDING`). Like `diagnostics`, at most 200 warnings are listed; `warnings_omitted` is the number left out, and is absent when none were.

Through MCP, `validate_guided_presentation` accepts the one-line and three-line rules of part texts and the paired item counts of comparison panels as input and reports each violation as a `PART_INVALID` diagnostic with its `path` (for example `/data/panels/1/items`), together with the other checks, while `create_guided_presentation` and the tools that create or edit a part reject it. The published input schema carries those rules as `pattern` (`^[^\r\n]*$` for a line, `^[^\r\n]*(\n[^\r\n]*){0,2}$` for at most three lines) and as the description of `panels`.

### Finding Relationship Diagrams And Reviewing The Deck's Mix

The default is to consider an explanatory visual before a bullet-only page, and the part follows the relation the content states. Where it relates, bounds or hands off named things (system architecture, who passes what to whom, a concept and its instances) the parts are `diagram/custom`, `flow/swimlane` and `correlation/c4-container`, and `flow/sequence` (a sequence diagram) where the content is messages between participants in order; a list with an icon per item does not show the relation, and a request for more icons or a "visual" style does not replace one. A request for text only, or for no diagrams (globally or for named pages), still wins; there is no new parameter, quota or toggle.

`part_catalog` reaches `diagram/custom`, which is the managed graph behind `add_graph` and `graph_catalog` and not one of the 145 presets. The core response lists it under `related` with `keywords`, `use_when`, `avoid_when` and an example that `add_part` accepts (`data.kind:"diagram"`). MCP `part_catalog` searches it with the presets when `query` or `preset_id` is given (`architecture`, `concept`, `relationship`, `boundary`, `handoff`, or `preset_id:"diagram/custom"`), placing it first; the paged listing without a query is unchanged. The same guidance is in the server's initialization text, the descriptions of `part_catalog`, `create_part`, `add_part`, `validate_guided_presentation` and `create_guided_presentation`, `authoring_capabilities.visual_default` and the authoring workflow.

The deck's mix is returned for review, not as a target. `validate_guided_presentation` returns `expression` and `preflight_presentation` returns `layout.deck_composition` (without `layout` in the SDK), both `{slides, parts:[{preset,slides,instances}], other_presets?, longest_runs:[{preset,slides,first_slide_id,last_slide_id}], relationship_diagrams, relationship_presets, without_parts, stale_parts?, note}`. `slides` counts the slides that hold a preset at least once and `instances` every part of it; `longest_runs` lists consecutive slides that hold the same preset, only for runs of three or more. `relationship_diagrams` counts slides holding `diagram/custom`, `correlation/*`, `radiation/*`, `tree/*`, `flow/swimlane` or `flow/sequence`. Only managed parts are classified: slides with none (text-only, hand-drawn, imported) are counted in `without_parts`, and relations drawn by hand are not recognized. `stale_parts` appears only when it is above zero: it counts the managed parts edited by hand after they were created, which stay under the preset recorded for them although what is drawn may no longer match it (the guided `expression` describes input that has no such parts and never carries it). A result such as `list/icon-rows` on 27 of 49 slides with no relationship diagram is a prompt to reread the content, not an error. `deck_composition` covers the whole deck whatever pages the preflight selects.

Actual charts retain their existing renderer's conventions. Common-axis small multiples, forecast line styles, direct end labels and quantitative area plots may require manual composition. An arbitrary part is not automatically transformed into a fully compliant consulting compound visual. Follow the capability metadata and inspect the actual PPTX.

The complete ledger and evidence text are preserved in notes for `full`, and in the separate creation record for `summary`/`none`, including assumptions and source references. Review them before redistribution. Subsequent manual edits can invalidate the original reasoning or source declarations; they are not continuously revalidated by the guided compiler. Existing native part fingerprints continue to protect manual changes from destructive regeneration.

### Remaining Limits

Typed batches reduce separate edit requests; they do not make the core a
stateful document service or add SVG caching. A general report-layout catalog,
preflight overlap aggregation, finding prioritization and preflight contrast
analysis are not implemented by this feedback work (the check `accessibility` compares
text with known solid backgrounds; see [Phase 6 review](review-phase6.md)). Existing bounded findings
and separate accessibility checks remain as documented, not a combined
automatic quality verdict. These are future candidates, not delivered features.

## Delivery Bundles

`finalize_presentation` requires the current `deck_id`, `expected_revision`, `expected_hash`, and a new `name` (1-60 ASCII letters/digits/underscore/hyphen; first character alphanumeric; Windows reserved names rejected). It never overwrites existing outputs or changes the document/Undo history. The server must have an operator-approved `--output-dir`.

```json
{
  "deck_id": "<current deck handle>",
  "expected_revision": 1,
  "expected_hash": "<current document SHA-256>",
  "name": "review-delivery",
  "options": {
    "page_indices": [0, 1, 2],
    "pdf": true,
    "preview": "contact_sheet",
    "preflight": true,
    "notes": true,
    "source_report": true,
    "max_dimension": 1280
  }
}
```

Only enable `notes` / `source_report` when separate plaintext exports are intended. Both default off. The PPTX itself still retains notes, also those made from a report, and may include the [report](../api.md#reports-in-the-file) that the slides were made from, sources/bindings and complete guided creation records; finalization is not a redaction tool. `export_clean_copy` makes a copy without them, and without the notes where `categories` has `notes`.

| Output | Scope and default |
| --- | --- |
| `name.pptx` | Always the complete presentation, preserving normal export/native/source checks |
| `name.manifest.json` | Always; file names, sizes, SHA-256 hashes, document revision/hash, producer, actual checks and limitations |
| `name.pdf` | Optional, default off; selected pages in requested order |
| `name-overview.png` | Default contact sheet of selected pages; `preview:"pages"` writes `name-page-NNN.png`, `"none"` disables PNG |
| `name-notes.txt` | Optional, whole-deck notes and ledger; UTF-8 BOM, plain text, not executed |
| `name-sources.json` | Optional, whole-deck source hashes/attributions/binding locators; no source body, rows or raw values |

PDF, images and visual preflight select 1-8 unique zero-based pages, and `preflight_scope:"all"` has the preflight inspect the whole deck. Compact MCP delivery defaults to a 640px contact sheet of the first eight pages and the preflight of every page; `page_indices` limits both. Its `page_scope` counts the distinct pages the call actually rendered (PDF, preview images) or preflighted, not the pages requested, and names as `drawn` the rendered ones where they are fewer; `checks.static_render_page_indices` and `checks.preflight_page_indices`, in the response and the manifest, list them. Explicit options override these defaults. Core/SDK and MCP `detail:"full"` select all pages and reject more than eight when visual output/checks are requested. A full-PPTX-only delivery can use `preview:"none", preflight:false` on larger decks; it renders and inspects no page, so `page_scope` reports `selected:0` and every page as `unselected`, with or without `page_indices`. The PPTX always includes every slide. The manifest and each file record their actual scope; selected visual checks do not certify other pages. PNGs retain the 160-1600px/2MiB preview limits; `min_font_size` defaults to 16. Decoded files plus manifest are limited to 32MiB (`max_output_bytes` may lower this), the core response obeys its capacity profile, and MCP response is at most 4MiB. `include_images:false` omits the response thumbnail without disabling saved previews.

All artifact generation, hashes and response sizing finish before filesystem publication. Every destination is checked first, all files are staged with exclusive temporary creation, and outputs are hardlinked in order with the manifest last. This is **not crash-atomic** or a guarantee against hostile local directory replacement. No published file is removed on failure. `BUNDLE_PUBLICATION_FAILED` returns `not_published`, `partially_published` or `published_with_error`, exact `published_paths`, `pending_filenames` and cleanup diagnostics. A name that is already taken returns the code `NAME_TAKEN` with the same fields and `existing_filenames`, the names found in the output directory; `export_pptx` onto an existing name answers `<filename> already exists in the output directory; choose another filename`. Choose another name: nothing is overwritten. Inspect existing files/manifest hashes; use a new name for another complete delivery. Cancellation can occur after publication, so never assume a cancelled request wrote nothing. There is no automatic retry or resume.

`status:"complete"` means requested files were generated and published, not that preflight found no warnings/errors. Inspect `checks` and the full manifest. Structural/native preservation, renderer findings, source-binding consistency and their page scopes are distinct from Office visual parity, source authenticity/freshness, semantic truth and accessibility certification. The latter are not performed. Source attributions and locators can still be sensitive even without raw content. Guided declarations remain in notes or creation records, not authenticated source records.

Core `prepare_delivery` and SDK `session.prepareDelivery(options,{expectedRevision?,expectedHash?,signal?})` return an in-memory bundle only. File publication belongs to the MCP host; no new filesystem or network authority is added to core or SDK.

## Reproduce

```sh
npm run core:build
node tools/guided-demo.mjs .artifacts/my-guided-examples
node tools/parts-demo.mjs .artifacts/my-parts --japanese
```

Use new or empty output directories. The guided demo uses the official MCP SDK over stdio to retrieve guides, validate/create all four Japanese examples, export, reopen, edit and undo exactly. It writes the structured inputs beside each sample. The Japanese parts demo requires local Studio at port 4174 and verifies every inserted slide; the normal English demo reuses screenshots from the existing all-preview test. No commit, publishing, or model inference is performed by these examples.