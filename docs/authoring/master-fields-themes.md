# Master Fields And Themes

## Supported Contract

`Master.theme` is optional. Without it, the master uses `Design.theme`. Each
slide resolves its theme through its layout's master. Default-theme application
preserves explicit master overrides and does not rebind their slide content.
Studio, static rendering, text measurement, authored PPTX generation and native
theme edits resolve the effective owner theme. Fonts remain local; this feature
does not download, install or grant embedding rights for fonts.

Native XML remains authoritative. Theme edits change only requested modeled
attributes, retaining unknown color transforms, effects and script-font entries.
When another part references a theme, editing one owner clones the original
theme and its relationships before updating that owner's relationship. No-op
native export and Undo preserve the original package bytes. Native import uses
the first master's theme as the default and stores distinct themes as overrides;
equal themes do not require additional serialized fields.

## Fields

`set_design_field` creates or updates a `slide_number`, `date` or `footer`
placeholder for one master, optionally limited to one owned layout. The core
creates matching native master/layout/slide placeholders. Slide numbers use
`a:fld type="slidenum"`; dates use `a:fld type="datetime1"`. Footer content is
ordinary placeholder text, not an invented field type. New instances have
deterministic UUIDs; subsequent cache edits retain field identities.

The caller supplies a valid `YYYY-MM-DD` reference date. `datetime1` retains the
existing numeric month/day/year convention. `datetime2..7` use the reserved
long-date, day-month-year, month-day-year, day-short-month-year, month-year and
short-month-year forms. `datetime8..13` require explicit `HH:mm:ss`; no current
time is inferred. Only `en-US` is evaluated. Other locales, omitted times and
unknown kinds retain caches and produce warnings. The mapping follows the
[DrawingML field definitions](https://learn.microsoft.com/en-us/dotnet/api/documentformat.openxml.drawing.field).
`refresh_fields` updates supported slide and rich notes caches in one undoable
transaction while leaving shared template caches unchanged.
Canvas and static rendering calculate slide numbers from the current page order
without mutating the deck. Dates remain the explicitly supplied/refreshed cache.

The design presets have a footer and a slide number on their master and on every
layout except cover and section, so that PowerPoint's Header & Footer dialog
finds them. They start switched off: a slide has only what `compose_slide` puts
there. `set_design_field` switches the number or a footer text on for all slides
of these layouts, and the next preset keeps that setting. A slide whose footer
says something of its own keeps it, and an empty footer text removes the shared
one again without leaving an empty text box.

A field that is new on its master or layout has the height, the text size and the
color of the footer or the number at the foot of the page there (a line of text that
begins at 85 % of the height or lower and is at most a tenth of it high), and stands
in their row if that has room. The footer of a design preset leaves none, so a date
stands right above it. On a layout without that row, such as a cover, the date stands
at the foot in line with the last text. The next design preset puts it at the place
that it has in that design, and `resize_canvas` at the one that it has on the new page
beside the footer of a preset, unless somebody has moved it. On a master with none of the
three at the foot, such as that of a new deck, the field stands at the foot of the
page with text of 16 px, and larger on a page larger than 1280x720. A design preset
cannot move it there once PowerPoint has saved the deck: the field then keeps the place
and the look that it had, and a warning names it (`PRESET_TEXT_KEPT`).

The words of these fields do not lie on something else of a slide, such as a chart that
fills a large page, where there is another place for them. The footer and the number of
that slide stand right below it then, both in one row, if the page has room there, and
a footer begins behind the words of a source line in its row. A date goes into that
row, or to the right end of a line that stands there, if it leaves the room. What finds
no such place stays where it was. The next design preset and a page of another size
look for these places again. `assign_layout` puts the fields at the places of the layout.

The date, the footer and the number of the deck stay on the slides that
`update_report` makes anew from a changed report. A slide that has nothing else
is still an empty one for `compose_slide` and the recipes, and has them again once it is
filled, unless the content leaves them no room. One that is filled with a layout pattern
has them in any case, except for the footer and the number on a cover or a section
slide. Its source line takes the place of the footer of a design preset, and stands
beside a footer that was set up in another deck.

In a presentation from PowerPoint every layout has the three placeholders, and each
slide shows those that its author switched on. They stay as they are when another
part of the design changes. `set_design_field` switches one on for the slides of the
master or the layout that it names, and a new slide starts with those of its neighbor.
Some of these templates have a date with a field of the kind `datetimeFigureOut`,
which `set_design_field` refuses.
A date or a number that the author typed is no field: `set_design_field` names the
slide and the element, and gives the slide a field once the element is removed.

Design updates preserve existing rich slide text. Explicit footer/date default
changes propagate to matching still-linked content; independently changed content
is not restored from a template. Mixed or unknown dynamic-field bodies reject
replacement. Signed/protected design edits and field refresh fail closed.

Native field inheritance compares semantic styles while ignoring only the UUID
and cached text of supported field instances. Actual instance paragraphs and IDs
are retained, including raw paragraph attributes and field extensions. Layout
geometry changes propagate after reopening; local transforms and local modeled
formatting remain detached. This is not permission to replace unknown text styles.

## Rich Notes And Auxiliary Masters

`Slide.notes` remains the mandatory plain projection. Optional `notes_paragraphs`
contains typed `RichParagraph[]`; joined run texts must exactly equal `notes`.
`update_rich_notes` updates both atomically, supports 8,000 Unicode scalars,
256 paragraphs and 4,096 total runs, and preserves the ordinary 4,000-scalar text
limit. An empty list clears supported notes. Formatting-only changes save too.
Native recognition includes language-only runs, indentation and point-based
spacing, including rich formatting whose plain projection is empty. Repeated
edit/save/reopen retains namespace-correct end-paragraph properties.
Native edits target one body placeholder by its native identity. Unchanged
paragraphs, other notes shapes, relationships, notesStyle and unknown parts are
retained. Only verified cache changes modify existing fields. Changed unmodeled
paragraphs, hyperlinks, multiple bodies and shared notes parts fail closed.

`Deck.auxiliary_design` is separate from slide masters/layouts:
`{width,height,notes_master?,handout_master?}`. Each master is
`{name,background,theme,elements}`. Dimensions describe the notes-page coordinate
space; native EMU dimensions remain authoritative and are not rounded on save.
New masters use actual notesMaster/handoutMaster parts, theme relationships,
presentation lists and content types. Native name, supported text/geometry,
background and theme edits retain unrelated XML, including notesStyle and
extensions. Shared themes are copied before changing one owner.

Studio's design tree exposes **Notes master** and **Handout master** with the
existing text, geometry, theme, placeholder and field controls. **Preview page**
projects page numbers without changing a shared cache. The Notes tab exposes a
notes-page preview and Review provides run emphasis, font size, paragraph lists
and alignment. Notes preview is approximate; handout print imposition is not
implemented. Native auxiliary master removal and notes-page resizing are rejected.
Omitting new optional fields from older clients preserves native content rather
than deleting masters or flattening unchanged notes.

## Interfaces

- Core: `set_master_theme`, `set_design_field`, `design_capabilities` (MCP `authoring_capabilities` with `topic:"fields"`).
- Core/MCP: `update_rich_notes` with `document`/`expected_revision`/`slide_id`/
    `paragraphs`, and `update_auxiliary_design` with `document`/`expected_revision`/
    `design`. MCP substitutes `deck_id` for the document.
- SDK: `session.setMasterTheme(masterId, themeOrNull, options)`,
  `session.setDesignField(field, options)`, `client.designCapabilities()`.
- SDK: `session.updateRichNotes(slideId, paragraphs, options)`,
  `session.updateAuxiliaryDesign(design, options)`, and
  `session.refreshFields(date, {referenceTime?,locale?,expectedRevision?,signal?})`.
  `session.fieldWarnings` describes the last successful refresh. Core and MCP
  refresh responses also include `warnings`.
- MCP: the same snake-case tools; mutations require `expected_revision`.
- Studio: **Edit masters and layouts**, then **Master theme** or **Dynamic fields**.
- Review: **Dynamic fields** has selected-text, current-master and current-layout scopes.

The typed field input is `{ master_id, layout_id?, kind, reference_date, text? }`.
Passing `null` to `setMasterTheme` restores default inheritance. Mutation helpers
reuse the existing revision, cancellation, native preservation and Undo checks.

Other fonts can leave texts without room. What `compose_slide` has set gets smaller,
and what somebody has put there keeps its size
([details](../api.md#cover-section-statement-and-closing-slides)). `renderWarnings` of
the session, and of the answer of the MCP tool, names both, and Studio says on which
slide it is. The core returns `{deck,warnings}` where a request has
`include_warnings:true`.

## Limits And Verification

Table fields, automatic locale inference, every date language/calendar,
handout pagination, arbitrary native paragraph replacement and universal template
import are not implemented. This does not
claim all PowerPoint field types, automatic Office recalculation or Office visual
parity. The first native slide master's effective theme becomes the imported
default, so an independent unused authored default is not retained.

Focused regressions live in `tests/native_design.rs`, `tests/review_features.rs`,
`tools/client.test.mjs`, `tools/mcp.test.mjs` and `tests/e2e/design.spec.ts`.
They cover native create/edit/reopen, distinct fonts, owner isolation, shared-theme
copy-on-write, unknown XML retention, unique field instances, explicit dates,
page-order projection, stale revisions, cancellation, Undo and desktop/mobile UI.
On 2026-09-19, the combined comments/single-file regression run passed 69 tests
after the repeated-body-save and rich-notes recognition repairs. This is a scoped
run, not the final workspace count. Office field/notes parity remains
unverified.

The existing POTX/THMX factory tests remain the bounded template baseline.
On 2026-09-18, cached external representatives `WithMaster.pptx` and
`templatePPTWithOnlyOneText.pptx` did not match the pinned corpus hashes; the
latter had a CFB signature. They were not used, overwritten, decrypted or
redownloaded. External representative-template qualification remains pending;
synthetic native tests do not establish arbitrary-template compatibility. Master
`p:clrMap` and layout/slide/notes `p:clrMapOvr` (`a:overrideClrMapping` and `a:masterClrMapping`, verified on PowerPoint 16.0 in #32) resolve
the 12 color-map keys across native projection and edits, warning on unmodeled
extensions or remapped artwork and failing closed when writing scheme-colored
(`@slot`) backgrounds, elements, charts or rich notes under an unresolvable
color map (see [API](../api.md)).