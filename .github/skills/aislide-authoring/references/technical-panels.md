# Technical Briefing Style

Use this reference when the user requests a technical briefing with keyword
headings, restrained color, meaningful icons, tinted panels, icon cards, role
shifts and step cards. It is an explicit visual choice, not the default for
every presentation.

## Fixed Visual Contract

- For `component_profile:"technical_briefing"`, read it with
  `get_design({deck_id,component_profile})` and use its shared frames. Short readings and takeaways are open text, not mandatory
  tinted rectangles. The reference chrome below is an explicit alternative;
  do not mix its geometry with a component profile or an imported template.
- Select one installed Japanese-capable font at presentation creation. Keep the
  same family across headings/body/notes and inspect fallback warnings. Font names
  do not install or license fonts.
- Use a white 1280x720 canvas, a small blue section label, a keyword heading and
  a thin header rule. Avoid a second long summary line repeating the heading.
- Reference chrome: section at (108,20), 12px; heading at (108,44), 32px;
  header icon at (56,42), 32x32, within a 48px pale circle; rule at y=98;
  source/footer at (48,680), 11px. Keep necessary caveats visible.
- For customer/PDF distribution call `set_references` with explicitly approved
  `publish:true` URLs and stable slide IDs; inspect `publication.excluded`.
  Reserve x32..1248/y616..672 for 16px reference markers above source/page labels
  at y680. Use a body bottom at or above y608 for this reserved-band variant.
  Markers search only the bottom quarter with at least 8px clearance. For dense
  imported slides explicitly choose `placement:"appendix_only"`: no marker or
  footnote is added to the cited slide; a separate appendix caption shows current
  1-based deck page numbers without copying private titles or notes. No automatic
  fallback or body shrinking occurs. Caption frames reserve maximum supported
  number widths and stay fixed through reorder, deletion and appendix movement.
  Ordinary edits keep reference placement and page order; resolve
  `REFERENCE_COLLISION` through body edits or explicit `set_references`.
  Include appendix pages in the exported PDF; subset PDFs retain full-deck
  numbers, not subset-local numbering. Never rely on notes alone.
- Use left-aligned body text, nominally 18px, in a fixed content region. Do not
  shrink text to make an overfull panel fit. Shorten with approval, enlarge the
  region, or split the explanation while preserving required content.
- Fix semantic color roles. The comparison defaults use a neutral pale left
  panel/lavender heading and pale green right panel/teal heading. Color is not
  evidence that an alternative is better. Override colors explicitly when needed.
- Icons must represent the row's meaning, not fill empty space. Reuse an installed
  icon library or approved image assets. Do not redraw source screenshots as icons.

## Choose By Relationship

<a id="selection-discriminators"></a>
### Selection Discriminators

Start with the reader question and the actual supplied relation, not the item
count or a favorite preset. Select the primary visual before resolving slots.
Compare at most three plausible candidates and record the selected reason and
why the nearest alternative is worse for this page. These are short decision
records, not a request for private chain-of-thought or a particular model's mind.

| Nearest choices | Prefer the first when | Prefer the second when | Reject or verify |
| --- | --- | --- | --- |
| Managed graph / layer stack | Subjects, boundaries, generation, dependency or communication must be connected | Supplied categories really are ordered or layered | A definition and tenant instances are not layers; label what each arrow means |
| Native table / `contrast/panels` | Alternatives share explicit criteria or comparable values | Two approaches need paired explanatory statements | Do not repeat the same labels in a diagram and table without adding a distinct reading task |
| `icon-columns` / `icon-cards` | Equal peers have short comparable descriptions | Each item bundles several attributes, points or a status | Cards are not a default for unrelated relations or a way to fill white space |
| `open-steps` / `vertical-flow/rail` | Short ordered actions should be seen together | Longer explanations need sequential vertical reading | Do not turn equal concepts into a causal sequence |
| Ordered steps / `roadmap` | The meaning is operation order | Supplied phase, action and outcome must be associated | Roadmap spacing is not elapsed-time proportion; do not invent dates |
| Full-width image above readings / image beside readings | A wide original diagram needs width to trace labels and paths | The source remains legible beside short explanatory text | Compare actual source-label size and aspect, not only whether the image fits |
| `screenshot-callouts` / `source-reading` | The reader must locate exact controls or states in a screenshot | The reader needs interpretation of the whole diagram | Positions come from the approved image; never guess coordinates or silently redraw it |

Use this order: question -> supplied relation -> primary visual -> viewing and
content constraints -> candidate comparison -> shared style roles -> resolved
layout -> representative image review. Multi-panel parts may occupy one full
visual slot; `focus/full` alone is not a semantic choice or evidence of quality.

### Contrastive Examples

The following are editorial examples, not new facts or prescribed deck outlines.

- Definition and instances: use one definition connected to supplied instances
  with the same relationship label. A stack plus a table repeating both names
  is weaker when there is no ordered hierarchy. Use `entity-instance-map` only
  for its bounded one-to-many contract; arbitrary architecture remains a graph.
- Wide protocol figure: keep the original large above two or three readings
  when tracing its arrows is the reader task. A narrow image beside redundant
  prose is unsuitable when its labels become unreadable. `source-reading`'s
  `visual-top` uses `media/figure-readings` with compact open readings. Compare
  actual contained image width, not slot width. Recommendations use the standard
  1280x720 technical profile and require a 10% gain; preview the actual deck.
- Settings screen: map supplied relative positions to callout explanations.
  A complete screenshot with small unreadable labels and an unanchored list is
  insufficient for locating a setting. `screenshot-reading` uses the existing
  managed callout part. Its `detail_views:true` keeps the complete original plus
  1-3 enlarged source crops, with numbers outside the original. The technical
  recipe enables this mode. Split pages if detail plus explanation cannot fit;
  do not silently fall back to an unreadable full-screen image.
- Three short peers: use open icon columns. Cards become useful when each peer
  also needs points or a status. More containers or more part kinds are not
  inherently better. Preserve a repeated layout when the same comparison is
  intentionally shown on several pages.

### Shared Components And Acceptance

Read the profile with `get_design` once for the document before adding content. The
optional `technical_briefing` profile is shared by pattern composition and
recipes; its title/body/takeaway/source/page roles also guide manual elements.
It has one small text size and the takeaway in one place on every page, for
dense pages with short text beside diagrams, tables or screenshots. A page of
few words looks empty in it: leave the profile out, and the design sizes text
and boxes to the content.
Keep family, size, frame, padding, alignment and fill consistent by role. Give
conditional takeaways an explicit primary/context variant without dropping
conditions. Do not force cover, divider, source appendix and body diagrams to
share the same role.

### Containment And Emphasis

- Do not mark a box with a strong line along its top or left edge. Start with open
  text, aligned headings, meaningful icons and measured spacing. Keep a container
  when it communicates a real boundary, warning, comparison or bundled attributes,
  and draw it as the deck draws its cards (`card` of `get_design`).
- A one-sentence takeaway is a compact emphasized line, not a large empty band.
  Distinguish it from the source with a boundary or a deliberate container.
  Keep conditions nearby in a secondary role; do not hide them to simplify it.
- Specify important words as rich-text runs with deliberate bold/color. Preserve
  normal body text around them. Do not auto-highlight guessed keywords or color
  every sentence. A message slot accepts `kind:"text"` and explicit paragraphs.
- Use `list-horizontal/icon-columns` for short peers, with supplied Lucide icons
  that name their meaning. Do not put an icon in every box or add one just to
  compensate for empty space. Use cards when several attributes truly belong
  together, not for every sentence or every page section.
- Match content area to measured text and source media. Do not stretch a small
  note across a large rectangle, remove useful whitespace mechanically, or vary
  layouts only for novelty. Review density and grouping across adjacent pages.

Use `component_profile.emphasis_variants` to choose `inline`, `rule`, `outline`,
`tint`, `closing` or `solid`. `auto` uses supplied `strength` (`subtle`, `normal`,
`strong`) and `relationship` (`supporting`, `standalone`, `contrast`,
`conditional`): subtle context stays inline; a normal supporting conclusion or a
conditional qualifier gets a thin separator; a strong qualifier, standalone or
contrasting content gets an outline; a strong supporting point gets a tinted
surface. A qualifier never gets the tint automatically. `closing` and `solid` are
explicit only. Explicit `style` overrides this mapping.
These are display decisions, not inferred severity or semantic verification.
Give each slide at most one conclusion and choose its placement with
`component_profile.message_placements`: `pattern.lead:true` with a `lead-message`
slot for a claim read first (style `inline` or `rule` only), a bottom
`message_band` with `closing` or `solid` for a conclusion after the body, a
qualifier folded into its row with `detail_emphasis` on `list/icon-rows`, or no
summary when the title already states the claim. Do not combine a lead with a
closing line or solid band; use `solid` on a few summary slides only, and mark
phrases on it with bold rather than the accent color. The full decision table is
in `docs/authoring/technical-explainer.md`.
Recipes accept `takeaway_emphasis`; a pattern slot accepts `kind:"emphasis"`
with rich `paragraphs` and `emphasis`. Manual additions use the resolved variant
frames unchanged. Preserve explicit words, icons, conditions and source hierarchy.
Place a selected surface or separator before its text in the actual element
order; accessibility reading order is not the paint order. Inspect rendered
text visibility even when geometry and content-preservation checks pass.

For precise screen borders, supply `target_region:{x,y,width,height}` in 0-1
original-image fractions. It must contain the callout point. Core uses the same
region for the original outline, enlarged outline and leader attachment. A crop
extent is not automatically the UI control boundary. Oversized regions require
more detail area or split pages, not silently reduced zoom.

Accept a representative page only after checking: the reader can trace the
required relationship, the primary visual is evident, source labels are readable
at delivery size, callout explanations match locations, necessary caveats remain
visible, repeated text adds a different function, and equal roles use equal
formatting. Record a page-specific failure and the smallest correction. Automated
geometry and source-byte checks do not prove these human-reading properties.

| Information | Representation |
| --- | --- |
| Two states or approaches explained through paired statements | `contrast/panels` |
| 2-4 short equal-status concepts, each with icon and explanation | `list-horizontal/icon-columns` |
| 2-6 peers that each bundle multiple attributes, points or status | `list-horizontal/icon-cards` |
| 2-6 stacked statements, risks or capabilities with detail | `list/icon-rows` |
| 2-5 explicit from-to changes (roles, metrics, operating model) | `before-after/shift` |
| 2-4 ordered steps with outcomes, optional supplied images | `flow/cards` |
| Agenda or chapter list with durations | `list/agenda` |
| Messages between 2-6 participants in order (a sequence diagram) | `flow/sequence` |
| A plan with start and end dates, status and milestones | `gantt-chart/schedule` |
| 2-8 dated events, without durations | `flow/milestones` |
| Options against requirements: has it, partly, not (2-5 x 2-8) | `matrix/checks` |
| Items placed on two named axes, with a list | `matrix/quadrant` |
| Strengths, weaknesses, opportunities, threats, or any 2 x 2 of texts | `matrix/swot` |
| Arguments for and against one option, of unequal number | `contrast/pros-cons` |
| Items with a status, an owner and a due date | `list/checklist` |
| Layers with their components and a pillar across them | `layer/stack` |
| Who reports to whom | `tree/org-chart` |
| Commands, source code or terminal output as text | `list/code` |
| Numeric scores, common criteria, or three or more alternatives | Matrix/table |
| Architecture, boundaries and handoffs between systems | Managed graph |
| Equal-status topics without icons | Open rows/columns/grid |
| Required product screenshot | Original image plus focused annotation |
| Screenshot with numbered UI callouts | `list-enumeration/screenshot-callouts` |
| Headline metrics with change and status | `list-horizontal/kpi-cards` |
| Metrics against a target and qualitative ranges | `horizontal-bar-graph/bullet` |
| Plan versus actual by line item | `water-fall/variance` |
| Options rated on shared criteria (0-4) | `matrix/harvey-balls` |
| Comparable numbers where hot spots matter | `matrix/heatmap` |
| Responsibilities per task and role | `matrix/raci` |
| Scored risks with actions | `matrix/risk` |
| Few causes explain most occurrences | `vertical-bar-graph/pareto` |
| Process stability over time | `line-graph/control-chart` |
| Candidate causes for one effect | `tree/fishbone` |
| Handoffs between roles or systems | `flow/swimlane` |
| Quantities that split and merge across stages | `flow/sankey` |
| Customer stages, touchpoints and emotions | `flow/journey` |
| Containers inside one system boundary | `correlation/c4-container` |

Plan the page mix by reading task: open columns, rows, shifts, steps, graphs,
required tables and occasional justified cards. Do not convert every page to cards.
In `compose_slide`, the `comparison` block remains a matrix. To request these
visuals, use a `part` block with the preset, or insert it with managed
`add_part`. Pass `show_title: false` on the `part` block to omit its internal
title band (88px, or 80px for `interactive/*`). `spec.title` stays as metadata,
and `interactive/*` still requires it. `add_part`, `create_part`, `insert_part`,
`update_part`, `add_graph` with a `layout` and `update_graph` apply the same rule
to `layout.show_title` (default true): a blank `spec.title` with a visible band
is rejected, so set `layout.show_title:false` when the slide already has a title
(a graph with `GraphSpec.show_title:false` has no band). A `diagram/custom` part
with a blank title takes the one in `data.graph`. A part without a
`layout` keeps its legacy placement and its band, and is not checked. Preflight
reports older saved parts that have a layout as `PART_TITLE_BAND_EMPTY`.

When the user has not asked for free placement, no layout patterns or an
existing template, choose the body pattern with `layout_patterns` by relationship: `split/1-1` for two approaches, `split/2-1` for a main
image/diagram with explanation, `focus/full` for one overview, `columns/3` for
three peers, `media/screenshot-callouts` for numbered UI screenshots. Resolve it
with `deck_id` and pass slot frames unchanged as `PartSpec.layout` or element
frames. When a slot holds a part, add `part_preset` and copy `part_fit.fit` to
`layout.fit`; to choose a pattern for a shape-sensitive part (cycle, radial,
pyramid, map), search with `part_preset` and prefer the top-ranked stretch
slot. A multi-panel part such as `contrast/panels` fills one slot; do not split
it across slots. When `fits` is false, follow `fallback` or split the content.

Open, divide and close a deck with `compose_slide` and the patterns
`structure/cover`, `structure/section`, `focus/statement`, `text/quote` and
`structure/closing`. Grounds, sizes and line breaks come from the design of the
deck, so do not draw a cover by hand. Put the date, organization or presenter in
`meta`, a chapter number in `number` and a photo as a `picture` block in
`picture` ([how to choose one](visual-selection.md#photos-on-covers-and-chapter-pages)), and leave an optional slot out rather
than inventing text for it. The other slides get their numbers by themselves.

On a content slide `compose_slide` chooses the heights of the boxes, the text
size, the distance of the lines and the space between paragraphs from the
content. Do not add blank paragraphs, sizes or spacing to fill a page, and do not
write numbers into the labels of `sequence/steps-h`. Give a card a short label
and a detail of one or two sentences. An item of `cards` and a `metric` take
`icon:{name:"shield-check"}` (`find_icons` finds names): use it where the
picture says the same as the label, for all cards of a row or for none, and leave
`alt` out. A picture takes a `caption` where the pattern has no caption slot.
A bold first paragraph heads the paragraphs after it.

## Icons

1. Give icons by name where a part, a graph, a card or a metric has an `icon` field:
   `icon:{name:"shield-check"}`. The server draws the icon in the accent of the
   card, row, panel or node, so leave `color` out unless the icon needs its own
   (`"@accent2"` or RGB). Never generate SVG/base64 through the model.
2. Choose icons for meaning: one icon per concept, the same icon for the same
   concept through the deck, and none where the label is a number or a date.
3. `find_icons({query})` searches the installed Lucide library (ISC) by name,
   tag, category or concept, in English or Japanese ("approval", 「承認」), and the
   Azure, AWS and GCP service icons (`library:"azure"`), whose ID is the name. An
   unknown name is refused with near names; take one of them if it fits.
4. The icon is decorative beside its label. Give `alt` only when it says something
   that the label does not. It keeps its color when the theme changes later: give
   the name again in `update_part` or `update_graph`.
5. `image` fields take a PNG or JPEG, no name and no SVG. An icon that stands alone on a slide goes in with
   the operation `add_picture` and `icon:{name}` in the place of `asset_id`. An own
   SVG is registered with `register_assets`; its `asset_id` in an `icon` field is drawn.

Without supplied icons no decorative stand-ins are generated. Use approved
images for step cards through `register_assets`/`prepare_assets`.

## Briefing Part Contracts

Fetch `part_catalog({preset_id})` and the complete `apply_operations` schema.
A typical body frame below the reference chrome is
`"layout":{"x":48,"y":120,"width":1184,"height":540,"show_title":false}`.
For the reserved reference-band variant, use height 488 (body ends at y608)
instead of 540. Longer reference markers may require a taller reserved band.

- These parts render at the layout frame size; they are not scaled. Fonts are
  fixed: headings 18px, body `body_size` 14-22 (default 16), captions, tags and
  pills 12-13px. Overflow rejects with the failing text; shorten it with
  approval, enlarge the frame or split the slide. Run preflight with
  `min_font_size:12` for this style or omit captions/tags.
- Cards and steps shrink to their measured content height and rows use at
  most 112px pitch, top-aligned. Remaining frame space stays empty; size the
  frame or add a separate element instead of stretching content. Step
  chevrons align with supplied images, otherwise with the step pills.
- Optional `message:{text,detail?,fill?,color?}` adds a takeaway band directly
  below the content (default dark `@dk1` with `@lt1`, e.g. `color:"D9F0A3"`;
  a pale `fill` with a matching dark `color` for cautions). Not on agenda.
- Labels allow at most three LF lines. Colors are hex or theme keys.

| Preset | `data.kind` and fields |
| --- | --- |
| `list-horizontal/icon-cards` | `icon_cards`: `cards` 2-6 `{label<=48, caption<=64, detail<=240, points<=4x80, tag<=40, icon, accent}`, `columns` 2-4 (max two rows), `numbered`, `body_size`, `message` |
| `list/icon-rows` | `icon_rows`: `rows` 2-6 `{label<=60, detail<=200, icon, accent}`, `boxed`, `body_size`, `message` |
| `before-after/shift` | `shift_rows`: `rows` 2-5 `{from<=48, to<=48, caption<=64, detail<=200}`, `from_label`/`to_label` <=24, `accent`, `body_size`, `message` |
| `flow/cards` | `step_cards`: `steps` 2-4 `{label<=48, detail<=240, points<=4x80, outcome<=64, image, icon}`, `step_label` <=12 (default STEP), `accent`, `body_size`, `message` |
| `list/agenda` | `agenda`: `items` 2-7 `{label<=60, detail<=120, meta<=16}`, `accent` (number badge, default `@dk1`) |
| `list-enumeration/screenshot-callouts` | `screenshot_callouts`: `image` (registered screenshot), `callouts` 1-6 `{x, y, label<=48, detail<=200}` with `x`/`y` as 0-1 fractions of the source image, optional `detail_views:true` for 1-3 readable crops plus the original, `accent`, `body_size`, `message` |

Step images are cover-cropped without distortion; badges and icons stay square.
Never hand-place numbered badges or numbered legend rows next to a screenshot:
use `screenshot-callouts`, read callout `x`/`y` from the image itself, and
preview once. Preflight `NUMBERED_SEQUENCE_UNEVEN` flags hand-placed numbered
columns or rows with uneven pitch or left edges; entries of different length are
even where the gaps between them are.

## Non-Card Part Contracts

Select the information relationship before selecting a container. Use native
frame rendering and fixed typography; enlarge or split a part that rejects
overflow. Do not replace facts or drop qualifiers to make a layout fit.

| Preset | `data.kind` and fields |
| --- | --- |
| `flow/open-steps` | `open_steps`: 2-5 `steps:{label<=48, detail<=160}`, optional `accent`; common horizontal axis |
| `vertical-flow/rail` | `rail_steps`: the same fields and count; vertical rail with aligned explanations |
| `flow/roadmap` | `roadmap`: 2-4 `phases:{period<=24 (one line), label<=48, detail<=160, points<=4x80, outcome<=64}`, optional `accent` |
| `list-horizontal/icon-columns` | `icon_columns`: 2-4 `items:{label<=48, detail<=200, icon?, accent?}` (`IconColumn`), no enclosing cards. They have no `detail_emphasis`; use `list/icon-rows` for inline phrase emphasis |
| `list-horizontal/fact-columns` | `fact_columns`: 2-6 `items:{value<=24 (text), label<=48, unit<=12, detail<=160, qualifier<=100}`, optional `columns` 2-3 (max two rows) and `accent` |
| `list-horizontal/image-columns` | `image_columns`: 2-4 `items:{image, label<=48, detail<=160, caption<=80}`; approved images contain without cropping |
| `flow/sequence` | `sequence`: `participants` 2-6 `{id, label<=24}`, `messages` 1-12 in order `{from, to, label<=40 (required, one line), reply}`; `from`/`to` are participant IDs, the same ID in both draws a loop beside that lifeline, `reply: true` a dashed return arrow |

A sequence is drawn as participant boxes, dashed lifelines and one arrow per
message, top to bottom; do not build one from helper nodes of
`diagram/custom`. A label is one line above its arrow, in the gap beside the
sender's lifeline on the receiver's side. Names and labels are 16px, and guided
creation sizes the boxes and rows for the raised text: at 24px
(`authoring.context: "projection"`) nine messages fit, and a label holds about
23 full-width characters with two participants, 15 with three, 11 with four, 8
with five and 7 with six. What does not fit is reported with those numbers at
`/data/messages/N`, `/data/messages/N/label` or `/data/participants/N/label`;
shorten, use fewer participants or split the exchange across slides.

Milestones, qualifiers and captions use 14px, headings/body use 18/16px;
headline facts use 44px with 22px units. Roadmap spacing is categorical, never
elapsed-time proportion. Keep denominators/conditions with each supplied fact;
mixed units are not quantitatively compared. Register source images once and
pass the handles. Do not turn unrelated facts into a causal flow or add icons
for decoration. Reconsider repeated card compositions only when relationships
differ; preserve deliberate comparison consistency. If `part_fit.fit` is
`native`, use the returned frame and omit `PartSpec.layout.fit`.

## Parts That Choose Their Text Size

These ten presets begin with large type and step down until everything fits, never
below 14px. Do not set a size: use fewer or shorter entries for larger text. They
refuse what does not fit, with its path, what the place holds and at which size.

| Preset | `data.kind` and fields |
| --- | --- |
| `gantt-chart/schedule` | `schedule`: `tasks` 1-10 `{label<=40, start, end, group<=32, status, progress 0-1, owner<=12}`, `milestones` 0-6 `{label<=24, date, task}`; days are `YYYY-MM-DD`; `status` planned/active/done/late; optional `start`, `end`, `scale` week/month/quarter, `today`, `legend`, `words` |
| `flow/milestones` | `milestones`: `events` 2-8 `{date<=16, label<=40, detail<=100, emphasis}` in date order, `spacing` equal/proportional (proportional needs `YYYY-MM-DD` or `YYYY-MM`) |
| `matrix/checks` | `checks`: `columns` 2-5 `{label<=24, highlight}`, `rows` 2-8 `{label<=48, cells}`; a cell is `yes`, `partial`, `no`, `na` or a text of up to 12 characters; optional `corner_label<=24`, `note<=120`, `legend`, `words` |
| `matrix/quadrant` | `quadrant`: `x_axis`, `y_axis` `{label<=24, low<=12, high<=12}`, `items` 1-8 `{label<=32, x 0-1, y 0-1, detail<=80, emphasis}`, optional `quadrants` 4x24 (top left, top right, bottom left, bottom right), `highlight` top_left/top_right/bottom_left/bottom_right |
| `matrix/swot` | `swot`: `panels` 4 `{heading<=24, points 1-4x80, emphasis}`; no headings for a SWOT, four of your own for another frame; optional `columns` 2x16, `rows` 2x16 |
| `contrast/pros-cons` | `pros_cons`: `pros` 1-6x100, `cons` 1-6x100, optional `pros_label<=24`, `cons_label<=24`, `verdict<=120` |
| `list/checklist` | `checklist`: `items` 2-8 `{label<=60, detail<=100, status, owner<=16, due<=12}`; `status` open/done/blocked/na; optional `legend`, `words` |
| `layer/stack` | `stack`: `layers` 2-6 from the top `{label<=24, detail<=80, items 0-5 {label<=28, emphasis}, emphasis, icon}`, optional `side {label<=24, items 0-4, position right/left, emphasis}` |
| `tree/org-chart` | `org_chart`: `nodes` 2-15 `{id, parent, name<=32, role<=48, emphasis, assistant}`; one node without `parent`, up to four levels, up to two assistants of the top box |
| `list/code` | `code`: `code` up to 18 lines of 80 columns (a full-width character is two), `language<=16`, `caption<=80`, `style` code/terminal, `line_numbers`, `highlight` 0-4 `{from, to}`, `callouts` 0-4 `{line, text<=100}` |

At 24px (`projection`) plan for about 7 tasks (5 with groups), 8 events, 6 rows of
marks, 5 quadrant items with a detail, 2 points per SWOT field, 3 two-line pros and
cons, 4 checklist items with a detail, 5 layers, 3 levels of boxes with roles or 10
lines of code. Split the slide beyond that instead of lowering the text size.

Give `emphasis` or `highlight` to the one entry that the headline is about: it alone
has the accent color then. Leave it out where the slide has no such entry.
Never invent a date, an owner, a name, a status or a position: leave the field out,
write `open` in a cell, or ask. Legends and default words follow the language of the
part's own text; `words` replaces them. In guided creation every date and every
`x` and `y` needs a `numbers` entry with its path and value. A verdict repeats the
headline of a consulting page: leave it out there.

## Business Analysis Part Contracts

These presets share the briefing rules above: frame-size rendering, fixed
12-22px typography (a KPI value may grow to 44px), overflow rejection and an
optional `message` band (not on swimlane or C4). Supply numbers from approved
sources; the parts never invent data. Omitted label fields fall back to short
English words, so pass localized labels for Japanese decks.

| Preset | `data.kind` and fields |
| --- | --- |
| `list-horizontal/kpi-cards` | `kpi_cards`: `cards` 1-8 `{label<=48, value<=16 (text), unit<=12, delta<=40, status good/bad/neutral, comparison<=60}`, `columns` 1-4 (max two rows) |
| `horizontal-bar-graph/bullet` | `bullet_graphs`: `rows` 1-6 `{label<=40, actual, target, ranges 1-3 ascending (last = axis max), unit<=8, note<=80, lower_is_better}` |
| `water-fall/variance` | `variance`: `rows` 2-10 `{label<=32, plan, actual}`, `unit`, `plan_label`/`actual_label`/`variance_label`, `total_label` (adds a total row), `lower_is_better` |
| `matrix/harvey-balls` | `harvey_matrix`: `columns` 2-6, `rows` 2-8 `{label<=40, levels 0-4 per column}` (7 with both `message` and legend), `legend` 0 or 5 labels |
| `matrix/heatmap` | `heatmap`: `columns` 2-12, `rows` 2-10 `{label<=32, values}`, `unit<=4`, `midpoint` (default mean), `lower_is_better` |
| `matrix/raci` | `raci`: `roles` 2-8, `tasks` 2-10 `{label<=48, assignments ""/R/A/C/I/A/R per role}` (9 with the legend); exactly one A and at least one R per task; `legend` 0 or 4 labels |
| `matrix/risk` | `risk_matrix`: `risks` 1-10 `{id<=3, label<=48, likelihood 1-5, impact 1-5, action<=80}`, at most four per cell; `likelihood_label`, `impact_label`, `zone_labels` 0 or 4 |
| `vertical-bar-graph/pareto` | `pareto`: `items` 3-12 `{label<=24, value>=0}`, `value_label`, `cumulative_label`, `threshold` 0-1 (default 0.8) |
| `line-graph/control-chart` | `control_chart`: `labels`/`values` 5-32, `series_label`, optional `center`/`upper`/`lower` (default mean +/- 3 x average moving range / 1.128); after defaults `lower < center < upper`, and flat values need both limits |
| `tree/fishbone` | `fishbone`: `effect<=60`, `categories` 2-6 `{label<=20, causes 1-3 {text<=28, focus}}` |
| `flow/swimlane` | `swimlane`: `lanes` 2-5, `steps` 2-16 `{id, label<=40, lane, shape task/decision/event, column 0-6}`, `flows` 1-24 `{from, to, label<=16, exception}`; forward flows must not form a cycle |
| `flow/sankey` | `sankey`: `nodes` 2-16 `{id, label<=24, color}`, `links` 1-32 `{from, to, value>0}`, up to five stages, balanced intermediate nodes, `unit<=8` |
| `flow/journey` | `journey`: `stages` 2-6, `rows` 1-4 `{label<=16, cells<=60 per stage, boxed}`, `emotions` -2..2 per stage, `emotion_label`, `emotion_notes`, `highlight` |
| `correlation/c4-container` | `architecture`: `system<=40`, `elements` 2-12 `{id, label<=32, kind person/container/database/external, detail<=48}` with at most 3 people, 3 external systems and three inner rows of up to three (databases start a new row), `relations` 1-16 `{from, to, label<=24}` |

IDs are 1-24 ASCII letters, digits, `-` or `_`. Swimlane and C4 render through
the diagram engine with glued native connectors; the other presets are drawn
shapes, native freeforms or native charts. Swimlane returns, exceptions and
flows past occupied cells run through lane channels and column gutters. A
swimlane flow or C4 relation that would still pass through another box is
rejected rather than drawn. In PowerPoint those custom routes are freeform
lines: they keep their shape but do not follow a moved box, so change the part
data in AISlide instead of dragging steps in Office.

In guided creation the step frames of a swimlane take the height their names
need at the raised text size, up to the free height of the lane, and flow
labels get a frame for that size. Keep step names short all the same: at 24px
(`authoring.context: "projection"`) with three lanes a task box holds two
lines of about 3 full-width characters at seven columns, 4 at six, 5 at five
and 6 at four or fewer. Four or five lanes leave a task box one line; a
decision diamond holds one line of 2 to 4 characters with three or four lanes
and nothing with five. At 16px (reading) with three lanes a task box holds
four lines of about 4 characters at seven columns and of 9 at four. A name
that does not fit is rejected with a message that gives these numbers for
that swimlane; use fewer columns or lanes, shorter names or `diagram/custom`.

## Section Divider

No part is needed. On a new slide add: a `@dk1` rect over (0,0,1280,720) or its
left half, a 48x3 accent rule at (96,300), a 44px number at (96,316), a 36px
`@lt1` heading at (96,372), a 16px subtitle at (96,440) and optionally an approved
image on the right half with `fit:"cover"`. Keep the same geometry for every section.

## Panel Contract

Use `part_catalog({preset_id:"contrast/panels"})` and fetch the complete
`apply_operations` schema. A minimal synthetic PartSpec is:

```json
{
  "version": 1,
  "preset": "contrast/panels",
  "title": "",
  "data": {
    "kind": "comparison_panels",
    "transition": false,
    "panels": [
      { "label": "Separate", "items": [{ "text": "Context is rebuilt at each handoff." }] },
      { "label": "Shared", "items": [{ "text": "Context follows the investigation." }] }
    ]
  },
  "layout": { "x": 32, "y": 120, "width": 1216, "height": 528, "show_title": false }
}
```

Exactly two panels, each with 1-5 rows and matching row counts. Labels are at
most 64 Unicode scalars; row text at most 240. Both must be nonblank. Row icons
are optional `icon` objects; MCP accepts `{name}` or `{asset_id,alt?}` without
model base64.
Without supplied icons, no decorative stand-ins are generated. PNG/JPEG bytes
must pass the existing media limits. Images and circular badges retain their
aspect ratio in nonuniform part frames.

The panels look like the cards of the deck, and the text is as large as that of
the slide where it fits. The optional panel fields `fill`, `heading_fill`,
`heading_color`, `accent`, `icon_fill` and `body_size` (16-28px) are for a color or
a size that the user asked for: a text that does not fit at its `body_size` is
rejected, not drawn smaller. The arrow appears only with `transition:true`; use it
only for an actual transition.

For a `compose_slide` part block, omit `layout`: the composition supplies its
body region. Use direct `add_part` and reusable chrome when the reference's
header/body/footer positions must match. Retain managed metadata so later
changes can use `update_part`, native export/reopen and Undo.

## Verification And Reuse

1. Generate a representative page before expanding the deck. Review PNG output,
   not only JSON/structural validation. Compare hierarchy, color, icon meaning,
   line breaks and whitespace against the reference.
2. Require no overflow, missing glyphs, unexpected font fallback, distorted images
   or insufficient container clearance. Review remaining approximation notices;
   core preview success is not Office visual parity.
3. Keep the accepted font, style, part IDs and layout policy fixed. Change content,
   not the visual vocabulary, on subsequent pages. Do not silently fall back to
   a matrix after a panel validation error.
4. Confirm actual PPTX output, editability and native update/Undo. Preserve source
   documents and disclose any unverified reference pages or factual claims.

The repository's `tools/comparison-panels-demo.mjs` creates an editable example,
PNG preview and proof through the official MCP SDK. It accepts a new output
directory, optional `--input` JSON and `--font-family`. Input fields are `title`,
`section`, `footer`, `notes`, `transition`, and two `panels` with `label/items`.
Rows contain `text` and an optional icon name from `network`, `search`, `clock`,
`bot`, `grid`, `target`, `refresh`. These map to local Lucide assets. This is
deterministic template execution, not a hidden AI image or layout generator.

`tools/briefing-demo.mjs [new-output-directory] [--font-family installed-font]`
builds a seven-page synthetic briefing (agenda, section divider, icon cards,
icon rows, role shifts, step cards, checklist cards) with icons by name.
It writes PPTX, page PNGs and `proof.json`, and verifies preflight, native
reopen and update/Undo. Use it as a geometry reference, not as factual content.

Suggested request after installing compatible core/MCP and this skill:

```text
Use the technical briefing visual contract in
aislide-authoring/references/technical-panels.md.
Use keyword headings, consistent chrome, left-aligned body text and meaningful
Lucide icons. Choose per page: contrast/panels for paired explanations,
list-horizontal/icon-cards for 2-6 concepts, list/icon-rows for stacked
statements, before-after/shift for from-to changes, flow/cards for ordered
steps, list/agenda for agendas, graphs for architecture and tables only for
grid data. Preserve the supplied evidence and notes. Produce and review
representative pages before applying the accepted style to the remaining
pages, then review every page image. Do not overwrite the source PPTX.
```