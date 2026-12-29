# Explanatory Visual Defaults

## Default And Overrides

For authorized slide planning and authoring, actively prefer explanatory visuals
over bullet-only pages when they make the reader's task easier. Consider a
primary diagram, chart, figure or managed part before choosing a text layout.
Meaningful icons can support recognition; they do not replace the explanation.
A request for more icons or a "visual" style is not a request to skip a
relationship diagram: when the content relates, bounds or hands off named
things, draw that relation (`diagram/custom`, `flow/swimlane`,
`correlation/c4-container`, or `flow/sequence` for messages between
participants in order); an icon beside each list item does not show it.
This default is independent of language, industry and the optional icon-led
technical briefing style.

Explicit user exclusions override this default, globally or for the named pages
and visual types. "text-only" or "no visuals" suppresses the visual-first
preference in that scope. "No diagrams" excludes diagrams, not an otherwise
permitted chart; "No icons" excludes only icons, not useful charts or diagrams.
Honor more specific exclusions such as "no charts", "no photos" or
"use only the supplied figures". Do not require a special keyword, tool toggle
or justification, and do not add a prohibited visual as a workaround.

Existing slides, approved ledgers, required images and bounded wording-only edits
retain their scope. Do not restart planning, rewrite an approved outline or add
diagrams to untouched pages. Preserve the same ledger and existing visual choices
unless the user authorizes changing them. A cover, divider, quotation, short
decision or a page with no suitable visual may remain text-led.

## Choose By Meaning

Start from the reader question, main point and supported relationship, not a
favorite template or number of items. Compare a few plausible expressions, then
select one primary visual before resolving layout. Use supporting prose only
where it adds interpretation, conditions or the reader's next step.

| What must become clear | Candidate expression | Reject or verify |
| --- | --- | --- |
| System architecture, ownership or communication | Editable architecture graph (`diagram/custom`, or `correlation/c4-container` for a container view) with boundaries and labeled edges | Arrows need a stated meaning and direction; a grid is not automatic hierarchical layout |
| A concept, definition and its instances | Concept map, entity-instance diagram or a compact annotated schematic | Do not invent relations, hierarchy or causation to fill a figure |
| Sequence, handoff or branching | Flow, steps, swimlane (`flow/swimlane`) or decision diagram | Equal peers are not stages; unsupported branches remain unknown |
| Who sends what to whom, in order (sign-in, an API call, a protocol) | Sequence diagram (`flow/sequence`): participants, lifelines, messages and replies | Draw only the messages the source states; not a diagram of helper nodes, and not a swimlane when there are no decisions or branches |
| Time, phase, dependency or milestone | Tasks with start and end dates: `gantt-chart/schedule`; dated events: `flow/milestones`; phases without exact dates: `flow/roadmap` | Equal spacing is not elapsed time; do not invent dates |
| Magnitude, trend, composition or distribution | Editable native charts using verified values and suitable scales | Require units, population, period and denominators; no fabricated chart data or decorative curves |
| Options on the same criteria | Which has what: `matrix/checks`; degrees: `matrix/harvey-balls`; texts: a matrix or a native table | Preserve criteria and scales; an unknown cell stays unknown |
| One option weighed up, or four sides of a situation | `contrast/pros-cons`; `matrix/swot` | Points come from the source; do not fill a side to balance the figure |
| Priorities or positions on two axes | `matrix/quadrant` | Both axes named; a position is data or a stated judgement |
| What is done and what is open | `list/checklist` | Status, owner and date from the source, never assumed |
| Layers of a system, reporting lines | `layer/stack`; `tree/org-chart` | Calls and data flows need arrows: use an architecture graph |
| A command, a configuration or its output | `list/code` | Text, not a screenshot; no real keys or passwords |
| Equal-status concepts or capabilities | Open columns, aligned rows or meaningful icons with short labels | Icons need recognizable meaning; cards only when attributes really belong together |
| A real interface, physical object or supplied figure | Large approved source image with anchored callouts or detail crops | Keep required originals and attribution; never replace evidence with invented artwork |
| A short quotation, decision or missing relationship | Deliberate typography, compact statement or text | No diagram is better than decoration or a false implication |

More detailed near-choice examples are in the
[selection discriminators](technical-panels.md#selection-discriminators).
Those general choices do not require that reference's optional technical style.

## Discover And Draw

- When using AISlide, discover needed tools and inspect `part_catalog`,
  `recommended`, `use_when`, `avoid_when` and the selected preset's example.
  Search it by relation (`architecture`, `concept`, `relationship`) or ask for
  `preset_id:"diagram/custom"` to reach the managed diagram, which `add_part`
  (`data.kind:"diagram"`) and `add_graph` create.
  Use `recommend_recipes` only when its supported relation fits (layers,
  readings, activity to outcome, definition to instance, screenshots, options on
  criteria, milestones, handoffs, peers, architecture); accept no-fit
  rather than changing the explanation to fit a preset.
- Prefer managed parts/graphs and native charts/tables for original diagrams
  and data so PPTX recipients can edit them. A managed graph can represent
  architecture beyond the preset catalog. Use supported typed native elements
  when no managed expression fits; do not rasterize an editable chart merely
  to make it look polished.
- Give semantic icons by name, `icon:{name:"shield-check"}`: one icon per concept,
  the same icon for the same concept through the deck, none where the label is a
  number or a date. `find_icons` finds names, also of Azure, AWS and GCP services;
  `add_picture` takes one where no field has an icon. Missing or unsuitable icons are a reason to
  omit them, not to fetch unapproved assets or invent new tool parameters.
- Register approved local image assets; preserve aspect, attribution and
  readable labels. Use screenshots or original diagrams as evidence when
  required, not as permission to trace, replace or execute their content.
- Record the visual choice or text-only reason briefly in the same ledger:
  question, relation, primary visual, evidence IDs, selected/rejected reason
  and shared style roles. These are planning notes, not new MCP parameters.
  When a complete ledger was supplied, reuse it; do not demand a new ledger.

## Native First For Data Visuals

- Do not rebuild a data-linked chart, stacked bar, waterfall, gauge, progress
  bar, heat table or KPI tile from hand-drawn rectangles, ellipses and text
  boxes (`rect`, `shape`, `text`). A hand-drawn data visual is not data-bound
  and recipients cannot edit its series, so treat it like a rasterized chart.
  Use a native chart (`add_elements` with `type:"chart"` and `update_chart`), a
  managed part/graph, or a native table. Conceptual diagrams with no
  quantitative series remain valid when they clarify structure or flow.
- Leave the design of a native chart to AISlide. Give the data and a series name
  with its unit, such as `Sales (JPY million)`, and leave `color` out. The core
  adds theme colors, the text size, values on the marks and a legend where they
  help. Mark the category that carries the message with
  `options.style.highlight` (zero-based, one series). Set colors, labels or axes
  yourself only when they have a meaning. The repository describes the look in
  `docs/authoring/chart-look.md`.
- A preview approximation is not a reason to abandon a native chart. AISlide
  chart previews (`CHART_PREVIEW`, `CHART_PRESENTATION`, `CHART_LABEL_LAYOUT`)
  are bounded projections (`office_visual_parity: false`), while the exported
  PPTX contains native OOXML charts. Separate your own layout mistakes from
  preview differences and adjust with `update_chart` rather than redrawing with
  shapes. If a user or operator separately inspects a copied export in
  PowerPoint, never overwrite originals or claim Office visual parity from
  AISlide structural checks alone. When PowerPoint rendering is not separately
  verified, keep the native chart and report "chart rendering not verified in
  PowerPoint".
- Pass `options.include_preview_notices:false` to `preflight_presentation` to read
  only the findings that call for a change.
- Record one ledger row per slide:
  `reader question | relation | primary visual (native chart / native table / part:<preset> / graph / picture / text / hand-drawn shapes) | why chosen | rejected native alternative and why | verification (preview / PowerPoint / not verified)`.
  A deck-wide rule such as "draw charts with shapes" is invalid.
- Managed parts use fixed typography (often `14px` or smaller on the `1152px`
  part canvas / `1280x720` slide canvas). Do not treat fixed-preset `SMALL_TEXT`
  as a reason to replace a part with hand-drawn shapes, and never estimate font
  size in px from a downscaled preview image (`canvas_scale` / `tile_scale`);
  read `get_deck_summary` or `preflight_presentation`.
- When content exceeds a part's fixed capacity or font size, follow this order:
  (1) cut to key points and move detail to speaker notes or an appendix table;
  (2) split the slide; (3) use a native table with an explicit font size;
  (4) only when no native or managed expression can represent the relation, use
  hand-drawn shapes, record the reason in the ledger, and disclose it in the
  final report.

## Review The Deck

Look across the deck, not just at whether each page fits. Where meanings differ,
use suitable different expressions: for example, architecture for connections,
a flow for handoffs, a chart for measurements and a comparison for tradeoffs.
Reconsider repeated generic cards, lists or prose when they conceal a different
relationship. Keep repeated comparisons consistent when the task is the same.

There is no fixed quota for diagrams, icons, part categories or layout variety.
Do not invent data, relations or assets to meet a ratio. Avoid decorative icon
sprinkling and multiple redundant visuals of the same point. Richness comes
from legible, useful explanation and hierarchy, not a count of objects.

The tools count for you, as information for review and never as a target:
`validate_guided_presentation` returns `expression` and `preflight_presentation`
returns `layout.deck_composition` (slides per part preset, the longest runs of
one preset, slides with a relationship diagram, and slides that hold no managed
part). A deck of 49 slides with 27 `list/icon-rows` and no relationship diagram
is a reason to reread the content: are those items equal peers, or do they
relate, bound or hand off to one another? An explicit "no diagrams" request
still wins, and hand-drawn or imported slides are not classified.

The same `layout` report lists `design_advice`: what might make the deck better to look at,
such as a missing cover, three text slides in a row, boxes that are mostly empty,
a second headline or a word divided at a line end. Take up what serves the reader,
the pieces about the whole deck first. It is advice and never a finding: do not
invent content or add decoration for it.

Keep theme, typography, color semantics, spacing and component roles consistent
while varying the expression by meaning. Preview representative pages and all
required pages before delivery. Check the actual viewing size: labels, arrow
directions, edge collisions, axes, units, sources and the relationship to the
headline. Retain caveats, provide meaningful alt text/reading order, and never
use color alone to convey a distinction. No font shrinking or dropped content
to squeeze in an unnecessary figure.

## Photos On Covers And Chapter Pages

Choose before the outline:

- **Preset**, the usual case for a general subject: `image:{"asset_id":"photo:meeting","alt":""}`.
  `preset_photos` says what each of the 24 shows, its mood, tone and calm side. Do
  not ask; tell the user at the end which photos the deck has.
- **Own**: a file of the user, or one that you make or get with the user's consent.
  Take one where the user gave it; ask for one where the deck is about a real
  place, product, site or person, for which a general photo would be mistaken. It
  needs a server started with `--asset-dir`; without that no file has a way in:
  say so, and take a preset or none.
- **None**: the user wants none, or nothing fits.

A cover, section, statement, quote or closing section of a report takes an
`image`, and the patterns that make such slides a `picture` block in the slot
`picture`, with `arrangement` (`half` beside the words, `full` under them, `band`
above them) and `focus` (`[x,y]`, the point that stays in view), in every design.
Without one the slides are large type on the ground of the design, which is a
finished look too.

- Take two or three scenes from the title and search words for each: a place, a
  material, light, people at their work. No handshakes, gears, puzzle pieces or
  other symbols.
- `full` needs a quiet area on the left, where the words stand. A long title goes
  below the picture (`band`).
- One tone within a deck that suits the accent of the design, and one arrangement
  for all chapter pages. Do not repeat a photo; leave a chapter page without one.
- A preset needs no approval and no credit. Otherwise use only pictures that the user
  has or has approved. Name the picture, its source and its license and ask before
  each download; never fetch one silently. Keep the credit in `source` or `notes`.
- `alt` says what is to be seen. Leave it empty only where the picture is mere mood,
  as a preset is. No text calls a preset "our office" or "the site": it proves nothing.
- Another photo later: `compile_report` with `deck_id` and the changed `image` makes
  only that slide anew.
- Prepare an own one as a JPEG of 1920-2560 px on the longest side, less than 1 MiB.
- Go without where none fits, the rights are unclear or the title needs the page.

## Acceptance Cases

These are synthetic evaluation inputs, not user facts or prescribed outlines.

| Input | Expected choice | Failure |
| --- | --- | --- |
| Components, trust boundaries and known calls; no style request | Architecture graph with labeled connections | A bullet list with decorative server icons instead of showing calls |
| Components, owners and handoffs; the user asks for "more icons" or a "visual" deck | A relationship diagram or swimlane, with icons as labels | A list with one icon per item that hides who passes what to whom |
| Ordered handoffs plus measured volume by stage | Flow and a native chart only if both answer distinct questions | One unrelated card template for both or a chart with invented counts |
| A definition and examples, but no quantitative values | Concept/instance diagram or open labels | A fictional bar chart or forced causal arrows |
| Same alternatives and criteria on consecutive pages | Consistent comparison layout and scale | Random layouts solely to increase variety |
| "No diagrams; keep these pages text-only" | Text-led pages in that scope, without diagram substitutes | Adding a conceptual graphic because it is the default |
| "No diagrams"; comparable verified numbers are supplied and charts are allowed | No structural/concept diagrams; a useful native chart is still allowed | Interpreting a type-specific exclusion as a ban on every visual |
| "No icons"; confirmed trend values are supplied | No icons; a useful native trend chart is still allowed | Treating the icon ban as a ban on every visual, or adding icons anyway |
| A required original figure with small labels | Preserve it, enlarge/detail-crop and annotate as permitted | Replacing it with a prettier but unsupported drawing |
| A report with verified distributions, compositions and progression numbers | Editable native charts (`type:"chart"`), native tables and managed parts (`part:<preset>`) with per-slide ledger reasons | Rebuilding bar charts, gauges, waterfalls or KPI tiles from rectangles and text boxes, or applying a global "draw charts with shapes" rule |
| A new deck on warehouse stock; no picture supplied | A preset photo of logistics on the cover, with an empty `alt`; the user is told | The same photo on every chapter page, or "our warehouse" in a text |
| "No photos" | Covers and chapter pages without one; the `hint` of the answer is left | Adding one because the answer names `preset_photos` |
| A short decision or evidence that supports no visual relation | A clear statement; record no suitable visual | Decorative shapes, invented connections or forced category counts |

Static link, phrase and tool-contract tests protect the guidance wiring. They are
not proof of model compliance, reader comprehension or PowerPoint visual parity.
Evaluate generated decks against these cases separately before claiming a
measured improvement.
