# Shared API Contracts

Every operation is strict JSON with a discriminator `op`. Unknown JSON request properties fail validation; this is distinct from preserving unknown native XML or unevaluated dynamic-field kinds. The CLI reads one request from stdin and prints one response; errors use stderr and a nonzero exit code. Tauri and the development adapter share the same dispatch in `aislide-core`.

`compile_report` / core `compile` turn a list of sections into a whole deck; [a deck from an outline](authoring/report-sections.md) describes the fourteen layouts and their fields. The number and the length of texts are checked before layout: a process has 2-6 `items`, or 2-4 `body` entries of at most 80 Unicode scalars, compared with 240 for other body layouts. Text-limit diagnostics include paths such as `report.sections[1].body[0]`, actual count and limit, without echoing content. MCP rejects such a report before calling core. Correct the named field, not every slide; successful rendering is unchanged.

## Capacity Profiles

Requests default to fixed `large`: 256 slides, 8192 total elements, 32 MiB complete UTF-8 document including immutable origin, 96 MiB JSON request/response, and 16 MiB raw archive. `capacity_profile: "standard"` retains 128 slides / 8 MiB document / 16 MiB wire / 8 MiB archive; `legacy` retains 32 slides / 2048 elements / 2 MiB document / 4 MiB wire. All limits apply together. Profiles are request-local, including intermediate transactions and responses, not a Deck field or global mutable context. SDK creation/open options accept `capacityProfile`; sessions retain it, and `setCapacityProfile()` validates current document and both history chains before committing a change. Unknown/null/custom/unlimited profiles reject. Capacity profiles do not themselves expand model/guided input grammar; guided authoring has a separate explicit `authoring.slide_limit` opt-in described below. Independent image/source/static-output limits remain unchanged.

MCP defaults to the lightweight `compact` tool profile: JSON appears once in `content[0].text`, without a duplicate `structuredContent`. `--tool-profile full` retains legacy duplication for results up to 64 KiB. Callers should read `content[0].text`, which both profiles carry, and not depend on `structuredContent`. Both profiles retain the fully serialized response budget; tool profiles are independent of document capacity profiles.

## Request Timing

Any request object accepts `timing: true` beside `op`. The answer, when it is a JSON object, then carries one more member, `timing`, which tells where the time of that request went:

```json
{"timing":{"unit":"ms","total":412.6,"phases":{"read":3.1,"parse":21.4,"verify":96.0,"edit":18.2,"seal":101.7,"origin":88.3,"save":52.9,"check":14.0,"serialise":9.8,"other":7.2},"counts":{"read":1,"parse":2,"verify":1,"edit":2,"seal":1,"origin":3,"save":2,"check":1,"serialise":1}}}
```

`total` and every phase are milliseconds, rounded to a microsecond. `phases` lists only the phases that the request entered, and `counts` how often each was entered. The phases do not overlap: a phase that runs inside another one stops the clock of the outer phase, so the phases and `other` add up to `total`.

| Phase | What it covers |
| --- | --- |
| `read` | Reading the request from standard input (CLI only). |
| `parse` | Reading the JSON (CLI), checking the request against its budgets and reading it into its typed form. |
| `verify` | Verifying the document that the request carries, without `origin` and `save`. |
| `edit` | Applying the edit to the verified document. |
| `seal` | Sealing a document that the request produced, without `origin` and `save`. |
| `origin` | Decoding, digesting, opening and reading the presentation that a document was opened from. |
| `save` | Writing a deck as a presentation: into its original package or as a generated one, with its metadata. |
| `fonts` | Reading the installed fonts and preparing a font system. |
| `build` | Building the slides of a guided presentation. |
| `layout` | Walking a deck to measure its text and report layout issues. |
| `measure` | Shaping text to measure it; the count is the number of texts measured. |
| `weight` | Looking up the weight of a font face. |
| `scene` | Building the drawing of a page. |
| `raster` | Parsing the drawing of a page and rasterising it. |
| `encode` | Encoding pages as PNG, JPEG or PDF, and fitting or joining preview images. |
| `check` | Checking the answer against its budgets. |
| `serialise` | Writing the answer as JSON (CLI only), measured by a pass that writes nowhere. |
| `other` | The rest of `total`. |

The time starts when the CLI begins to read its request and ends before it writes the answer, so starting the process and writing to the pipe are not in it. A caller of `execute_request` in the library gets the phases of the core without `read` and `serialise`. `timing` is added after the answer was checked against its budget, and is a few hundred bytes.

Pages of a preview or a static export are drawn several at the same time (see static export below). The time that passed while they were drawn is then divided between `raster` and `encode` in the proportion in which the drawing threads spent theirs, so the phases still add up to `total`; they are not processor time. For a PDF that time is all in `encode`.

A request without `timing`, or with `timing: false`, is not measured, and its answer has no `timing` member: it is byte for byte the answer that the request had before this option existed. Any other value of `timing` is refused. A request that fails answers with its error alone. The asynchronous entry that Studio uses (`execute_request_async`) does not take the member. The MCP server and the SDK do not send it.

## Single-file PPTX

`open_presentation` takes `{id, base64}` for one nonencrypted standard Open XML PPTX and returns `{document, warnings, format:"open_xml_pptx"}`. It reads current native slide, master, layout, theme, table, chart and picture XML. Nothing outside the file is a source of content. The returned immutable origin identifies the original package for copy-through edits, not a second file the caller must retain. It says `native:true`. A document whose origin does not say so was made by an earlier version with another reader of PPTX files, and is refused with `ORIGIN_FROM_EARLIER_VERSION`; open its `.pptx` with `open_presentation` instead.

`export_presentation` takes `{document}` and returns `{base64, filename, layout, warnings?}`. Supported edits patch existing XML and preserve other parts. What an edit takes out leaves the file: the old numbers and workbook of a chart, a replaced or deleted picture, the comments and charts of a deleted slide. A part that another slide still uses stays, and so does one that the opened file already did not use; `inspect_document` (MCP `preflight_presentation` with `checks:["personal_data"]`) reports the latter as `unused_media`. What the file says about the slides beside them follows an edit too: the [picture, the titles and the authors](authoring/review-phase6.md#what-the-file-says-beside-its-slides). The [report](#reports-in-the-file), sources, source bindings, part specifications and stable-ID hints are stored as bounded structured Custom XML; no cached deck is embedded. Existing source staleness checks still apply. Save uses create-new semantics, not silent overwrite.

SDK: `client.openPresentation(id, base64)` returns a session and warnings; `session.exportPresentation()` returns the single-file export. MCP: `register_assets` takes the file, as a path or as bytes, and `open_presentation` opens it; `export_file` writes only one file to the operator-approved output directory.

This file is the only form in which a document is saved. To go on with a presentation later, save its PPTX and open it again: the document then has its [report](#reports-in-the-file), sources, part definitions and IDs, and `update_report` changes it. Where the answer to the save has `REPORT_NOT_IN_FILE`, the file does not have the report: keep the report input yourself. The opened document starts at revision 0 without Undo/Redo steps. A [session copy](#static-export-and-recovery) keeps unsaved work with its Undo/Redo steps.

### Inherited Text Styles

A text of an opened presentation takes each value from the first place that states it: the run, the paragraph, the list style of the shape, the placeholder of the layout, the placeholder of the master, the text styles of that master, and the default text style of the presentation. Each of the nine paragraph levels has its own values. Titles and centered titles take `p:titleStyle`; body, subtitle and content placeholders take `p:bodyStyle`; everything else, including text boxes and shapes, takes `p:otherStyle`. Previews, exports, measurements and checks use these values. The text element holds the style of the first level. Where the text states a value itself and all of it shows that value, the element holds that one. A paragraph or a run that shows another value than the element states it.

An edit writes what it changes. A value that the text still inherits stays out of the file, so the text keeps following its layout and master: `set_text_style` with `{bold:true}` writes `b="1"` and leaves the size where it is, and paragraphs of `set_rich_text` keep the inherited size, alignment and bullet where they state none. A link or a strike-through that only some words have is not in the model: `format.hyperlink` is the link that all words of the text have, and leads to a web page or a mail address. Any other one stays with its words wherever an edit moves them, and goes when an edit takes them away.

What else PowerPoint has given the words and the model does not have stays where it is, such as a shadow, letter spacing, or the mark on everything typed with a Japanese keyboard, when the words, the style, the page or the design change. That holds for decks of AISlide that somebody has gone on with in PowerPoint as well, and for the cells of tables. A text with an equation or another object among its words keeps its words and style: an edit of them is refused.

An edit of a layout or a master reaches the texts on it as in PowerPoint: what a text leaves open follows, and what it states itself stays. On another layout of the file (`assign_layout`) a text takes the place and the style of its new placeholder in the same way and keeps the formatting of its own. A text that finds no placeholder there keeps the look that it had and states it. Assigning the layout that the slide already has, and a design preset, replace the style of the text as a whole; what it states for single paragraphs and words stays.

The model has no picture bullets, bullets in a font or a size of their own, characters of a symbol font (such as the arrow that PowerPoint makes of `-->`), capitals, letter spacing from a tenth of a point on, strikethrough, text outlines or effects, distributed alignment and right-to-left paragraphs. Nor has it equations and other objects among the words, vertical text (`vert`), text that is turned in its shape (`rot`) or stays upright in a turned one (`upright`), text that stands in the middle of its shape as a block (`anchorCtr`), columns (`numCol`), text that does not wrap (`wrap="none"`) and is longer than its shape, and links of single words, to slides or to files. The space above the first and below the last paragraph of a text counts for nothing, and a text that asks for it (`spcFirstLastPara`) is one of these too. Such a text is drawn without them or with the nearest style, the file keeps them, and one `TEXT_STYLE_APPROXIMATED` warning names them for the whole deck: in `warnings` of `open_presentation`, in the previews and in `preflight_presentation`.

`format.autofit` marks a text that PowerPoint shrinks to fit its frame, with the scale that it has now: `{font_scale, line_reduction?}` in thousandths of a percent (`a:normAutofit`), `font_scale: 100000` while it shows in its own sizes. `font_size` and the sizes of the runs stay those that the text states. Previews, measurements, contrast and size checks multiply them with the scale. An edit that changes the words, the sizes, the font, the frame or the form of such a text on a slide, or the fonts of its theme, gives it the largest scale, in PowerPoint's steps of 7.5%, with which it fits its frame; other edits leave it. Three kinds of text keep the scale that they have: one with a field, such as a slide number; one on a layout or a master; and one that the file sets in columns, turned, vertically or without wrapping, because AISlide measures wrapped lines in one column. Without `autofit` a text keeps its sizes and overflows, which the checks report.

### Inherited Shape Styles, Placeholders and Page

A shape from Insert > Shapes in PowerPoint states no fill, line or text color of its own. It names entries of the theme (`p:style`), and `open_presentation` looks them up:

- The fill, the line and the effects come from the format scheme of the theme (`a:fmtScheme`), with the color of the reference for `phClr`. The font and the color of the text stand between the list style of the shape and the text styles of the master. What the shape states itself comes first, and a line that states only its width, its color or its dashes takes the rest from the style. Connectors and pictures are read the same way.
- A theme color without a change stays a reference (`@accent1`). With changes, such as `lumMod` and `lumOff`, it is the RGB that they give in their order. The file still names the theme color, so this RGB follows when that color changes, or when the slide or its layout gets another master, unless the same edit gives it another value. An `alpha` is the opacity of a fill, a gradient stop, a shadow or a glow.
- A text box or a rectangle with a visible fill or line is a `shape`, and without them a `text`. A rectangle with a fill and neither a text nor a line is a `rect`, and one that shows nothing at all is a `shape` with the fill `none`. A placeholder is always a `text`, so that it can follow its layout.
- A shape whose outline the model lacks gets the nearest one, such as a rounded rectangle for a plaque. Where none is near, as for a ring, a pie, a brace or a bent arrow, a shape without a text is a `polygon` with the path of its preset, and one with a text is that text alone. A line that is a shape in the file is a `connector`. A line of width 0 is drawn a quarter of a point wide.
- A background by reference (`p:bgRef`) is the entry of the theme that it names. A page has one color in the model: for a gradient the mean of its stops, for a pattern that of its two colors, and for a picture the color of the reference, or the first background color without one.
- The parent of a placeholder is the one of its layout with the same `idx`, or else the only one there of its type, and the parent of that one is the placeholder of its type on the master. Dates, footers, slide numbers and pictures in placeholders have their frames from there.
- A page with sides of 320-4096 px at 96 px per inch is read in this size: 10 x 5.625 inches are 960x540 px. Any other page is scaled into it. Slides and masters of a deck of another size can be imported once `resize_canvas` has given a copy of it the same page.
- A group that was resized (`a:ext` is not `a:chExt`) has the size of its frame as `view_width` and `view_height`. The frames of the objects in it are stretched with it, at every depth, and their texts, lines and insets have the size that the file states. Where an object would not lie in the group then, as one that is turned askew at its edge, and where a table is in it, the group keeps the size of the file within itself and is drawn scaled with everything in it. So does a managed part.
- An object of a group that the model cannot have, such as SmartArt, a picture that is only linked, or one that lies outside of its group, does not hide the rest of the group. One line in `warnings` names the group and what is missing in it. The rest can be edited, and the file keeps the missing object at its place in the group: it moves, stretches and goes with it. Such a group cannot be taken apart or copied, and no object can be moved into it or out of it, because the missing one would be lost or stand elsewhere. Duplicate its slide to have a second one. A managed part and a group with a table keep their size within themselves then: another frame draws them scaled, and an edit that resizes their content is refused. A group of which nothing can be shown is left out as a whole. When the objects of a slide or a group are put into another order, one that the model cannot have goes on standing on the same object as before, or on the next one below it when that one was moved or removed. When all of those below it were moved, it keeps its place in the order.
- An object that PowerPoint keeps in two forms (`mc:AlternateContent`), one for the versions of Office that know it and a picture for the others, is not read: a text with an equation of its own, ink, a chart of a newer kind, a 3-D model. A line in `warnings` names it, a preview reports it (`NATIVE_OBJECT_NOT_PREVIEWED`), and the file keeps both forms. The rest of the slide can be edited. A change of the page size leaves such an object as it is (`NATIVE_OBJECT_NOT_RESIZED`, see [Page Size](#page-size)).
- Of two placeholders with the same `idx` on one layout or master only the first is read, and none with an `idx` above 255. A line in `warnings` names what is left out.
- `showMasterSp="0"` hides on a slide the shapes of its layout and its master, and on a layout those of the master. In the model this is `hide_master_graphics`.

An edit writes only what it changes. A new fill, line color, line width or effect goes into the shape, whose `p:style` stays, and a new background replaces the reference. Where it writes several colors at once, as with the stops of a gradient or the words of a table cell, those that it leaves as they are go on naming the theme. Another color in a gradient, or another size of a shadow, leaves the rest of it as the file has it, such as whether it turns with the shape or is slanted. A gradient that gets another direction is written anew, and so is a shadow or a reflection of which more than one value is another than in the file. A copy of an element, or an element in a new place, gets the colors that it shows. On another layout a picture that has its place from a placeholder keeps that place; its texts follow as described [above](#inherited-text-styles). What is drawn only nearly can be replaced as a whole, but not in part: a pattern takes a new color or gradient, and refuses an opacity.

The file keeps what the model does not have. A warning of each kind names it once for the whole deck. The first three also come with previews and with `preflight_presentation`:

| Code | What is not as in the file |
| --- | --- |
| `TEXT_STYLE_APPROXIMATED` | The text styles named [above](#inherited-text-styles) |
| `SHAPE_STYLE_APPROXIMATED` | Pattern and picture fills (a picture is drawn in the color of its style, in the middle of the two colors that it is recolored with, or in the gray `757575`); gradients along a path or with more than 16 colors; gradient, transparent, compound and very wide lines; other dashes and arrowheads; effects and 3-D formats; borders of pictures and recolored pictures; fills and lines of placeholders; outlines that the model lacks, drawn with the nearest one, or not at all around a text, and adjustments that are formulas; text warps |
| `BACKGROUND_APPROXIMATED` | Gradients, pictures (as in shapes) and patterns behind a page, and colors that are not opaque, which are drawn as if they were, or that are known only nearly. Contrast is checked against the one color that is drawn |
| `PAGE_SIZE_APPROXIMATED` | A page that had to be scaled: texts and lines keep their size, so they look larger or smaller than they are |
| `THEME_COLORS_APPROXIMATED` | Colors of a theme that are known only nearly, one warning for each theme. What a theme changes of a color (`a:lumMod`, `a:shade`) counts; a color that is not opaque is drawn as if it were, and a change that AISlide does not know is left out. A color of the system (`a:sysClr`) with the last value that it had (`lastClr`) is shown exactly. Without it, the name has the color that Windows gives it by default, white for `window` and black for `windowText`, while PowerPoint takes that of the computer, which a contrast theme can change. The file keeps each color as it states it until that color of the theme is changed; the new one then takes the place of the name and of the changes, and is as opaque as the old one was. A shape, a text or a background with such a color of its own, or with one that a theme override of its slide or its layout gives it, is in the first three warnings |

These rules follow ECMA-376 and files that PowerPoint wrote. They have not been compared with what PowerPoint draws.

A document without `origin.reading` (2 or 3) has the first reading of its presentation, which knows less of it: 18 pt texts without bullets, white shapes and backgrounds, a page 1280 px wide, and no dates, footers and slide numbers. It verifies and exports, and only its edits reach the file. It is one that opened in that reading for its size, or one whose presentation is the same in both. A file that AISlide itself wrote can differ, for example with a numbered list, with bullets in a color of their own, or with words in a hexagon or a chevron.

`origin.reading: 3` says that a picture of the file has the proportions of its mask as well, for example how round its corners are. A document with `origin.reading: 2` whose file has such a picture was saved by an earlier version. It is refused, because its next export would give the picture other corners; open the PPTX file again.

With all of these rules a document can have twice the values that it had in an earlier version, and more objects. A large file for which the limits of the [capacity profile](#capacity-profiles) leave no room for that and for edits opens in the first reading, and a warning says so.

OLE containers, which include encrypted/protected Office files and legacy `.ppt`, receive an explicit format error before ZIP parsing. AISlide does not decrypt, remove labels or alter protection settings. The native reader currently supports Transitional PresentationML, not the separate ISO Strict namespace profile. Reopened designs support ID-based master/layout additions, removals and reassignment within the modeled subset and capacity limits. Unknown XML is preserved, and edits that would invalidate retained references or replace unsupported content are rejected. Supported slide structure commands are described below; complex text or chart changes outside the representable subset are rejected rather than flattened.

### Records of Other Versions

A presentation that AISlide saves has a record in its Custom XML (`customXml/aislide-provenanceN.xml`): the definitions of its parts, its sources and their bindings, its managed references, the [report](#reports-in-the-file) or the guided input that it was made from, and the [IDs of removed slides](#ids-of-removed-slides). The number at the end of its namespace is the version of the record, `urn:aislide:provenance:3` now. Versions 1 and 2 are earlier ones.

A record of another version is not read, whatever it has. The presentation opens like any other one, with the warning `PROVENANCE_FROM_OTHER_VERSION`:

- Texts, shapes, charts, tables, pictures, notes and comments are as they were and can be edited. The look of its charts stays too, because the file has it elsewhere.
- A diagram is a group of shapes. `update_part` and `update_graph` do not know it.
- The document has no sources, references and creation record. The page of references is a slide like the others.
- Slides, masters and layouts can have other IDs than in the version that saved it, as in a file of PowerPoint (`master-1`, `layout-1`). The design preset of the deck is then not known: `get_design` answers for a design of someone else, and `apply_design_preset` adds its master and layouts beside the ones of the slides.

An unchanged save gives the bytes of the file back. The first edit removes that record, and so do `export_clean_copy`, whatever its categories, and an import of the file as a template. It could otherwise go on holding texts and sources that the slides no longer show. An edit of the sources or references alone leaves the slides as they are: `export_presentation` then writes the new record in place of that one.

### Reports in the File

The PPTX of a presentation that was made from a [report](authoring/report-sections.md) has that report in its record, with its ids, whichever way it is saved: `{version:1,input}` in the field `report`. The version is one of its own, so that a later form of the report does not cost the rest of the record. Each answer that saves such a file says so once in `warnings`, with `REPORT_IN_FILE`, and `prepare_delivery` in the `limitations` of its manifest, which also has `privacy.pptx_includes_report`. The report is what the slides were made from: its texts, numbers, notes and pictures can be others than those that the slides show by now.

It has the sections whose slides are in the presentation, in the order of the slides. A file that is opened and saved without an edit stays as it is, also with the sections of slides that were deleted elsewhere: `REPORT_IN_FILE` names them, and the first edit or a clean copy takes them out. Its pictures are named by their hash where a slide shows them. No save fails because of it:

- Where the record would be larger than its 2 MiB, the largest pictures that no slide shows are in the report by name only. So it is where the report would leave no room to open the file again in the [capacity profile](#capacity-profiles) of the document. `REPORT_IN_FILE` says how many.
- Where that is not enough, or the record would have more XML than can be read again, or the report has a character that XML cannot hold, the file is saved without it, and the answer has `REPORT_NOT_IN_FILE`. It also has that when no slide has the ID of a section.

`open_presentation` puts it into `document.report`, and `update_report` changes it there as in the document that made the file ([changing the report later](authoring/report-sections.md#changing-the-report-later)). The file opens whatever is wrong with the report:

| Warning | What it means |
| --- | --- |
| `REPORT_SECTIONS_REMOVED` | Slides of the report are not in the file, for example because they were deleted in PowerPoint. The document has the report without their sections, whose IDs are used up, and the warning names them. The file has these sections until the first edit. Slides that were added or copied there are none of the report |
| `REPORT_PICTURES_MISSING` | The report names pictures that no slide of the file shows. The warning names the sections |
| `REPORT_NOT_READ` | The report has another version, is not valid, or the [capacity profile](#capacity-profiles) leaves no room for it and for edits. The document has none. An unchanged save gives the bytes of the file back, and the first edit takes the report out |

A template (a `.potx` of `export_template`, or of `export_file` over MCP) and a document made from one have no report and no IDs of removed slides. The rest of the record stays in a template: the sources, the definitions of the parts, the references and the guided input. To give a template away without them, make it from a [clean copy](authoring/review-phase6.md#inspection-candidates). [Clean copies](authoring/review-phase6.md#inspection-candidates) leave it out unless their categories say otherwise. A version of AISlide that does not know this field cannot open a file that has it.

### Presentations Edited in PowerPoint

The record names each slide, master and layout by the number that the presentation gives it (`p:sldId`, `p:sldMasterId` and `p:sldLayoutId` with their `id`). PowerPoint keeps these numbers when it saves, while it names the files in the package by the places of the slides. So slides that were moved there keep their IDs, those of their elements, their sources and references, and the definitions of their managed parts. Masters and layouts keep their IDs too.

PowerPoint writes the XML of shapes anew when it saves, also on slides that nobody touched. A managed part whose XML still says the same stays current, and `update_part` and `update_graph` change it as before. One that was changed there is `stale`: its definition stays in the document, both refuse it, and `edit_slides` copies its slide only after `detach_part` ([limits](#metadata-parts)).

A program can give the number of a deleted slide to another one. A slide with the number that the record names is still the same one in these cases; masters and layouts follow the same rule:

- The record and the file have a creation ID for it (`p14:creationId`, which PowerPoint writes), and the two are equal.
- Only one of them has a creation ID that no other slide has. At least one shape has the number and the name that the record has for it, or both have no shapes, and no other slide of the record fits better.
- Neither has such a creation ID, and at least one shape fits, or none fits another slide of the record.

Identical slides cannot be told apart by their shapes. Where one was deleted and a copy of the other one has its number, the copy counts as the deleted slide, unless creation IDs tell them apart.

Every other slide, such as one that was added or copied in PowerPoint, gets an ID by its place (`slide-3`), which is none that the record names, and the names of its shapes in the file as element IDs. So does a slide whose number is missing or stands twice in the file. The diagrams on a copy are groups of shapes: `update_part` and `update_graph` do not know them. AISlide gives a new slide, master or layout a number that the record does not name.

A slide that is in the record and not in the file counts as [removed](#ids-of-removed-slides). Its parts and its source bindings leave the document, and the sources stay. Where a page of the managed references is gone, `references` is absent. The numbers and notes that these references had on other slides, and their pages that are left, are ordinary content then: delete them before `set_references` puts new ones there. The warning `SLIDES_REMOVED_ELSEWHERE` names the parts, the slides with source bindings and the page. The creation record (`guided_record`) stays as it is, and the [report](#reports-in-the-file) follows the slides. An unchanged save gives the bytes of the file back, and the record of an edited one has only what the document has.

### Stored Part Metadata

Current native XML remains authoritative when opening a PPTX. Parsed saved part
records that no longer satisfy current creation rules are excluded from active
management, not regenerated or used to replace native figures. The returned
`PART_METADATA_UNMANAGED` warning identifies the record index, slide and element;
timeline label overages include `spec.data.tasks[N].label`, actual count and limit.
Valid records remain managed. New part creation/update still enforces the current
rules. In a record of this version malformed XML, unknown metadata structure, invalid
IDs/hashes and capacity violations are not ignored. No provenance-skip option bypasses these guards.

An unchanged save, or Undo back to the opened state, preserves the exact source
archive including quarantined metadata. A later edited export may omit incompatible
records from newly written provenance; the immutable origin and native figures stay
retained. A renamed Custom XML part is recognized by its namespace, not its filename.

Part images that a slide of the PPTX draws (screenshots, cover and column images,
icons, graph icons) are not stored a second time in the record: it keeps
`aislide-media:sha256:<hex>`, the SHA-256 of the embedded picture's bytes, in place
of the base64, and opening the presentation puts the base64 back. A picture counts as
drawn when the slide's XML embeds it (`r:embed`); a relationship or media part that a
replaced picture left behind does not. The slide parts of a guided creation record
(`ledger_notes` `summary` or `none`) are stored the same way. `document.parts`,
`document.guided_record`, session copies, `update_part` and `update_graph` see
the same image as before. When no picture on the slides matches a reference any more, for example
after another editor replaced or recompressed it, `PART_METADATA_UNMANAGED` names the
image path (such as `spec.data.image.base64`) and the record leaves management;
native geometry stays. For the creation record, the warning names
`guided_record.input.slides[N]`, and the record keeps that slide without its part.
The 1 MiB limit of the creation record counts an image as this reference, however
large it is and however many slides use it. An image of the record that no slide
draws any more, for example because its slide was deleted, stays in the record as
base64 while the record keeps to that limit; past it the largest ones are stored as
references, and opening the presentation reports them as above.
Opening puts the images back one definition at a time, and only within what the
selected capacity profile leaves of the complete document after the deck, the rest
of the metadata and the archive kept as origin. A definition past that budget leaves
management the same way, so the presentation opens instead of failing the profile's
document limit; an unchanged export in the same profile keeps the file as it was.
Earlier AISlide versions open these files but cannot draw a part again from a
referenced image.

The record stays capped at 2 MiB of XML. An export over the cap fails with its size,
the largest part definitions (slide, element, preset and bytes) and the size of the
other sections; `detach_part` on the largest parts, or a clean copy without the `definition`,
writes a smaller record or none. `export_clean_copy` leaves the metadata that its categories
remove, and stale part definitions together with the creation record's parts of
their slides, out of the record from the start, so a record too large to write does
not stop the clean copy that removes it. An unchanged export keeps a record whose
definitions opening left out, but a clean copy always writes the record again with
only what its document holds, even when it removes nothing else from the package.

### Native Edge Frames

Native import uses the same less-than-1px frame-overflow tolerance on all four
edges. It normalizes only the disposable editing/rendering projection, leaving
original XML untouched on no-op and unrelated edits. Warnings identify the native
owner, part path, element and each edge's overflow in pixels. New authored elements
retain strict canvas bounds; this is not a general permission for negative frames.

Larger overflow can be clipped for flat rectangles, stretched PNG/JPEG pictures and
straight lines within existing limits. Rectangles and pictures may be turned by
quarter turns. Picture clipping composes the original crop rather than shifting or
stretching pixels. These projections are locked until explicit unlock; unlocking can
materialize the clipped frame in a supported edit. An upright text box, placeholder or
rectangle with a text is cut as well. Its insets give up as much as its frame loses, so
that the text stays where it is. It is not locked, and its frame stays in the file until
an edit moves it. Any other element that stands out by at most 4px is set back or made
smaller by as much. An elbow connector that leaves the page, and anything else that
stands out further, is left out with a quantified warning, and the file keeps it.
This is bounded preview support, not Office visual parity.

The frame of a turned element stands upright and may reach over the edge of the page
while what the element covers lies on it, such as a date that is turned at the side.
One that is turned by 45 to 135 degrees, or by half a turn more, also lies on the page,
or in its group, where its frame with exchanged sides does, about the same center. In
the themes of Office groups end with this frame, and what an object covers there that is
turned by 100 degrees reaches a little farther.

### Label-Preserving Edits

For a standard unencrypted PPTX with a classification label, duplicating a slide
with no legacy or modern comments preserves the label part, type and relationship.
Empty modern comment lists do not require comment rewriting. Duplication that would
rewrite nonempty comments remains guarded and reports the relevant operation.
Signed, encrypted or edit-protected packages reject all native edits, including
notes changes, slide insertion/removal, duplication, metadata detach and provenance
updates. This intentionally extends the previous ordinary-edit guard, which only
checked conventional signature part paths. Errors identify the operation and the
detected part path, content type, relationship ID/type or namespaced XML element,
including protection outside conventional part paths. The shared save guard reports
`native editing` for ordinary edits (including comment changes); operation-specific
duplication, detach, provenance and comment-write guards name their own operation
when reached. A classification label can therefore report `modern comment editing`
at the stricter comment-write guard, whereas a signed package rejects earlier as
`native editing`.

Protection detection uses signature package paths, OPC signature content types
and relationships, exact `EncryptionInfo` / `EncryptedPackage` part names, XMLDSig
`Signature`, XMLEnc `EncryptedData` and PresentationML `modifyVerifier` elements.
Unrelated filenames containing `encryption` and vendor or unqualified elements
with these local names are not protection markers. UTF-8 and UTF-16LE/BE XML are
scanned without modifying the source bytes. Content-type declarations are indexed
once per scan; Override precedence, exact spelling for lookup and case-insensitive
duplicate-declaration rejection are unchanged. After bounded decoding, the
label-preserving native scan skips element DOM construction only when all three
protection element names are absent. A name's presence still requires the same
namespace-aware check; strict operations never use this absence shortcut.
The opt-in `native_note_edit_release_benchmark` test measures note-edit
transactions on already-edited native documents (30, 128 and 256 text slides,
plus 30 slides with images and charts). `transact` runs the native save guard
during verification and sealing. Fixture construction, explicit export, Undo
and CLI startup are outside the measured interval. Each case uses two warmups
and nine samples and records fixture, input, result and exported-PPTX hashes.
Set `AISLIDE_BENCH_OUTPUT` to a new JSON filename and `AISLIDE_BENCH_VARIANT` to
a descriptive label, then run
`node tools/cargo.mjs test --release -p aislide-core --test native_protection_scan_bench -- --ignored --exact native_note_edit_release_benchmark`.
For before/after comparisons, use identical compiler/profile/flags and reverse
variant order in a second batch. Shared-PC timings are not a latency guarantee.
Optional XML, including SVG and
Custom XML, that cannot be decoded or parsed within the XML size/node/depth
budgets, or contains a DTD, remains opaque for label-preserving native edits.
It does not block ordinary edits and its bytes are retained. The scanner never
expands entities, loads DTDs or raises its parsing budgets to inspect that content.
Namespaced element checks apply only to XML that can be fully parsed within
these budgets; opaque parts may contain uninspected markers. This is not
validation of every package part or certification that protection is absent.
Declared signature paths/content types/relationships still reject before
optional XML is skipped. OPC metadata and required native parts remain strictly
parsed within existing limits. Signature relationship checks inspect `Type`
without resolving unrelated internal targets, so percent-encoded attachment
names and opaque URI targets alone do not block ordinary edits. Referenced
resources actually read or edited retain their existing target validation;
external relationships are never fetched. Operations such as comment rewriting,
field refresh and clean-copy retain their stricter label and XML checks.
No-op export and supported existing label-preserving edits do not remove or downgrade
labels. AISlide does not decrypt data, change protection or assert classification rights.

## Static Export and Recovery

`export_static` accepts `{document, options}` and verifies the complete document before calling the shared `export_static::export_static` renderer. Stale source bindings reject. No file, original package, document revision or history is changed. Unknown request/options fields reject.

Options are `format: "png" | "jpeg" | "pdf"` (default PNG), `page_indices?: number[] | null` (zero-based output order; omitted/null means all), `scale` (0.01-16, default 1), `transparent` (default false), `jpeg_quality` (1-100, default 90), `jpeg_matte` (three RGB bytes, default white), `max_output_bytes` (1-33554432; lower-only), and `deny_warnings` (default false). Selections contain 1-32 unique existing pages, including pages beyond 32 in a larger deck. Output edges are capped at 8192 px; the core also bounds working/cumulative raster allocation. The core draws up to four pages at the same time, each on a thread of its own, when the machine has the processors and three raster buffers per page fit the 64 MiB that the raster allocation leaves for them (four pages at 1280 x 720, three at 1600 x 900; a preview that may shrink keeps 16 MiB of that for its drawings, which makes it two at 1600 x 900). The pages of a PDF are converted up to four at the same time, at most two of them with effects to rasterise. Pages that are drawn at the same time share the 32 MiB of decoded pictures that one page may have (four pages with a picture of 1920 x 1080 each, one with a picture of 3840 x 2160); on PNG and JPEG pages the layers of shadows, glows, soft edges and reflections count towards it, and a page that takes more than 32 MiB with both is drawn alone. Pages, warnings and errors come out as they do when pages are drawn one after another. Static bundles retain their separate legacy-sized envelope: usable binary output is less than 3 MiB even though the default general protocol is 96 MiB and core output may request 32 MiB. Oversized bundles fail without returning partial files; reduce scale or select fewer pages.

The result is `{files, warnings, office_parity_verified:false, pdf_rasterized:false, pdf_text_outlined, pdf_editable_text:false, pdf_tagged, pdf_searchable_text, pdf_selectable_text, pdf_semantic_overlay, pdf_ua_certified:false}`. The five format-dependent flags are true for PDF and false for images. Each file has `{filename, base64, byte_length, mime_type, page_indices, width, height}`. PNG/JPEG produce one image per page, named `report-page-NNN.png` or `.jpg` using the original one-based page number. PDF produces `report.pdf` with all selected pages in order. PDF paper size is the scene size at 96 dpi, independent of preview scale. Visible text remains outlined, not editable; an invisible positioned Unicode layer provides search/selection. This is not PDF/A, PDF/UA or WCAG certification. Pictures remain embedded rasters and Office visual parity is unverified. Render warnings include code, page index, element ID and message.

A picture that several pages show, such as the logo or the paper of a master, is in the PDF once. Colors are written as device RGB, as Office writes them, so that shapes and pictures have the same colors in every viewer. PDF semantics use the renderer's shaped clusters, baselines, widths and group/rotation transforms, including rich text and table cells. `Identity-H` fonts and `ToUnicode` maps encode Unicode, including Japanese; no installed or document font programs are embedded or redistributed. Existing document-font fsType validation and license-consent gating remain in force. Semantic working data has an additional cumulative 8 MiB bound. Missing glyphs/font fallback and clipped overflow retain renderer warnings and `deny_warnings` behavior. Fully clipped clusters are omitted; complex-script cluster selection and partially clipped glyphs require viewer review. Appearance is unchanged by the invisible layer, but it is not an editable-font PDF.

The PDF contains `StructTreeRoot`, `MarkInfo`, per-page `StructParents`, a `ParentTree` and marked content with MCIDs. Each selected page has a `Sect`, text has paragraph tags, and tables have correctly parented row/header/data-cell tags with merge spans. Explicit `slide.review.table_headers` controls semantics: unknown/none (including missing metadata) produce TD only; first_row produces TH with Scope Column, first_column with Scope Row, and both uses Scope Both at the corner. Visual first-row styling never implies semantic headers. Complex merged associations require manual review. `slide.review.reading_order` controls top-level logical order; absent metadata uses scene order. Groups use child order. Decorative/hidden content is excluded from semantic reading. Figure descriptions use review metadata or picture `alt`, with nonpainting tagged geometry proxies; original visual artwork is marked Artifact. Alt-text adequacy, document language, inherited-layer reading order and assistive-technology behavior are not certified.

The renderer supports represented basic forms of all 24 chart kinds, plus six SVD trendline types, forecasts, error bars, secondary axes, log/reverse scales and bounded custom ticks. Numeric formatting is limited and reports General fallback; unsupported combinations reject rather than disappear. Axis options also accept `label_position` (`next_to` default, `low`, `high`, `hidden`), written as native `c:tickLblPos`; use `category_axis.label_position:"low"` for tornado, butterfly and diverging Likert bars so category names stay at the plot edge instead of the zero line. Native export places a secondary value axis at the far side (`c:crosses="max"`) so Office does not stack it beside the primary axis. Charts that AISlide creates carry a designed look in `options.style`, and one renderer in the core draws them as the file describes them. A chart without a style is drawn and written as before. See [the look of new charts](authoring/chart-look.md). Eight default WordArt presets use shaped glyph outlines. See [shared chart/WordArt display contracts](authoring/chart-wordart-presentation.md). PNG/JPEG render modeled effect filters. PDF rasterizes effect-bearing top-level objects at 2x with `PDF_EFFECT_RASTERIZED`; other visual objects and outlines remain vector. Visible text inside such an affected object/group is rasterized with it; the semantic layer remains separate. `pdf_rasterized:false` is not a promise of an entirely raster-free PDF. No Office visual parity is implied.

SDK: `session.exportStatic(options?, requestOptions?)` is read-only, serialized with other session operations and rejects early/late cancellation. `client.verifyRecovery(document, requestOptions?)` calls core `verify_recovery` and returns a deeply frozen copy. `client.recoverPresentation(document, requestOptions?)` additionally creates a separate `DocumentSession` with empty Undo/Redo history. The core verifier calls `document::verify`, including shape, canonical hash, sources and native-origin checks; storage hashes are never a substitute. Hashes are unkeyed consistency checks, not authentication. Protected/unsupported origins are not decrypted, detached or bypassed.

MCP: `export_file({deck_id, filename, options?})` writes all kinds of files, and the ending of `filename` decides: `.pptx`, `.potx` and `.thmx`, or `.pdf`, `.png` and `.jpg` with the options above without `format`. A PPTX or a template answers `{path,bytes,sha256,warnings?,cleanup_errors?}`, the others the result above with `path` and `sha256` in the place of the bytes of each file. It publishes only beneath the operator-approved output directory using the existing exclusive-file publisher. Multiple images append `-page-NNN` to the requested basename; one file keeps the requested name. Every final name is checked before publication. Racing failures can leave a partial bundle: confirmed published paths are reported and public paths are never deleted. `recover_presentation({document_json,capacity_profile?})` opens a deck again from what `get_document` returned, up to 48 MiB UTF-8: a document with an empty history, or the versioned envelope of `get_document({deck_id,history:true})` with document, profile and both histories, subject to separate history bounds. An envelope keeps its profile unless `capacity_profile` names another, under which all of it is checked. It answers `{deck_id,revision,hash,slides,capacity_profile,can_undo,can_redo,history_boundary}` and does not access local recovery storage. An open deck keeps the limits it was opened with; SDK `session.setCapacityProfile()` changes them.

The envelope is `{format:"aislide.session",version:4,capacity_profile,document,past,future,history_boundary}`. Its version goes up when a document of the version before can no longer be read, and an envelope of another version is refused before anything else in it is read, by `recover_presentation`, `client.recoverSession()` and Restore in Studio:

- `SESSION_FROM_EARLIER_VERSION`: an earlier version of AISlide saved the copy. There is no conversion. Open the `.pptx` that was saved last, if there is one, or open the copy with the version that saved it. Versions 1 to 3 are earlier ones.
- `SESSION_FROM_LATER_VERSION`: a later version saved it.

Studio's Export PDF and images panel supports current/all pages, individual downloads and sequential Download all images. It uses the existing `downloadBytes`; native saves retain `createNew:true`. Prepare never opens a window or prints. Prepare print exports at most 32 opaque PNG pages at 96 dpi into an owned React portal under the same document body, using only local PNG blob images and explicit paper size. Print media CSS hides the application only while printing. There is no iframe; CSP `frame-src 'none'` is unchanged. Only a subsequent Open print dialog click calls the owning window's `window.print()`. The system dialog controls confirmation/cancellation; no printer selection, silent job, arbitrary file/shell IPC or Office automation is exposed to SDK/MCP. Direct print is raster, not the searchable PDF; use a PDF viewer for vector output. Changing options/unmounting revokes preview URLs. On 2026-09-19, native UI Automation verified the owned PID/command marker, localized Print/Cancel controls and beforeprint/afterprint, then selected Cancel only. No job was submitted; physical printing remains unverified. Evidence: `.artifacts/g35-directprint-20260919/native-print-proof.json`.

Studio recovery starts OFF, reads its remembered consent, and persists only after explicit consent to plaintext original/source/history storage. Committed states are debounced into at most five entries, 48 MiB each / 100 MiB total; each Undo/Redo stack is strictly 30 receipts / 4 MiB UTF-8. Oversized receipts create a visible history boundary. Windows uses a separate bounded worker and fixed AppData directory; pinned directory/ancestor handles prevent rename races, with open-file validation before creation. Non-Windows native storage fails closed; web uses IndexedDB. Core validates both chains on disposable states before restoration, then Studio applies its existing unsaved-change guard. Generations/CAS and consent epochs protect concurrent save/delete; cancel/dispose suppress late writes/callbacks. Seven-day expiry runs only on opening an enabled store, not while closed. Disabling retains copies. A copy whose envelope has another version stays in the list, where Restore says why it cannot be restored and Discard removes it. Older versions of Studio kept copies of documents in a browser database of their own (`aislide.recovery.v1`), also in the native app. Nothing reads or lists them; Delete recovery copies removes that database together with all copies in the list, after a confirmation, and nothing removes it at start. Recovery never overwrites the original PPTX.

Verification: `crates/aislide-core/tests/static_api.rs`, targeted static/recovery tests in `tools/client.test.mjs` and `tools/mcp.test.mjs`, and `tests/e2e/output-recovery-workflow.spec.ts` exercise the actual product/CLI/MCP boundaries. `tests/e2e/phase5-recovery.spec.ts` covers the store, its races and failures, the scheduler, copies of earlier versions and the deletion. No Office or native printing parity is claimed.

The historical static gates passed 31 `export_static` and 4 `static_api` tests, including all-24 PNG/PDF output, histogram final-interval labels and pie/doughnut legends. On 2026-09-19, 11 focused PDF tests passed after the table-parent/header-policy repair; focused web/native print checks passed separately. Two native WebView profiles exercised recovery persist/restart/restore and both histories before the latest storage-security repair; seven storage unit tests passed after that repair. These are bounded checks, not full-product totals. Selecting at most 32 pages remains required; omitting selection can exceed that limit. Recovery is not source AutoSave. The [histogram Office/schema exception](authoring/chart-ex.md) is unchanged.

## Document Operations

### Initial Setup And Semantic Composition

Core `create_presentation` accepts optional `setup:{design_preset?,theme?,font_family?}`.
The preset is applied first, an explicit theme second, and `font_family` last
to all four theme font roles. Creation stays at revision zero with no Undo.
Without a preset the presentation has the design `trust`: its empty page shows
the two lines of that master. `design_preset:"none"` gives the plain design with a
really empty white page, for an exact recreation; nothing takes a deck back to it later.
SDK callers pass `setup` in the third `createPresentation` options argument, and MCP
has the same `setup` field.
Names must refer to available fonts; this does not install or embed fonts.
A new report takes the same three fields before its texts are measured:
`options` of `compile` and `data_report`, and `input` of `generate`. It has `trust` as well
when no preset is named, and refuses `none`. The MCP tools `compile_report`,
`compile_data_report` and `generate_report` have the fields at the top.
A THMX has colors and fonts but no layouts, so it gets those of `trust` in its own colors and fonts.
A PPTX or a POTX keeps its look.

`compose_slide` is a typed batch operation with `slide_id`, a 1-24 character
ASCII identifier `id`, and `spec:{title,subtitle?,footer?,style?,blocks}`.
It accepts 1-3 vertically arranged content blocks on an empty slide, in a new
presentation, an opened PPTX or one that was made from a template. A slide with
content rejects, and the message names it; so does one with something that only the
file has, such as SmartArt. Notes are retained. A slide with nothing but placeholders
without words and the date, the footer and the number of its layout is an empty one
too. It has these three again, with their words, when it is composed, unless its
content leaves them no room.
`compose_slide` replaces inherited page graphics with its own title,
optional subtitle and footer, using the current theme. Use explicit editing
or master/layout operations when an existing template must be retained.

An opened file whose layouts are those of a design preset, with a page of 1280x720,
gets the same page as a new presentation. As in a report, layouts that somebody has
changed since keep the arrangement of the preset as long as each text has a place in
them. In any other deck a [pattern](#layout-patterns) has the plain arrangement: the
colors and fonts of the deck, without the artwork of its layouts and masters.
`render_warnings` says so for each such page (`DESIGN_ARRANGEMENT_PLAIN`). A page without
the artwork of a master keeps its background if the texts can be read there, and gets
the light color of the theme otherwise, as in a template with a dark master. Signed and
protected files refuse every edit, and a file with sections or custom shows refuses a new
slide.

Blocks are `cards:{items:[{label,detail?}],columns?}` (1-6 cards, 1-3 columns),
`callout:{text}`, `text:{paragraphs}`, `steps:{items}`,
`comparison:{rows,columns,cells,corner_label?}`, `part:{spec,show_title?}`, or
`graph:{input}`. Each includes its `kind` discriminator. Parts omit explicit
`layout`; core supplies it. Steps, comparisons, parts and graphs keep managed
metadata and normal regeneration guards. Cards/callouts remain native editable
shapes; plain/rich text stays editable. The same `style` object can be reused
across slides: `title_size` 24-64 (default 40), `body_size` 16-40 (24),
`footer_size` 10-24 (14), `padding` 8-64 (24), `card_fill` (`@lt2`), and
`accent` (`@accent1`). All distances and sizes are slide pixels.
Headers, cards and callouts reject measured text overflow instead of shrinking;
managed parts retain their existing bounded fitting rules. Missing fonts,
glyphs and visual collisions still require preview/preflight review.

A `part` block takes an optional `show_title` that controls the part's internal
title band (88px, or 80px for `interactive/*`); pattern-mode `slots` accept the
same field. It defaults to `false` when `spec.title` is empty or whitespace-only
and to `true` otherwise; a diagram whose own title is blank has that of
`data.graph` by then. Pass `show_title:false` to omit the band, for example
under the slide title, while `spec.title` stays as metadata. Explicit
`show_title:true` requires a nonempty title. `interactive/*` still requires a
nonempty title when the band is hidden, and then needs a frame of at least
960×400 instead of 960×480.

A managed part that stores a `layout` follows the same rule, because
`layout.show_title` defaults to true. `create_part`, `add_part`, `insert_part`,
`update_part`, `add_graph` with a `layout`, `update_graph` and the `update_part`
and `update_graph` edits of a slide revision reject a blank or whitespace-only
title with the `compose_slide` message, so give a part without a title
`layout.show_title:false`. A diagram draws its band only while its own
`GraphSpec.show_title` is true, and only then needs a title. The rule has this
scope:

- A part without `layout` has no `show_title` to change. It keeps its legacy
  placement, which always draws the band, so an empty title leaves an empty
  strip there; the part is neither rejected nor reported. This includes
  `insert_graph`, which takes no layout, and pages that are too small for that
  placement, where the core stores a `layout` of its own with the part. Give such
  a part a title, or a `layout` with `show_title:false` and an explicit frame, to
  remove the strip.
- A saved document whose stored part has a layout, a visible band and a blank
  title still opens as a managed part and saves unchanged. `update_part` and
  `update_graph` may keep that combination but cannot introduce it, and
  `preflight_presentation` reports the saved part as `PART_TITLE_BAND_EMPTY`
  (warning). The finding concerns parts that have a layout, for the same reason.

Pattern mode replaces `blocks` with `pattern:{id,count?,mirror?,message_band?}`
and `slots:{<slot id>:block}`, and takes an optional `page_number`. Core resolves the [layout pattern](#layout-patterns)
inside the deck's [design tokens](#design-tokens) and places one block per
non-marker slot; marker slots (step connectors, numbers, the timeline axis)
are drawn automatically, and arrows point from each slot to the next (right
to left when `mirror` is set). `count` is inferred from the supplied slot IDs
for variable patterns. Full-page patterns fill their own `title` slot from
`spec.title` unless one is supplied. Pattern mode adds `statement:{text}`,
`quote:{text,attribution?}`, `metric:{value,label,detail?,icon?}`,
`label:{text}`, `image:{base64,mime_type,alt,fit?,caption?}` (PNG/JPEG),
`table:{rows}` and `chart:{chart}` to the block kinds and an optional `icon`
to the items of `cards`; legacy stacking rejects
them. A block fits a slot when one of its content types appears in the slot's
`accepts` list (metrics also fill card slots). Card slots hold one card; panel
slots lay out several. Quotations require an attribution, which fills a
pattern `attribution` slot when present; no quotation marks are inserted.
Title, slot text and footer use token sizes, theme slot colors and a
`language` on every run (`ja-JP`, `ko-KR` or `en-US`, chosen from the run's
script). A Japanese text in a placeholder that says nothing else has no
`paragraphs`: a text without a language is `ja-JP` in the file.
Preset decks use the preset's own layouts and keep its decorations;
other designs hide master graphics as block mode does. `subtitle` and
`style` reject. Undersized slots, overflowing text and unmatched slots reject
the whole batch and name the pattern fallback. Ordinary text is never set
smaller than the body size of the design;
managed parts retain bounded fitting, and native tables may use caption size.
Semantic recipes below reject that table fallback.

#### How A Content Slide Is Set

The pattern decides the widths of the slots and what stands beside what. The
content decides the rest, and the same call always gives the same slide:

- **Heights.** Cards, text, metrics, tables and messages are as tall as their
  content needs, with some air. Charts, parts and pictures take what that
  leaves. Cards of one row share a height, and so do the headings, pictures and
  captions of columns beside each other. A message stands right below the
  content. On a slide that they do not fill, cards and the rows of a table get
  up to a fifth taller, but not with a picture on the slide, whose captions
  belong right under it. What then stays free is at the bottom. Text beside a
  chart, a picture or a part has no box and stands at the middle of it, unless
  it takes more than 60% of its height.
- **Text size.** A slide with little text takes one of the two larger sizes in
  `type_scale.steps`, the same one in all of its slots. With a chart, a
  picture or a table on the slide only the first of them is used, and with a
  part none. The column of `text/reading` gets wider with larger text.
- **Lines and paragraphs.** The lines of running text are 1.4 times its size
  apart in Japanese, Chinese and Korean and 1.35 times in other languages; on
  a full slide 1.25 and at last 1.15 times. Half the text size stands between
  paragraphs, and more in front of a bold paragraph that heads a group.
  Bullets have the accent color, and the text hangs beside them. What a
  paragraph sets itself, such as `line_spacing`, `space_after`, `indent` or
  `bullet_color`, is kept.
- **Line ends.** A text whose paragraphs have up to eight lines gets a frame
  that is a little narrower where its lines then end at a pause, and not inside
  a word or with one or two characters on the last line. A card or a text beside
  a chart that has room for it takes one line more for that. Longer text fills
  its frame. A larger text size is not taken when more words would be divided.
- **Line breaks.** Running text gets none, so it flows again when somebody edits
  it. Where no width ends all lines of a text well, it gets the line breaks of
  Shift+Enter (`continued` in the [authoring model](#authoring-model)) where a
  reader pauses: a title of two lines, the title and the large sentence of a cover,
  section, statement or closing slide, and in Japanese, Chinese or Korean the name of a
  card and each sentence of up to eight lines, on it, beside a chart, a diagram or
  a picture, or alone on its slide. Such a sentence takes a line or two more than it needs only where the
  words stay whole that way and its frame has the height. A word that is longer
  than a line, as in a very narrow column, is divided once. A space at such a
  break stays at the end of its line, so the text has every character that you
  gave it. `slide.title` has the title without the breaks. An edit that changes the words, the
  size, the font or the width of such a text sets its line breaks anew in the same
  step, and so do another preset and another page size. Line breaks that somebody
  typed, moved or took out stay as they are. So do those of a text that got a
  bullet or words in several sizes, as long as each line holds its words.
- **Cards.** The label is bold and a little larger than the detail. The steps
  of `sequence/steps-h` get numbers, unless their labels have them already.
  Cards that are all names, of up to about 28 full-width characters, become
  large tiles with their words in the middle; longer ones are read as sentences
  and stay at the left. `grid/3x2` also takes five cards, and the last two
  names then stand in the middle of their row.
- **Icons.** `icon` is a PNG or JPEG as in a part, and over MCP also a name
  such as `{"name":"shield-check"}`. It stands on a tinted disc above the
  label, beside the text on a wide card or on a flat one whose text needs no
  further line for that, or at the right of a metric value. An icon without
  `alt` is recorded as decorative, because the label says what it shows. When one
  card has an icon, the text of its neighbors starts on the same line as its own.
- **Lanes.** The names of the lanes in `sequence/swimlane` have one size: that of
  the text where their narrow column leaves each word whole, and less otherwise,
  down to `type_scale.caption`. The column is 160 px wide, and wider on a page whose
  text is larger, as long as the content beside it has room. Names that are too tall
  for their lanes get smaller, too. Then the space beside them shrinks, and at
  last they are captions without an area before the slide is refused. With a graph
  in `canvas` that has one row for each
  lane (`columns` is then the number of boxes in a lane) every name stands beside
  its row, and all names get smaller where a row is too low for one of them. A
  grid of five rows needs `show_title:false` or boxes no taller than 68.
- **Metrics.** The value is as large as its tile allows, up to 120 px on a page of
  720 px height and in the same proportion on a larger one, and all values of a
  row have one size. A long one that would make the numbers beside it small, such as
  `2026年10月から`, is smaller alone, as long as at most half of the values are
  that long. Words around the number, as in `年約 45,900 時間`, are
  about half as large as it is. The labels have one size, too: that of the text where each of them
  fits on one line, and less in narrow tiles, down to `type_scale.caption`.
  The tile of `focus/kpi-hero` follows its words.
- **Tables.** Columns are as wide as their content asks, and those that say the
  same kind of thing, such as the options of a comparison, are equally wide. A
  column of amounts in one unit is aligned at the right with its header, the
  first column is bold, and a row with one line of text grows up to 60 px, or to 72 px on a slide that is not full. All amounts of one currency
  have one unit, such as `1,200万円` and `3.5億円`, and a number without a unit
  goes with any other. A column with different units compares criteria and stays
  at the left. A cell whose text needs several lines gets a wider margin at the
  right (`padding.right`) where its lines then end at a pause. The text itself gets
  no line breaks. The margin follows an edit of the words, the columns or the size
  until somebody sets another one. A table that is too dense for all of this has
  columns of one width and only its header in bold. If that is not enough, a
  sentence above it (`lead`) gets the size of its cells, and at last these have
  16 px, before the slide is refused.
- **Pictures.** `fit:"auto"`, the default, lets a JPEG fill its slot when that
  cuts off at most 15% on each side, and shows any other picture whole, because
  a screenshot has words up to its edges. `contain` always shows the whole
  picture and `cover` always fills the slot. `caption` is a short text below
  the picture; where the pattern has a caption slot, use one of the two.
- **Parts.** The text of a part becomes as large as the text of the slide where
  the part has room for that, and its lines end like those of other text. It
  does so only when no text of the part gets smaller, headings still stand out
  and take at most two lines, and no words run into a shape, a line or another
  text. A part whose definition sets a text size keeps it, and so do charts and
  interactive parts. In `flow/swimlane` and in an architecture diagram a name
  that is long for its box may be up to 15% smaller than the others.

A slide is refused only when its content does not fit with the least of these
distances either. Slides with `component_profile:"technical_briefing"` keep
the sizes of that profile, and their message has the same place on every slide.

#### Cover, Section, Statement And Closing Slides

`structure/cover`, `structure/section`, `focus/statement`, `text/quote` and
`structure/closing` open, divide and close a deck. The design of the deck
decides what they, and the slides between them, look like:

| Design of the deck | These five patterns | Every other pattern |
| --- | --- | --- |
| Preset with the current templates (`template_version:2`) | Layouts `preset-cover`, `preset-section`, `preset-statement` (statement and quotation) and `preset-closing`, and with a picture the ones that end with `-half`, `-full` and `-band`. The text fills their placeholders | Layout `preset-title-only`. Title, footer and slide number fill its placeholders |
| No design | Drawn on the slide in the theme colors. A closing slide has the band `{id}-band` | The title is a title placeholder, and the slide number stands at the end of the footer line |
| Preset with version 1 of the templates | As before version 2, on `preset-blank` | Composed like the slides of any other deck, on `preset-blank` and without placeholders |
| Any other template | The same places and sizes for the text, in the colors of ordinary text. No ground is painted and no placeholder is used | Composed in the same way, with all text in its ordinary color and without numbers, lines and colored bullets of its own |

A slide has one headline. On a cover or section slide it is the title. On the
others it is the statement, quotation or closing message, and the title of the
slide becomes the small label above it; when both say the same, only the
headline is shown. A cover or section title takes the largest size of its slide
at which two lines hold it and no word is divided, else three lines, and at the
smallest one it grows upwards to four. The smallest is the display size, and 40 px
beside a picture. A statement, quotation or closing message takes the largest
size of its slide, or the display, title or statement size, at which it needs at
most three lines and no word is divided; at the statement size it may take six
lines. Text that needs more room is refused.

The slot `picture` of these patterns, which `layout_patterns` does not list, takes a
`picture` block: `{kind:"picture",base64,mime_type,alt?,arrangement?,focus?}`,
over MCP with `asset_id`. `arrangement` is `half` (beside the words), `full`
(under them, with the veil `{id}-veil`) or `band` (above them); without it `half`,
and `full` for `structure/closing`. `focus` is `[x,y]` in parts of the picture.
The picture is `{id}-picture`. An empty `alt` marks it as a decoration.
[Pictures on covers and chapter pages](authoring/report-sections.md#pictures-on-covers-and-chapter-pages)
says how it is cut, exchanged and chosen.

Slots marked `optional:true` by `layout_patterns` may be left out, and nothing
is put in their place: `meta` (date, organization or presenter) on a cover,
`number` and `subtitle` on a section slide, and the last cell of `grid/3x2`.
A section number of up to three
Latin letters or digits, such as `01`, is shown as a numeral above the title; any other,
such as `Part 2`, is a line above the title.

Headlines of more than one line are broken where a reader would pause: in
Japanese after a particle or punctuation or where the script changes, in other
languages at spaces, with lines of similar length. So is the `subtitle` of a
cover or section slide, unless its runs carry a format of their own. Each line
is a paragraph of its own. Breaks in the supplied text are kept, and
`slide.title` stays without the added ones.

Content slides show their number with the current preset templates and in a
deck without a design; `page_number:false` leaves it out, and `page_number:true` asks
for it in the other two cases. Cover and section slides never show one.
`footer` fills the footer placeholder of a preset. In other decks it is a text of its
own, beside the footer that the deck may have. A long one gets the smallest size and
then a second line. On a cover or section slide it stands below the other text.

Without a preset, these slides bring the color of their page: `@lt1` for a
cover, `@accent1` for a section slide, `@lt2` for a statement or quotation. It
replaces a page color that the slide had before, so call
`set_slide_background` after `compose_slide`. A closing slide and the slides
between keep their page color, except that content on a slide in `@accent1`, the
color of a section slide, gets `@lt1` back. With a preset the page is that of the
layout.

Words on the accent color are white (`@lt1`) or dark (`@dk1`), whichever can be
read on it at 4.5:1. That is chosen again when the theme changes, in the preset
layouts and on the slides. Any other color that somebody gave to a text stays. The
header of a table follows the same rule at the contrast that its text size needs.

Some words have an accent color themselves: the numbers of metric tiles,
emphasized sentences and, in designs whose cards have no area (`minimal`,
`luxury`), the names of cards and lanes and the message. Where a pale or bright
accent cannot be read on the page or the tile, they are dark (`@dk1`) instead, on
new slides and after a change of the theme, and the next theme whose accent can be
read gives it back to them. A number, or a card with a name and an explanation,
that somebody has set to `@dk1` stays so. A message, or a name alone, does not tell
who has made it dark, and gets the accent as well. In a presentation opened from a
file no text tells it. There only the numbers of tiles and the headers of tables
get the accent back.

Another preset (`apply_design_preset`) sets these slides again from their words,
as composing with it would: color, size, line breaks and place, also of the
lines that have no placeholder, such as the footer of a cover. IDs, order,
notes and alternative texts stay, and so does what somebody changed: the color,
font, size or place of a text, a link, or line breaks that composing would not
make. A changed title, footer or slide number on the other slides, or a changed
text in another placeholder of the layout, keeps its change in the same way and
takes the rest from the new preset. A headline for which the new preset has no
room gets smaller in steps down to 24px, any other text down to the smallest
size of the design. So does a title or footer on the other slides. Words without
a placeholder, such as the numbers of metric tiles and the text of cards, keep
their size and place. Where the new typeface has no room for one of them, all
texts of its slide that look the same get smaller together; on a slide without a
layout of a preset, only those that `compose_slide` has set. The
answer names each text that got smaller (`PRESET_TEXT_REDUCED`), and one that does
not fit at that size either (`PRESET_TEXT_OVERFLOW`), also in a table or a group. A
later preset with more room gives the headlines, the other texts with a
placeholder and the numbers their size back. The text of cards and other words
without a placeholder stay small: undo the change instead, or set their size
again.

Other fonts of the theme (`apply_theme`, `set_master_theme`, `update_design`) can
leave texts without room in the same way. The numbers, cards and other words without
a placeholder that `compose_slide` has set get smaller together. A text that somebody
has put there keeps its size. With `include_warnings:true` the answer names both.

In an opened presentation a text that PowerPoint gave formatting which
AISlide cannot write anew, such as an equation among its words, stays as it is, and so
does a table with such a text (`PRESET_TEXT_KEPT`). A deck with version 1 of the
templates keeps its slides as they are, but for words without a placeholder that
would have no room. The gray of the thin frames around cards (`stylish`) is worked
out from the colors of the theme and follows them in every deck.

### Semantic Recipes

`recipe_catalog` (MCP `recommend_recipes` without an `intent`) lists ten whole-page
families with use/avoid cases, required fields, limits and 17 variants. `recommend_recipes:{intent}` compares at most
three candidates using the supplied `relationship` and `item_count`, optional
`reader_goal`, `actual_relationship`, `source_dimensions:{width,height}` and
`needs_exact_positions`. Missing image/conditions/coordinates remain explicit.
Responses retain `candidates` and add `status`, `rejected` alternatives with
codes/reasons, `next_steps`, `avoid_when` and `decision_checks`. A mismatched
classification returns `no_suitable_recipe`; do not force available containers.
Classification is supplied, never inferred as truth.
These are deterministic suitability rules, not visual scores or model calls.

All inputs have `version:1`, `title`, `source_caption`, `takeaway`, optional
`notes`, optional `component_profile:"technical_briefing"`, optional
`takeaway_emphasis:{style?,strength?,relationship?}`, and typed `data`.
Text uses Unicode-scalar limits and LF line breaks. The profile shares component
roles with ordinary pattern compositions; omitted profiles keep legacy design.

| Recipe | Data And Limits | Variants |
| --- | --- | --- |
| `layer-role-map` | `kind:layer_role_map`, localized `layer_heading`/`role_heading`, 2-5 ordered `layers:{id,label,role}`; label 48, role 120 scalars | `diagram-table`, `annotated-layers` |
| `source-reading` | `kind:source_reading`, supplied `image:{base64,mime_type,alt}`, 2-3 `readings:{label,detail}`; label 48, detail 120 scalars | `visual-left`, `visual-right`, `visual-top` |
| `activity-outcome` | `kind:activity_outcome`, `from_label`/`to_label`, 2-3 `changes:{activity,outcome,definition}`, required visible `measurement_conditions`; labels 48, definitions/conditions 160 scalars | `shift-rows` |
| `entity-instance-map` | `kind:entity_instance_map`, `definition:{label,detail}`, 1-4 `instances:{label,detail}`, explicit `relation_label`; label 48, detail 120, relation 24 scalars | `definition-instances` |
| `screenshot-reading` | `kind:screenshot_reading`, supplied `image`, 1-6 `callouts:{x,y,label,detail}`; x/y are source-image fractions 0-1, label 48, detail 200 scalars | `position-callouts` |
| `option-comparison` | `kind:option_comparison`, 2-8 `options:{label,highlight?}`, 2-8 `criteria:{label,cells}` with one cell per option, optional `criterion_heading`, `scale`; option 24, criterion 48, cell 12 scalars | `check-matrix` (up to 5 options), `rated-matrix` (levels `0`-`4`, the five words of `scale`, 2-6 criteria of 24 scalars) |
| `milestone-plan` | `kind:milestone_plan`, `events:{date,label,detail?,emphasis?}`, optional `tasks` and `today` of `gantt-chart/schedule` | `milestone-axis` (2-8 events), `dated-schedule` (1-10 `tasks`, up to 6 events, all dates `YYYY-MM-DD`) |
| `process-handoff` | `kind:process_handoff`, 2-5 `lanes`, 2-12 `steps:{id,label,lane,shape?,column?}` in at least two lanes, optional `flows:{from,to,label?,exception?}`; lane 24, step 40, flow label 16 scalars | `swimlane` |
| `peer-concepts` | `kind:peer_concepts`, 2-6 `peers:{label,detail?,caption?,points?,tag?,icon?,accent?}`; label 48, detail 200 scalars | `icon-rows` (peers with `label`, `detail` and `icon`), `icon-cards` |
| `architecture-overview` | `kind:architecture_overview`, `layers` and optional `side` of `layer/stack`, or `system`, `elements` and `relations` of `correlation/c4-container` | `layered-stack`, `container-diagram` |

Use `visual-top` for a wide figure whose paths/labels must be traced before
compact open readings (`media/figure-readings`). Recommendation compares actual
contained widths on the standard 1280x720 technical profile and requires a 10%
gain over side placement; inspect `upper_source_not_larger` and preview on the
actual deck. Use callouts for exact controls, not the generic source-reading
family. With the technical profile, screenshot recipes enable `detail_views`
and accept 1-3 locations: complete original plus crops at least 1.25 display pixels
per source pixel, with numbered markers outside the original. More
locations or overflowing detail require split pages. Optional
`target_region:{x,y,width,height}` supplies an exact positive source-relative
rectangle that contains the callout point and stays inside 0-1. It is projected
onto both the original and enlarged view, with the leader attached to its edge.
Without it the outline identifies the expanded crop, not an inferred UI control.
Regions that cannot fit at readable zoom reject instead of shrinking.
Definition/instance is not
an ordered layer stack; its node labels/details share the same typography.
The last five recipes put one native part above the takeaway and take the data
of that part, so limits, text sizes and refusals are those of the part. A field
that a variant cannot show is refused with the variant that can, never dropped:
`detail` and `emphasis` of an event belong to `milestone-axis`, `tasks` and
`today` to `dated-schedule`, `caption`, `points` and `tag` of a peer to
`icon-cards`. Without `flows` each step of a handoff passes on to the next one;
steps that are all in one lane are refused, since nothing changes hands. A
variant that holds fewer items than its recipe has `items_max` in the catalog,
and a recommendation for more items lists it under `rejected` as
`too_many_items`. Its `limits` are the other limits in which it takes less
than the recipe, such as the length of a name. Phases without dates stay with `flow/roadmap`, two
explanations without shared criteria with `contrast/panels`, and an
architecture that is neither layered nor one system boundary with
`diagram/custom`.

`component_styles:{deck,profile:"technical_briefing"}` (MCP `get_design` with
`component_profile`, which is also the field of its answer) returns shared
title/body/takeaway/source/page frames, type, family, padding, alignment and
color roles. Distances scale with the actual canvas. Recipes and ordinary
pattern compositions pass the same optional `component_profile` before
creation; manual authoring uses the returned roles. The profile has one small
text size and fixed places on every page and is meant for dense technical pages;
without it a design sizes text and boxes to the content. Existing templates are not
automatically restyled. Technical short cards stay open; a normal supporting
takeaway has a thin separator and explicit spacing before its text. Legacy
omitted-profile rendering is unchanged. A band/message slot accepts rich `text`
paragraphs or `kind:"emphasis"` with `paragraphs` and optional `emphasis`.
`component_styles.emphasis_variants` exposes six resolved layouts with `use_when`
and `avoid_when`: `inline`, `rule`, `outline`, `tint`, `closing`, `solid`.
`style:"auto"` uses supplied `strength:subtle|normal|strong`
and `relationship:supporting|standalone|contrast|conditional`; subtle content is
inline, a normal supporting or conditional one uses a rule, a strong conditional,
standalone or contrast one uses an outline, a strong supporting one uses a tint.
`closing` (ruled 28px single line) and `solid` (reversed 24px single line on the
ink role) are never chosen automatically; fixed fonts reject text that does not
fit. Explicit style wins. On a slide of a design preset without the profile an
emphasis has the first accent and the corners of the cards beside it; with the
profile and in other decks it keeps the second accent and square corners.
`component_styles.message_placements` lists `lead`, `bottom`, `fold_into_body` and
`none` with `how`, `use_when` and `avoid_when`. `pattern.lead:true` (also a
`layout_patterns` resolution option, 56px plus one gap) adds a `lead-message` slot
directly under the title on any non-full-page pattern; it accepts emphasis, text,
callout or label and only the `inline` or `rule` style, and the slot is named
`lead-message` because `split/1-2` already owns a `lead` slot. A `list/icon-rows`
row accepts `detail_emphasis` (up to four phrases that must occur verbatim in its
`detail`, non-overlapping); they render bold in the emphasis color while `detail`
stays one string. The items of `icon_columns` have no such field and refuse it.
No prose classification or severity inference is performed. `takeaway.band_frame`
is the outer region; `text_frame` and `separator_frame` describe its default rule
layout. Variant `surface_frame`, fill, stroke and padding-derived text frame are
used only when that emphasis method is selected. Meaningful
supplied icons and deliberate rich-text runs provide emphasis; they are not
inferred from the prose. Profiled `annotated-layers` uses open role rows rather
than large filled label rectangles; omitted-profile layer rendering is unchanged.
The profile does not assert Office parity.

Keep a page-specific selection record in the same planning ledger: reader
question, actual relation, primary visual, selected and rejected reasons,
emphasis claim IDs, asset keys and component roles. This is a planning record,
not arbitrary new creation JSON. Human review checks relation meaning, original
source-label readability, explanation anchors and repeated-role consistency.

`preview_recipe:{document,slide_id,id,input,variant,max_dimension?}` prepares a
candidate on an empty slide and returns `base_revision`,
`base_hash`, `candidate_hash` and one PNG `preview`. Notes and existing elements
reject; what an empty slide is, `compose_slide` says. Preview does not change the document or Undo
history, save files or fetch sources. PNG size is 160-1600px (default 1280),
with the existing 2 MiB image budget and no automatic resolution reduction.

`apply_recipe` takes the same selection plus `expected_revision` (the returned
base revision), `expected_hash` (base hash) and `candidate_hash`. Core
recomputes the candidate, rejects any mismatch and applies one transaction
with one Undo. Diagram/table views use the same ordered labels and roles;
images retain supplied bytes, full aspect and alt text. Captions, takeaway,
notes, definitions and measurement conditions are retained. Overflow requires
another variant or a split, not silently smaller body text or deleted fields.
Some existing part headings and condition text remain 13px; inspect previews
and preflight for the intended reading environment.

SDK methods are `recipeCatalog`, `recommendRecipes`, `previewRecipe` and
`applyRecipe`; the last requires all three preview anchors at runtime as well
as in its TypeScript contract. MCP exposes `recommend_recipes`, `preview_recipe`
and `apply_recipe` through discovery and accepts registered PNG/JPEG `asset_id` inside source-reading
images. Image bytes are returned as MCP image content, not repeated in JSON
metadata. `layout_checked` means current layout/font checks only;
`semantic_truth_verified` and `office_visual_parity_verified` remain false.
Image rights and improvement in model output quality are not verified.

### Design Tokens

`design_tokens:{deck}` returns frames (`title`, `body`, `footer`,
`full_page`), `gaps` (tight/peer/support/contrast on the 8px grid), a
`type_scale` (display, title, statement, metric, body, `steps` with two larger
body sizes for slides with little text, caption, minimum 16px and
`line_spacing`, the percentage that sets lines as far apart as those of a text
without one: 95.833, see [Authoring Model](#authoring-model)), per-script
budgets (`latin`/`east_asian`: language, average advance in em, comfortable reading measure, characters per title line and
title lines), theme color roles, the card style, the layout composed slides
use and whether master graphics stay visible. A design preset on
a 1280x720 canvas yields `source:"preset:<id>"` with that preset's margins,
heading/body sizes and gutter-derived gaps, and `template_version` tells which
version of the preset templates the deck carries. Layouts that somebody has changed
keep it, with the title and the footer where they are now, as long as each text has a
place in them. Any other design, and a deck without one, yields
`source:"default"`, which is not the default preset, with the layout-pattern
body and sizes scaled to the canvas height, or to its width on a page that is
narrower than 4:3. The footer and the slide number get the height that their line needs. On a page that is so large that
a title would not fit its 88 px (above about 1500 px of height), margins, gaps and
frames are scaled as well. Tokens are derived on demand and never stored, so theme or preset
changes apply to later compositions. SDK: `client.designTokens(deck)`; MCP:
read-only `get_design({deck_id})`. Character budgets are approximations;
measured text and preview remain authoritative.

`card` is `{surface,radius,fill,padding,band_padding}` and says how the design
draws a box. Cards, metrics and the message below the content of a composed slide
look like that, and so do the [parts with boxes](#parts-with-boxes):

| `surface` | A box is | Presets (`radius`) |
| --- | --- | --- |
| `tint` | a pale area without a line | `public` (10), `trust` (6), `pop` (24), and every deck without a preset (10) |
| `outline` | the color of the page in a thin frame that is alike on all sides | `stylish` (2) |
| `open` | white space, with the name in the accent color and thin gray lines between neighbors | `minimal`, `luxury` |
| `header` | the name on the accent color, and the rest on a pale area below it | `dynamic` |

No box has a strong line along one of its edges. A slide that was composed keeps
its boxes when the deck gets another preset; its colors follow the theme.

### Diagrams Without Coordinates

`layout_graph({input})` is a pure core/MCP operation; SDK `client.layoutGraph(input)`
returns a canonical `GraphSpec`. `input` has `version:1`, `title`, optional
`subtitle` and `show_title`, 1-48 nodes, up to 64 edges and up to 16 groups, all
without coordinates. It gives every box room for its text in each design preset. The
core and the SDK also take the `theme` of the deck and measure in its font then.

A diagram with edges is arranged along them. The flow runs to the right or down
(`direction`; left out, the one that leaves the larger text), a long chain goes on
in a second or third row, arrows run around boxes, and labels stand beside their
arrows. Nodes of one kind get one size and all nodes one size of text, unless
`width`, `height` or `font_size` are given. `groups` have an `id`, a `label` and
optionally a `parent`, an `icon` and colors. Nodes name theirs with `group`, and
the frames follow from the members, up to four deep. The order in which nodes and
edges are given decides between arrangements that are equally good, so name the
usual answer of a decision first. `route:"manual"` and `waypoints` reject.

With `columns` (1-8) the nodes fill a grid in input order, whatever the edges say;
so do nodes without edges and groups, in three columns. A grid keeps the size of
the nodes, 176x80 by default, and has no groups.

A `compose_slide` graph block arranges its diagram for the frame of its slot, with
text from 12px up to the size of the running text, and inserts a managed graph in
the same transaction, returning graph diagnostics. A diagram that does not fit
rejects: give the diagram a larger place, fewer nodes or shorter labels. `{"op":"arrange"}` in
`apply_graph` and the core request `transform_graph`, with an optional `direction`, arranges a graph
that exists anew and keeps the sizes, words and colors of its nodes.

### Padding And Rich Text

Text/shape `TextFormat.padding:{left?,right?,top?,bottom?}` declares inner
padding; omitted edges are zero and the content area must remain positive.
`set_text_padding` changes 1-128 distinct targets without moving their frames
or changing font sizes; individual edits detach layout inheritance. `null`
restores legacy defaults. Explicit all-zero shape padding survives PPTX
reopening; zero text-box padding may normalize to omission because they are
equivalent. A shape without a padding is exported with insets of zero, so its
text starts at the edge of the text rectangle of its form, and previews, checks
and the Studio place it there too. Words that are higher than this rectangle and
stay inside the form, as a number in a small circle does, are no `TEXT_OVERFLOW`. New composition cards use explicit padding.
Padding is always measured from the element frame. DrawingML measures `bodyPr`
insets from the text rectangle that ECMA-376 defines for each preset (for its
size and its `adj`), so explicit padding on a shape is written as padding minus
that rectangle's inset (negative insets are valid OOXML and PowerPoint honors
them) and read back by adding it, rounded to whole EMU so reopening reproduces
the padding. Resizing a native shape rewrites its insets. In a presentation with
`origin.reading` it is the other way around, as in PowerPoint: a shape that
gets another size, another form or another adjustment keeps its insets, and its
padding follows the text rectangle, unless the same edit sets one. Where an edit
scales the text of a shape with it, as `resize` of `edit_selection`, a transaction
that gives a group another size and `resize_canvas` do, the padding is scaled too.
Shapes with custom connection sites use a full-frame text rectangle. An imported
shape whose insets plus its text rectangle would leave no content area keeps the
raw insets so it remains editable.

A flip mirrors the form of an element and its pictures, never its words: a shape
that is flipped horizontally keeps its text upright, and one that is flipped
vertically turns it upside down, as in PowerPoint. The flips of groups count in.
Studio exposes four numeric controls and a default-reset control. Table cells
use their existing `CellStyle.padding`, not `text_format.padding`.

`set_rich_text` accepts only `slide_id`, `id` and `paragraphs`; core derives
the canonical plain text. Empty paragraphs clear the body. Frame, padding and
base style are retained; editing detaches inheritance. A text with
dynamic fields is refused: `refresh_fields` and `set_design_field` change those. Existing raw `Element` inputs still require exact
agreement between plain text and rich runs; validation is not weakened.

### Typed Authoring Batches

The optional `contrast/panels` part is distinct from a matrix. Its data is
`{kind:"comparison_panels",panels:[left,right],transition?:boolean}`; each
panel has `label`, 1-5 `items:{text,icon?}`, and optional `fill`, `heading_fill`,
`heading_color`, `accent`, `icon_fill`, `body_size` (16-28). Two
panels and matching row counts are required; label/text limits are 64/240
Unicode scalars. The two texts of a row are a pair and stand side by side, or the
panels stand one below the other in a frame that is too narrow for that. The
panels look like the cards of the deck ([Parts With Boxes](#parts-with-boxes)):
the name of the first one has the color `@dk2`, that of the second one
`@accent1`, and the second panel is set apart by that color. The text is as large
as that of the slide where it fits. Leave the optional fields out unless the
author asks for a color or a size. `accent` is the color of the name and of the
discs behind the icons, `fill` that of the panel, `heading_fill` an area behind
the name. `body_size` fixes the size of the statements of a panel in pixels of a
slide of 1280 x 720: a text that does not fit at it is refused by its place,
`panels[i].items[j].text`, and never drawn smaller. Icons use the existing
PNG/JPEG `GraphIcon` contract; MCP also takes [icons by name](#icons-by-name) and
asset handles. All 111 earlier presets are retained.
See the portable
[technical briefing style contract](../.github/skills/aislide-authoring/references/technical-panels.md).
In `compose_slide`, request it through `kind:"part"`; the existing `comparison`
block deliberately remains `matrix/balanced` for backward compatibility.

Five further recommended briefing presets bind to dedicated data kinds:
`list-horizontal/icon-cards` (`icon_cards`, 2-6 cards in 2-4 columns and at
most two rows), `list/icon-rows` (`icon_rows`, 2-6 rows), `before-after/shift`
(`shift_rows`, 2-5 from-to rows), `flow/cards` (`step_cards`, 2-4 steps with
optional cover-cropped `image` and `icon`), `list/agenda` (`agenda`, 2-7
items) and `list-enumeration/screenshot-callouts` (`screenshot_callouts`, one
required `image` and 1-6 `callouts` whose `x`/`y` are 0-1 fractions of the
source image; badges stay on the contained picture and the numbered legend uses
one measured pitch). The rows and the agenda items have an
[`id`](#ids-of-the-entries-of-a-list). These parts
render at the `PartSpec.layout` frame size instead of scaling a 1152x512 canvas;
fonts are fixed (headings 18px, `body_size` 14-22, default 16; captions, tags
and pills 12-13px). Card and step heights shrink to measured content, row
pitch is capped at 112px, and overflow rejects with the failing text. An
optional `message:{text,detail?,fill?,color?}` adds a takeaway band below the
content, except on agendas. Legacy presets and data kinds keep their rendering;
a briefing kind with another preset, or a briefing preset with another kind,
rejects.

Fourteen recommended business-analysis presets use the same frame-size
rendering, fixed typography, overflow rejection and optional `message` band:
`list-horizontal/kpi-cards` (`kpi_cards`, 1-8 cards with supplied `value`
text, `unit`, `delta`, `status` good/bad/neutral and `comparison`; only the
value grows, up to 44px), `horizontal-bar-graph/bullet` (`bullet_graphs`, 1-6
rows of `actual`, `target`, 1-3 ascending `ranges` and `lower_is_better`),
`water-fall/variance` (`variance`, 2-10 plan/actual rows and an optional total
row; each gap is colored by whether it helps), `matrix/harvey-balls`
(`harvey_matrix`, 0-4 quarter levels drawn as native curved freeforms),
`matrix/heatmap` (`heatmap`, printed numbers tinted around `midpoint`, default
the mean), `matrix/raci` (`raci`, exactly one A and at least one R per task),
`matrix/risk` (`risk_matrix`, 1-10 risks on a 5x5 likelihood x impact grid;
zones follow the product score 15+, 10-14, 5-9 and 1-4, and the list is ranked
by score), `vertical-bar-graph/pareto` (`pareto`, a native combo chart with
sorted columns plus the cumulative share and threshold on the right-hand
0-100% axis), `line-graph/control-chart` (`control_chart`, a native line chart
of 5-32 values; omitted limits use the individuals-chart rule mean +/- 3 x
average moving range / 1.128, limits must satisfy lower < center < upper after
that default, and the value axis is scaled to the data), `tree/fishbone`
(`fishbone`, 2-6 categories with 1-3 causes and `focus` highlights),
`flow/sankey` (`sankey`, up to five stages; a node with inflow and outflow must
balance), `flow/journey` (`journey`, 2-6 stages, 1-4 rows, an optional -2..2
emotion curve and one highlighted stage), `flow/swimlane` (`swimlane`, 2-5
lanes and up to seven columns) and `correlation/c4-container` (`architecture`).
The last two are converted to managed-graph geometry and drawn by the diagram
engine, so connectors stay glued to their boxes. Swimlane columns follow the
longest forward path unless `column` pins a step; `exception` and return flows
are dashed routes through lane channels and column gutters, and flows that
would skip past an occupied cell use the same free space. Where guided
creation raises the text (`authoring.context` or `body_font_min`), the step
frames take the height their names need at that size, up to the free height
of the lane, and flow-label frames are sized for it; the room stays small: at
24px with three lanes a task box holds two lines of about 3 full-width
characters at seven columns and of 6 at four or fewer, and four or five lanes
leave one line. A step or lane name that does not fit is a
`LAYOUT_TEXT_OVERFLOW` with its `path` (`/data/steps/0/label`) and a message
that gives what the frame holds. The C4 view places
people left, external systems right and containers then databases inside the
system boundary in at most three rows of up to three, choosing slots and ports
that keep relation lines out of unrelated boxes. Both parts reject a route that
would still pass through another box instead of drawing it; in PowerPoint
their custom routes are freeform lines that keep their shape but do not follow
a moved box. Where a label field is omitted, English defaults such as `Plan`,
`Actual`, `Variance`, `Value`, `Cumulative` and `Emotion` are used; pass
localized labels in the data. Including the five interactive prototypes, the
catalog now has 145 entries in 37 categories. These 14 analysis entries are
marked `specialized: true`: they stay
`recommended` for agents whose data fits `use_when`, while Studio lists them
after the general variants and never selects one as a category default.

`flow/sequence` (`sequence`) is a sequence diagram: 2-6
`participants:{id,label}` (label up to 24 characters) and 1-12 ordered
`messages:{from,to,label,reply?}` (label required, one line, up to 40
characters; `from` and `to` are participant IDs). It is drawn on the part
canvas and not by the diagram engine: one box per participant, a dashed
lifeline from each box to the bottom of the part and one arrow per message from
the sender's lifeline to the receiver's, top to bottom in input order, with the
arrowhead at the receiver. Nothing else is drawn, so a lifeline needs no helper
shape. `reply: true` draws the arrow dashed. A message whose `from` and `to`
are the same participant is a small loop beside that lifeline (on its right;
on its left for the last participant). A label is one line above its arrow in
the gap between the sender's lifeline and the next lifeline toward the
receiver, so the label of a message that passes other lifelines lies on none of
them. Names and labels are 16px. Where guided creation raises the text
(`authoring.context` or `body_font_min`), the participant boxes and the message
rows take the height the text needs at that size. At 24px
(`authoring.context: "projection"`) nine messages fit below one-line names,
fewer when a participant sends to itself, and a label holds about 23
full-width characters with two participants, 15 with three, 11 with four, 8
with five and 7 with six; a participant name takes at most two lines of its
box. Messages beyond the height are a `PART_TEXT_OVERFLOW` whose `path` is the
first message without room (`/data/messages/9`) and whose message says how
many fit at that size; a label or a name that does not fit is a
`LAYOUT_TEXT_OVERFLOW` with its `path` (`/data/messages/3/label`,
`/data/participants/1/label`) and what its frame holds. The generated
description names the participants and then the messages by number in the
order they are sent, with a reply marked. The entry is not `specialized`, and
its catalog entry carries `keywords` (`sequence diagram`, `シーケンス図` and
related words) that the MCP `part_catalog` search matches.

Ten presets cover what most decks need beside charts and processes: a plan with
dates, options against requirements, a position on two axes, four blocks of
text, arguments for and against, open items, layers, reporting lines and code.
They share the native frame and the overflow rejection of the briefing parts,
but choose their text size themselves: each begins with large type and steps
down until everything fits its frame, never below 14px, and rows grow into free
height up to a limit. A part with few entries therefore fills its frame, and one
with many stays readable.

| Preset | Data |
| --- | --- |
| `gantt-chart/schedule` | `schedule`: 1-10 `tasks:{label,start,end,group?,status?,progress?,owner?}`, 0-6 `milestones:{label,date,task?}`, optional `start`, `end`, `scale` (`week`, `month`, `quarter`), `today`, `legend`, `words` |
| `flow/milestones` | `milestones`: 2-8 `events:{id?,date,label,detail?,emphasis?}` in the order of their dates, `spacing` `equal` or `proportional` |
| `matrix/checks` | `checks`: 2-5 `columns:{label,highlight?}`, 2-8 `rows:{label,cells}` with one cell per column, optional `corner_label`, `legend`, `note`, `words` |
| `matrix/quadrant` | `quadrant`: `x_axis` and `y_axis:{label,low?,high?}`, 1-8 `items:{label,x,y,detail?,emphasis?}`, optional four `quadrants` and `highlight` |
| `matrix/swot` | `swot`: exactly four `panels:{heading?,points,emphasis?}` with 1-4 points each, optional two `columns` and two `rows` |
| `contrast/pros-cons` | `pros_cons`: 1-6 `pros` and 1-6 `cons`, optional `pros_label`, `cons_label`, `verdict` |
| `list/checklist` | `checklist`: 2-8 `items:{label,detail?,status?,owner?,due?}`, optional `legend`, `words` |
| `layer/stack` | `stack`: 2-6 `layers:{label,detail?,items?,emphasis?,icon?}` from the top, optional `side:{label,items?,position?,emphasis?}` |
| `tree/org-chart` | `org_chart`: 2-15 `nodes:{id,parent?,name,role?,emphasis?,assistant?}` in at most four levels |
| `list/code` | `code`: `code` of at most 18 lines and 80 columns, optional `language`, `caption`, `style` (`code`, `terminal`), `line_numbers`, 0-4 `highlight:{from,to}`, 0-4 `callouts:{line,text}` |

What they have in common:

- **One accent.** Where an entry has `emphasis` (a column `highlight`) it alone
  has the accent color and the rest steps back; without one the accent marks
  what the preset is about. Marks and statuses differ in shape as well as in
  color.
- **Words of their own.** A legend, `Owner` and `Due`, `Today`, `Pros` and
  `Cons` and the four headings of a SWOT are written in the language of the
  part's own text: Japanese where its title or most of its texts are Japanese,
  otherwise English. `words`, `pros_label`, `cons_label` or your own headings
  replace them. `legend:false` leaves the legend out.
- **Whole words.** Japanese has no spaces, so a full line often ends in the
  middle of a word. Where that can be avoided a figure makes the frame of the
  text a little narrower, gives a long name a wider box or column, or sets its
  text smaller: by a fifth at most, or down to 18px where it is above 22px. It
  adds no line breaks: the text stays as you wrote it.
- **Dates.** A day is `YYYY-MM-DD` and shown as `15 May` or `5月15日`.
  `flow/milestones` adds the year to its first date and wherever it changes; a
  schedule names the years above its columns. No date is assumed: `today` is a
  line only where it is given, and no task has a date that you did not write.
- **Refusals.** What does not fit is reported before anything is drawn: which
  text or which list it is, the size at which it was measured, what its place
  holds at that size and what would change it. Too many entries name how many
  fit. In guided creation it is a `PART_TEXT_OVERFLOW` with the `path` of the
  text (`/data/rows/3/label`), and the sizes in the message are those to which
  the context raises the text.

How much a figure holds depends on the size of its text. With typical short
texts the frame of a guided slide takes at 24px (`authoring.context:
"projection"`) about 7 tasks, or 5 with groups; 8 events; 6 rows of marks; 7
items of a quadrant, or 5 with a detail; 2 points in each field of a SWOT; 6
pros and cons of one line, or 3 of two; 7 items of a checklist, or 4 with a
detail; 5 layers, or 4 with a detail below the name; 3 levels of an organization
chart with roles; and 10 lines of code. At 16px (`reading`) nearly everything
fits up to the limits in the table.

`gantt-chart/schedule` draws tasks from their first to their last day. Without
`start` and `end` the axis covers all tasks and milestones; without `scale` it
has the shortest periods that give at most 14 columns (at most 24 are allowed).
Weeks begin on Monday, and a quarter is named by its months, since `Q1` differs
between organizations. Tasks with the same `group` (at most four groups) stand
under that heading. `status` is `planned` (the default, an outline), `active`
(filled; `progress` from 0 to 1 fills a part of the bar), `done` (grey with a
tick) or `late` (red with an exclamation mark; `progress` as well). A milestone
stands above the tasks with a dashed line down through their rows, or, with
`task` set to the label of a task, in the row of that task.

`flow/milestones` sets the events alternately above and below one axis. With
`equal` spacing `date` may be any short text (`Q3`, `Spring`); with
`proportional` every date must be a day or a month (`2027-04`), and dates that
leave an event too little room are refused. The description says which of the
two the distances mean.

`matrix/checks` draws `yes` as a filled disc with a tick, `partial` as a half
filled ring, `no` as a cross and `na` as a dash; any other text of up to 12
characters, such as a price, is shown as it is. `Yes` or `N/A` is refused, not
shown as a word. `matrix/quadrant` numbers its items and lists them beside the
plot. `x` and `y` run from 0 to 1, and two items whose markers would cover each
other are refused with the distance they need. `matrix/swot` without headings, or
with the four usual ones written out, is a SWOT with the letters S, W, O and T,
whose columns are named helpful and harmful and whose rows internal and external;
with four headings of your own it is any other frame of two by two texts, and
`columns` and `rows` name its axes.
`contrast/pros-cons` sets what speaks for one option against what speaks against
it. The two lists need not be equally long, and `verdict` adds a closing band.

`list/checklist` marks an item as `open` (the default), `done`, `blocked` or
`na`. `due` is a day or a short text such as `Week 3`. `layer/stack` draws the
first layer at the top. A layer without `items` shows its `detail` in their
place, and `side` is a pillar as high as all layers for what cuts across them.
`tree/org-chart` needs exactly one node without `parent`. `assistant` places up
to two nodes beside the top box. Boxes with nobody below them stand side by side
where the width allows it and otherwise in a stack under their lead. The lines
are connectors that stay attached to the boxes. `list/code` keeps the text as
text, in Consolas (MS Gothic for characters it lacks), at an exact line distance
that guided creation does not change. A full-width character counts as two
columns and a tab goes to the next multiple of four. In a `terminal` the lines
that begin with a prompt (`$ `, `> `, `PS C:\> `) are strong and the output
steps back; `callouts` stand beside the block, or below it where the lines need
the width.

In guided creation a date and a position are claims like a number: `today`,
`start`, `end` and `date` of a schedule, `date` of an event, `due` of a checklist
item and `x` and `y` of a quadrant item need a `numbers` entry with their path
and their value (`{"path":"/data/tasks/0/start","value":"2027-04-01","evidence_id":"E1"}`).
A text that is not a day or a month, such as `Q3`, needs none.

Six non-card presets share the native-frame and fixed-font validation path:

| Preset | Data |
| --- | --- |
| `flow/open-steps` | `open_steps`: 2-5 `steps:{id?,label,detail?}`, optional `accent`; one horizontal milestone axis |
| `vertical-flow/rail` | `rail_steps`: the same step fields, 2-5 items; one vertical rail with explanations on the right |
| `flow/roadmap` | `roadmap`: 2-4 `phases:{period,label,detail?,points?,outcome?}`, optional `accent`; at most four short points per phase |
| `list-horizontal/icon-columns` | `icon_columns`: 2-4 `items:{label,detail?,icon?,accent?}` grouped by whitespace |
| `list-horizontal/fact-columns` | `fact_columns`: 2-6 `items:{value,label,unit?,detail?,qualifier?}`, optional `columns` 2-3 and `accent`; at most two rows |
| `list-horizontal/image-columns` | `image_columns`: 2-4 `items:{image,label,detail?,caption?}` with required approved `GraphIcon` images kept in full |

Headings/body text remain 18/16px; milestone numbers and qualifiers are 14px,
fact values 44px and units 22px. These presets never shrink typography or crop
images to hide overflow. Labels allow 48 Unicode scalars; step/roadmap/image
details allow 160, icon details 200, fact qualifiers 100 and image captions 80.
Roadmap periods are one-line text up to 24 scalars; phase points allow 80 each
and outcomes 64. Fact values/units are one-line verbatim text up to 24/12
scalars. Values, denominators and conditions must come from supplied evidence;
fact items never encode magnitude by area or length. Roadmap phases have equal
categorical spacing, not a proportional time axis. Omit `layout.fit` when
layout guidance returns `fit:"native"`; that advice describes native-size
rendering and is not a `PartLayout.fit` enum value. Legacy IDs are unchanged.
`node tools/briefing-demo.mjs <new-empty-directory> --editorial` creates a
12-page synthetic before/after comparison, verifies every page, reopens its
editable parts and checks update/Undo without overwriting an existing deck.

MCP `find_icons({query?,library?,category?,offset?,limit?,detail?})` searches the installed
Lucide React library (ISC) and the catalog of the [cloud icons](authoring/cloud-icons.md), or the one
`library` that is named: `lucide`, `azure`, `aws` or `gcp`. Icon fields of parts, graphs and
composed slides and the operation `add_picture` take the `name` of a hit [as it is](#icons-by-name).
The answer is `{total,found,icons,next_offset,libraries,cloud?,categories?}`: Lucide hits come first,
`found` counts the hits of each library, `libraries` has the version or the vendor notice of those
that are shown, and `cloud` says whether the pack is installed (`configured`). A Lucide icon has
`{name,library,categories,tags}`, a cloud icon `{name,library,title,kind,categories,aliases}`, where
`name` is its ID; `detail:"full"` adds all tags, and source, hash and size of cloud icons, and gives all
hits at once unless `limit` is given. No downloads
occur; the tool fails clearly when the host lacks `lucide-react`, `react` and
`react-dom`, unless a cloud library is named. `tools/briefing-demo.mjs` builds a seven-page synthetic example
through the official MCP SDK and verifies preflight, preview, native reopen
and update/Undo byte identity.

Search normalizes PascalCase, kebab-case, snake_case and whitespace. About 80
concepts of business and technical slides, such as `security`, `cost`,
`approval` or `migration`, lead to chosen icons, in English and in Japanese
(`セキュリティ`, `コスト削減`). All query words must match; where no icon fits all
of them, the concepts among them give their best icons in turn. Exact normalized
names rank before the icons chosen for a concept, name words/prefixes and
metadata words/prefixes; within a rank, plain names come before compound ones.
Internal substring matches are not used. Actual
installed module aliases are accepted as names (`History` resolves to
`RotateCcwClock`, `Fingerprint` to `FingerprintPattern` in the pinned library).
Responses use canonical names; aliases do not duplicate the icon catalog.

`apply_operations({document,expected_revision,expected_hash,operations})` accepts
1-128 strict typed operations across existing slides, including mixed managed
parts, graphs and ordinary element edits. Managed variants use the same
`parts::state::change_in_deck` helper as individual insertion/update calls,
updating native-editable objects and their `PartInstance` together in the
batch's working deck/metadata. They do not create a new document or perform
full document verification for every item. The input document is verified,
each intermediate scene is preflighted, and the final commit still passes
document transaction/native preservation guards.

A changed batch produces one revision and one inverse Undo receipt; failure,
including an invalid final specification, leaves the original document and
history unchanged. A no-op adds no history. The document may contain at most
128 metadata parts TOTAL, including managed graphs, in every capacity profile;
this is not an allowance per batch or per slide. All other scene, document,
wire, archive and history caps still apply together. No automatic fallback to
unmanaged groups occurs on failure or timeout. The call does not render a live
preview or require a preview candidate. Batching avoids per-item requests,
not validation or transport costs; no measured speedup is claimed for this
workflow. Raw JSON Patch `transaction` remains a separate API.

Every operation has `op` and `slide_id`, plus the following fields:

| `op` | Payload | Behavior |
| --- | --- | --- |
| `add_elements` | `elements` | Append 1-128 complete typed `Element` roots with final content, geometry and supported formatting; normal scene budgets still apply. A chart without `options.style` gets the [look of new charts](authoring/chart-look.md), and a table without cells of its own the [look of composed tables](#the-look-of-new-tables) |
| `add_part` | `id`, `spec: PartSpec` | Insert editable objects and managed metadata; use `spec.layout` for final placement |
| `update_part` | `id`, `spec: PartSpec` | Replace a current managed part's specification and rendering atomically; an unchanged specification changes nothing, a new `layout` gives the part another size, and stale metadata rejects |
| `add_graph` | `id`, `spec: GraphSpec`, optional `layout: PartLayout \| null` | Insert a managed `diagram/custom` part with the requested placement; a visible title band (`layout.show_title` and `GraphSpec.show_title` both true) needs a nonempty `spec.title` |
| `update_graph` | `id`, `spec: GraphSpec` | Regenerate a current managed graph, preserving its existing `PartLayout`; a `layout` field is not accepted, and a blank title cannot newly introduce an empty band |
| `set_frame` | `id`, `frame` | Set geometry without changing font or stroke sizes. A managed part that only moves stays current; for another size send `update_part` with a new `layout` |
| `set_text_style` | `ids`, `style` | Overlay a nonempty partial `RunStyle` on 1-128 distinct text/shape targets, their defaults and existing runs; retain unspecified run and paragraph attributes |
| `set_surface` | `ids`, `surface` | Overlay supplied fill/outline/opacity/gradient on 1-128 rect/shape/polygon targets without changing rich text; outlines require shape/polygon |
| `set_effects` | `ids`, `effects` | Overlay supplied shadow/glow/soft-edge/reflection on 1-128 visual targets without changing rich text |
| `set_text_padding` | `ids`, required `padding` | Set explicit inner padding, or `null` for legacy defaults; retains frames/font sizes and detaches inheritance when changed |
| `set_rich_text` | `id`, `paragraphs` | Replace ordinary text from one rich source; derive canonical text without accepting a second body |
| `compose_slide` | `id`, `spec: CompositionSpec` | Populate an empty slide, also of an opened file, with shared page styling and coordinate-free content; retains managed parts/graphs |
| `set_slide_background` | `color` | Set RGB/theme color and disable background inheritance |
| `set_connector` | `id`, `connector`, optional `frame` | Replace all connector settings, optionally changing its frame |
| `set_picture_crop` | `id`, `crop` | Replace a picture's crop |
| `set_hyperlink` | `id`, required `link` | Set a validated text/shape URL; explicit `null` clears it, an absent field is an error |
| `set_shape_adjustment` | `id`, `adjustment` | Set one named adjustment of a preset shape; not arbitrary DrawingML formulas |
| `add_picture` | `id`, `base64`, `mime_type`, `alt`, optional `frame`, `crop` | Decode PNG/JPEG and insert at the supplied frame/crop in the same transaction; without `frame` the picture stands where `create_picture` has it on a page of this size |
| `update_chart` | `id`, optional `kind`, `categories`, `series`, `options`, `replace_options`, `frame` | Update an existing native `Element::Chart` in place without rebuilding the slide; omitted fields are preserved (`options` merges non-empty fields unless `replace_options: true` resets/replaces `options`) and `chartEx` rules are re-validated. The [look](authoring/chart-look.md) of the chart stays; a highlight that the chart can no longer have is dropped and reported as `CHART_HIGHLIGHT_DROPPED` in core `render_warnings` and SDK/MCP `renderWarnings`. So are the settings that a new `kind` cannot have, as `CHART_SETTINGS_LEFT_OUT` |
| `remove_elements` | `ids` | Remove 1-128 distinct top-level elements on one slide, cleaning up managed part metadata, source bindings and review metadata. The children of a removed group and the connectors attached to a removed element go with it and are reported, not silent |

`update_chart` replaces `categories` and `series` as whole lists and merges
`options` field by field, so a value that was set (for example
`primary_axis.min`) is cleared only with `replace_options: true` plus the
options to keep. That call still keeps the text size and text color of the
chart's look. `reverse: false` turns an axis back without it, and where a
call with `replace_options: true` says nothing about `reverse`, horizontal bars
begin at the top. A document says `reverse: false` for horizontal bars that begin
at the bottom. A series without `color` keeps the color of the series that stood
at its place. Labels and axis settings that the look had chosen by itself follow
a new kind or new data. Settings of the author stay where the new kind can have
them. The others are left out: an axis of a chart that becomes a pie, the
trendlines of one that becomes a stack, the sizes of bubbles, and the limits of
an axis that showed shares and now shows amounts. One `CHART_SETTINGS_LEFT_OUT`
in `renderWarnings` names them, such as `primary_axis.max` or
`series[0].trendline`. A setting that the same call names and the new kind cannot
have is refused. A raw transaction that changes the `kind` of a chart leaves out
the same settings, without a notice. It does not tell which settings somebody wrote
together with the new kind, so those that the kind cannot have go too, and so does a
former limit of an axis of shares that is written again. The answer of `update_chart` lists the colors
and the style of that chart in `charts`. Any data or style change marks source bindings on the chart
stale. On an imported presentation, a data or style change rewrites the chart part
and its embedded workbook together, and only when both match what AISlide
generates for the current chart; custom chart XML, custom workbook content and
chart/`chartEx` conversion are rejected rather than dropped.

`remove_elements` removes more than it is asked to when other elements depend on
a target. The transaction result carries `removed:[{slide_id,requested,cascaded}]`,
one entry per operation and omitted when nothing was removed: `requested` repeats
the IDs supplied and `cascaded` lists every other removed ID in document order.
SDK `session.removedElements` and the answer of MCP `apply_operations` expose it as `removedElements:{revision,hash,status,removed}`. Status
is `complete` or `unavailable`; later accepted edits and Undo/Redo clear the
snapshot. Undo restores the whole batch, including the cascaded elements.

#### The Look Of New Tables

A table on the slide itself that `add_elements` adds without `format.cells` gets
the look of the tables that `compose_slide` makes: columns as wide as their
content asks, amounts at the right edge with their header, the first column in
bold, and words in the middle of their row with 12 px beside them, and more at the
right of a text whose lines end better so. The frame,
the font size and every track or merge that the call sets stay as they are, and
rows share the height of the frame so that each has room for its text. A table
that has room for its text only without this look stays plain, and so does a
table with a cell of its own, such as `cells:[{row:0,column:0,style:{}}]`.
`create_object` gives its table the same look. A table in a group, a raw
`transaction`, `new_document` and an opened presentation keep what they say.

An edit, another typeface or another size can put a number or a short word of
such a table on a second line, or leave a row too low for its text. The other
columns and rows then give it room, and the more one has to spare, the more it
gives. The width and the height of the table stay. An edit that sets the columns or
the rows itself is taken as it is.

Table parts (`matrix/labeled`) record `TableHeaders::Both`
automatically on creation, and the tables of a report and of `compose_slide`
`TableHeaders::FirstRow`. Parts carry any existing `table_headers` setting (including
explicit `set_table_headers` overrides) to the regenerated table slot on
`update_part`. When `update_part`, `update_graph` or `apply_slide_revision`
cannot rehome a child `table_headers` or `accessibility` setting (for example,
replacing a table preset with a non-table preset or removing a diagram node),
the transaction result carries
`dropped_review:[{slide_id,part_id,element_id,kind,reason}]` (omitted when
empty), surfaced as `session.droppedReview` in the SDK and
`droppedReview:{revision,hash,status,dropped}` on MCP part/graph/revision
mutations. Later accepted edits and Undo/Redo clear the snapshot.

The elements of a `diagram/custom` part are named `{part}.graph-{role}-{id}` after its nodes, edges and groups, and keep their names while
the words, sizes or places change ([Accessibility Of Managed Parts](authoring/README.md#accessibility-of-managed-parts)). An update that
gives a label the ID of another node, edge or group says so in `render_warnings` (`GRAPH_IDS_RENUMBERED`). The elements of the
[lists whose entries have IDs](#ids-of-the-entries-of-a-list) are named `{part}.{entry}.{role}`. The children of other parts have a digest of
the definition in their names, which changes with it.

`Frame` is `{x,y,width,height}`: finite nonnegative coordinates, positive
dimensions, each bounded by 4096 scene pixels, with final page/group bounds
also enforced. The frame of a turned object is the one that it has upright, and
its coordinates may be negative where the object itself lies on the page. Nested
target coordinates are parent-local. Resizing a group
normalizes child geometry and its view dimensions recursively, but leaves
fonts and strokes unchanged. A `transaction` that changes the frame of a group
and not its view, as dragging its corner in Studio does, scales everything in it
instead, like `resize` of `edit_selection`; where a text would become too small
or the file protects it, the frames alone change. In what is scaled, frames
and paddings take the factor of each side, and text sizes, lines, indents, tab
stops and exact spacing the smaller of the two, as with
[`scale` of a page](#page-size). A line gets no wider than 20 px, and a connector
no thinner than 0.5 px. Managed parts keep their view.
Absolute table column/row tracks scale
proportionally; relative tracks retain their proportions. Text-frame edits
detach layout inheritance. Locked/hidden targets or traversed parent groups
reject, as do locked/hidden descendants encountered during group resizing.
Geometry edits can make managed part metadata stale; use `updatePart` for
semantic regeneration of a current part, not to overwrite stale manual edits.

`ConnectorSettings` requires `{color,stroke_width,arrow}` and optionally
`flip_v`, `start`, `end`, `routing`. It is a **replacement**, not a partial
overlay: omitted endpoints/routing clear their previous values and omitted
`flip_v` becomes false. Existing visual properties remain unchanged. The
existing connection/routing representability checks still apply.
`set_text_style`, `set_surface` and `set_effects` are partial-style APIs.
`surface` accepts `{fill?,stroke?,stroke_width?,opacity?,gradient?}`;
`effects` accepts `{shadow?,glow?,soft_edge?,reflection?}`. Omitted properties
are preserved; explicit `null` clears opacity, gradient or an effect. A new
`fill` without a `gradient` takes the place of the gradient that a shape has,
because a gradient begins with the color of the fill. A supplied
gradient/effect is a complete typed value, not a nested property merge. Empty
patches reject. These updates retain text runs, geometry, z-order and reading
order, so appearance changes do not require deleting and re-adding a shape.
In an opened presentation, a text keeps taking what the style does not name
from its layout and master (see "Inherited Text Styles").

`apply_format` / `session.applyFormat` remains the compatible-object format
painter. A text snapshot applies its supplied run style across all target text,
which can unify mixed formatting. Such changes return
`FORMAT_PAINTER_RUNS_UNIFIED` in core `render_warnings` and SDK/MCP
`renderWarnings`. To replace only appearance with this API, use
`{kind:"filled",surface,effects}`; it also accepts text-bearing shapes and leaves
their rich text unchanged.

`edit_table` / `session.editTable` applies typed table operations atomically.
`{op:"update_format",format:{column_widths:{unit:"relative",values:[2,1,1]}}}`
changes only column widths: omitted row heights, cell styles and merges remain.
A supplied `merges` array replaces that whole array. A nonempty `cells` array
updates only the listed cells, and in each of them only the supplied style
properties, including the fields inside `text_style` and `text_format`; `null`
clears a property. `[]` clears all merges or all cell styles.
Explicit `null` on `column_widths` or `row_heights` restores equal tracks;
`{format:{}}` is a no-op. `set_cell_style` applies the same partial update to
one cell. `replace_cell_style` replaces one cell's whole style and
`{op:"replace_format",format:{...}}` the whole format; properties they omit are
cleared, and each cell that loses an explicit property is reported as
`TABLE_STYLE_CLEARED` in core `render_warnings` and SDK/MCP `renderWarnings`.
Grid, merge, native-preservation and Undo guards remain enforced.

A new row looks like the row above it, and a new column like the column on its
left: its cells take the fill, padding, alignment and text style of that
neighbor, not its words. Behind the header the new row looks like the first row
below it, behind the first column the new column like the second, and in the
first place like the row or column that was there.

These operations name the rows, columns and cells that they change, so every
other cell keeps its look, whatever the words are afterwards. A `transaction`
that replaces only the `rows` of a table with cell styles names none. There the
words tell which row or column is new or missing, and the styles follow them.

On a table opened from PPTX, `insert_row`, `remove_row`, `insert_column` and
`remove_column` are saved as a local edit of the table XML when that row or
column change is the table's only content change since the file was opened. The
remaining `a:tr`, `a:gridCol` and `a:tc` elements stay in place, with row
heights, column widths and the default fill and text color that depend on a
row's position updated, so the remaining rows and columns keep their PowerPoint
`a16:rowId` / `a16:colId`. An added row or column is written without an ID, as
in a table AISlide generates. The document records the resulting grid, not the
index an operation named, so rows and columns are recognized by their cell text
and cell style: of identical adjacent rows or columns the leading ones keep
their IDs. Removing either of two identical rows keeps the first row's ID, and
a copy inserted beside its twin is the one without an ID. A local edit never
repeats or reorders an ID or moves one to a row or column with other content.
Any other change of the grid size (the table has merged cells, rows and columns
both changed, or the text, style or font size of remaining cells changed as
well) writes the whole table anew from the document, and no ID is kept. An edit
that leaves the grid size unchanged patches cells in place and keeps every ID
where it is. A table whose XML formatting the document does not represent
rejects a change of its grid size and names the first differing XML path.

Two things do not count there, because they stay with their cells: what
PowerPoint has given only words, such as a strikethrough, a link or the mark of a
Japanese keyboard, and a theme color with a change of its own, such as a tint.
They go to the place that the cell has after the edit, also where rows change
places, or where one goes and another comes so that the grid keeps its size. A row
is known by its words, and some of them can change with the same edit or later: it
is enough that it keeps its name, which is what it begins with, or more than half of
its words. The same goes for a column and its heading. A cell color can stay at its
place, as in a table where every other row has one. Where words have a strikethrough
or the like, the rows and columns that stay keep their IDs with every edit. An edit
is rejected where nothing tells to which row or column it belongs: when the file has
a strikethrough in only one of two rows that look the same, and one of the two goes,
or when nothing is left of the words in the row with the strikethrough and a new row
comes beside it. The first case also covers two rows of one color, where the file has
a tint of the theme in one of them and the same color as plain RGB in the other. Give
one of the two other words in the first case, change the words
and the rows one after the other in the second, and export and open the presentation
again in between. In a document that an earlier version made these things stay at
their place in a grid of the same size, whatever its cells say then: open the PPTX
again before you change the order of its rows.

Partial style updates do not bypass native text guards. Imported rich text can
reject frame-default style changes even when the same partial update works on
authored text; use the supported rich-range/paragraph APIs where appropriate.
Partial inherited native transforms and other unsafe updates still reject.
Shape adjustments are `{name,value}` with the names of ECMA-376 for the preset, for
example `adj1` and `adj2` for the tip of a callout or for the shaft and the head of
an arrow. `object_catalog` (MCP `authoring_capabilities` with `topic:"shapes"`) lists the names and the standard values of each shape. A
value is an integer from -10000000 to 10000000 (0-50000 for `roundRect`, 0-100000
for `triangle`, not negative for `chevron`, and at least 1 for `hf` and `vf`); a form
stops at what it can show.
`set_shape_adjustment` sets one and leaves the others. An opened file keeps
adjustments that are formulas; the shape is then shown in its standard proportions,
and a `roundRect`, `chevron` or `triangle` with one is retained as raw XML.
Previews, PDF and the Studio draw every preset, and the picture
masks, from the definitions of ECMA-376 for the size of the frame: `roundRect` has
circular corners whose radius is `adj` (16667 when omitted) per 100000 of the
shorter side, and the tip of a callout lies outside the frame. Only the brightness
of the lid of a `can` is an estimate.

SDK: `session.applyOperations(operations,options?)`,
`addElements(slideId,elements,options?)`,
`setFrames(slideId,[{id,frame}],options?)`,
`setTextStyle(slideId,{ids,style},options?)`,
`setSlideBackground(slideId,color,options?)`,
`setConnector(slideId,{id,connector,frame?},options?)`,
`setPictureCrop(slideId,{id,crop},options?)`,
`setHyperlink(slideId,{id,link},options?)`,
`setShapeAdjustment(slideId,{id,adjustment},options?)`, and
`addPicture(slideId,{id,base64,mime_type,alt,frame?,crop?},options?)`.
`AuthoringOptions` accepts `expectedRevision`, `expectedHash` and `signal`;
omitted guards use the session's current revision/hash. Existing session busy,
late-cancellation and bounded-history rules apply. `setFrames` sends one batch
of `set_frame` operations, not separate requests.

MCP `apply_operations` substitutes `deck_id` for `document` and requires
`expected_revision`, `expected_hash` and `operations`. It is the only MCP way to
these operations: none of them is a tool of its own ([Removed Tools](#removed-tools)).
Its answer has `{deck_id,revision,hash,can_undo}`, for each slide that
`compose_slide` made the IDs of its elements, which the core gives
(`composed:[{slide_id,element_ids}]`), and what the core said about the edit
(`renderWarnings`, `graphDiagnostics`, `removedElements`, `droppedReview`, `charts`).
Complete elements are preferred over inserting
factory defaults and patching every field. Batch first, then preview/preflight
explicitly selected pages.

`add_picture` accepts `fit:"contain" | "cover" | "stretch"`. Omitted `fit` keeps the previous stretch behavior. Contain centers the cropped source within the requested frame and may reduce its final width or height. Cover retains the frame and adds centered cropping within the already-visible source region. Without a frame, fitting uses the normal picture factory frame. Crop, geometry, byte, native-preservation and Undo validation still apply. Source pixels are never resized or rewritten. Core `inspect_raster({base64,mime_type})` exposes the existing bounded decoder's pixel dimensions, SHA-256 and byte length without rendering or document mutation.

The same batch also accepts `update_notes{slide_id,notes}`, `set_table_headers{slide_id,element_id,policy}`, and `set_accessibility{slide_id,element_id,metadata}`. These use the validation of the dedicated core review operations. Place each metadata operation after its target exists, including later in a batch that inserts that target. Notes are limited to 8000 Unicode scalars; incompatible existing rich notes fail rather than being flattened. `metadata` is a typed accessibility object or explicit `null`. Table policies remain `unknown`, `none`, `first_row`, `first_column`, or `both`. Invalid targets, native loss, capacity violations and stale guards reject the whole batch; changed batches have one Undo and unchanged batches have none.

For reusable parts/graphs, prefer managed `add_part` / `add_graph` to unmanaged
groups, with several of them in one batch. SDK callers
use the existing `session.applyOperations`; no new batch method is needed.
The existing SDK `AuthoringOperation` union includes these members (shown as
a documentation-local subset, not a new SDK export):

```ts
type ManagedAuthoringOperation =
	| { op: 'add_part'; slide_id: string; id: string; spec: PartSpec }
	| { op: 'update_part'; slide_id: string; id: string; spec: PartSpec }
	| { op: 'add_graph'; slide_id: string; id: string; spec: GraphSpec; layout?: PartLayout | null }
	| { op: 'update_graph'; slide_id: string; id: string; spec: GraphSpec };
```

Supply `PartSpec.layout` or the batch graph's top-level `layout` before
insertion so the part fitter handles geometry and text, instead of blindly
scaling a completed group's frame/fonts afterward. Generic child edits may
make metadata stale and block later semantic updates, even later in the same
batch; that rejection rolls back the entire batch.

`create_part` / `create_graph` return structured ordinary groups, not managed
instances. Passing those outputs to `add_elements` / `session.addElements`
remains an EXPLICIT UNMANAGED choice only, not the recommended reuse path or
an automatic timeout workaround. See the [managed MCP acceptance sequence](authoring/README.md#managed-batch-mcp-acceptance).

### Managed Timeouts And Progress

MCP clients should serialize core-backed AISlide calls for one deck, including previews and inspections; the server keeps overlapping calls in order instead of failing them. Independent calls can be sent together: calls for different decks, catalog and guide lookups, and validations of separate inputs. Calls that name the same deck run one at a time in arrival order: a call that arrives while another holds the deck waits for it, up to `--busy-timeout-ms` (default 30000, at most 300000; `0` disables waiting) and behind at most 32 waiting calls. `import_slides` also holds its source deck, and the asset registry tools (`register_assets`, `prepare_assets`, `close_asset`) take turns among themselves. `get_document` and `get_deck_summary` read server state without a deck lock or a core request, so they answer during other work; while another call holds a deck, its summary carries `busy:true`, `active_tool` and `queued_calls`, and `get_deck_summary` without a `deck_id` reports `mutation_in_progress` while a state-changing call is running or a deck or source is being added. A call does not wait for work on another deck. The bridge retains separate bounded editing, chart-preview and recovery lanes internally; ordinary presentation reads/writes share the editing lane. One core process runs per request. The editing lane runs as many of them at once as `--core-concurrency` says: `auto` (the default) is half of the processors and four at most, an integer from 1 to 8 sets the number, and `1` runs one request at a time. The two other lanes run one request each. Calls for different decks, calls that name no deck and the independent requests of one call (the check of a guided input and its comparison with a plan) therefore run side by side, while the calls for one deck keep their order. A call is not refused because of its own request: a request that cannot start at once takes its place in the queue when it arrives, so a call that arrives later does not overtake it, and the time it waits for the requests its own call already has in the lane does not count against the timeout; a server that does not wait refuses it only if it has not started once they have ended. The two requests of one call therefore run one after the other when the lane has no room for both (one place, a request that takes the whole lane, places held by other calls). When one of the two fails, the other is cancelled, and the call returns the error once both have left the core: a failed call holds no place in the lane when the next call arrives. A cancelled request keeps its place until its process has ended; sending the kill does not free it. A request above 16 MiB and a `generate`, `text_assist` or `segment_image` request take the whole lane, so that the largest payloads and the requests that wait for a model never run together. Requests below that size do run side by side, and a core process holds several times its request: measured, up to 207 MiB for a request of 12.8 MiB that opens a PPTX. A direct bridge caller gets `Core is busy` for a request beyond what its lane runs; the bridge runs one request per lane unless `coreConcurrency(n)` of `tools/core-client.mjs` sets another number. The number can be set only while no request runs or waits for its place: a waiting request was counted against the lane as it was, and one that has to run alone would otherwise share the widened lane. The MCP server instead lets each core request wait its turn for the lane, in arrival order and under the same timeout. A request that waits does not keep its encoded form: the bridge encodes it again when its turn comes, so the waiting requests add no payloads to the memory in use. [Build profile and measured speed](implementation.md#build-profile-and-measured-speed) has the timings and the memory measured for the server and its core processes. A call whose wait ends without its turn returns an error whose text is JSON `{code:"busy",retryable:true,scope,deck_id?,revision?,hash?,active_tool,queued_count,message}`: `scope` is `deck:<id>`, `assets` or `core:<lane>`, and `revision`/`hash` are the current values of the deck the call named, which is what to inspect before retrying an edit. A call refused at its deck has changed nothing. There is no automatic retry or revision rebase: a mutation whose `expected_revision` became stale while it waited rejects with `Revision conflict`. Use a bounded `apply_operations` plan instead of one call per object. No unbounded queue or new permission is added.

After SDK input validation, MCP handlers return optional `_meta.aislide_timing` with `handler_elapsed_ms`, attempted `core_calls`, and summed `core_roundtrip_ms`. Round trips include request encoding, subprocess startup/execution and response parsing, including failed calls; they are not pure Rust CPU time. Summary-only reads report zero core calls. Timing records are isolated per asynchronous request, contain no input/document text, and are omitted if the optional bytes would exceed the existing response budget. Handler time excludes SDK prevalidation and all host/model/service wait; correlate with host events rather than subtracting it and calling the remainder inference time. Handler time includes the time a call waited for its deck or for the core; that wait is not reported separately, and `core_roundtrip_ms` starts once the request has the core. Requests of one call that ran side by side each count in full, so `core_roundtrip_ms` can exceed `handler_elapsed_ms`.

The Node core bridge retains a 20-second budget for small ordinary requests.
Let U be the maximum of rounded-up slide count / 8, nested element count / 256,
and encoded request bytes / 1 MiB. The scan is bounded to 256 slides and 8192
elements. For U > 1, the document budget is `min(180, 20 + U * 10)` seconds.
The base is the maximum of that budget, 120 seconds for requests **greater
than 4 MiB** or recovery verification/preparation, and the operation minimum:
60 seconds for `open_presentation`, or
`60 + 5 * (selectedPages - 1)` for `preview_presentation` (1-8 pages).
Composite `preview_slide_revision` and `prepare_delivery` receive at least
120 seconds because they perform additional rendering/export work.
For example, a 42-slide/1344-element document gets 80 seconds for ordinary
work and 95 seconds for an eight-page preview. These limits cover bridge
execution; timeout messages separately report measured elapsed time,
including serialization and process-exit delay. Read-only timeouts report
interrupted reads rather than an uncommitted edit.
For `apply_operations`, N counts only top-level
`add_part`, `update_part`, `add_graph`, `update_graph` and `set_accessibility`
entries, not graph nodes or child elements. Valid batches contain at most 128
operations. Individual core `insert_part`, `update_part`, `insert_graph`,
`update_graph`, `apply_graph` and `set_accessibility` count as N=1.

For N>0, the timeout in seconds is `min(300, max(base, 60 + N * 5))`.
For N=0 it remains the base. With the ordinary 20-second base, one managed
operation gets 65 seconds, 21 get 165 seconds, and 128 get 300 seconds.
One managed operation in a request greater than 4 MiB gets 120 seconds.
Existing `generate`, `text_assist` and `segment_image` budgets remain
310 seconds. These are finite execution limits, not latency guarantees,
unlimited execution or a retry loop. Full-document transport remains;
no persistent stateful core or differential protocol is introduced.

MCP mutations, including direct element/frame/note edits and imports, plus
preview/measurement/preflight/accessibility/validation operations optionally
emit standard `notifications/progress`
when `tools/call` params include `_meta.progressToken` (a string or safe
integer, including zero); the handler receives it as `extra._meta`.
`_meta` belongs beside `name` and `arguments`, not inside strict tool
arguments. Cheap metadata-only reads do not start a progress timer.
An initial notification and subsequent notifications on a five-second timer
report elapsed time only. Slow in-flight sends skip ticks. No `total` or
estimated completion percentage is supplied, and messages contain no slide
text, specifications, source data or other private content. Notifications
stop on completion, failure or abort; optional notification failure does not
fail the mutation. No token means no progress notifications. Every notification
repeats the token unchanged, so a token above 1 MiB as JSON gets none either.

SDK `AbortSignal`, session serialization and late-cancellation guards remain.
The MCP client's own overall timeout may need to be at least the server
budget, with transport margin and progress-based timeout reset where
supported. Some clients ignore progress; a heartbeat does not extend the
server's finite budget or guarantee client completion. Inspect current
revision/hash after a client-side timeout before deciding on a new call;
do not blindly retry or downgrade to unmanaged output.

### Visual Authoring Loop

The shared core additionally exposes the following bounded read/preview/apply operations. See [guided authoring](authoring/README.md#visual-review-and-revisions) for limits and the complete MCP workflow.

| Core operation | Inputs besides op | Result |
| --- | --- | --- |
| `preview_presentation` | `document`, optional `options:{page_indices,max_dimension,layout,max_output_bytes,format,overflow,preflight}` | `revision`, `hash`, requested/actual max dimension, quality-reduction flag, ordered page IDs/image coordinates, PNG/JPEG images with base64/size/SHA-256 and renderer warnings; with `preflight:true` also the preflight of the drawn pages |
| `preflight_presentation` | `document`, optional `options:{page_indices,min_font_size,include_inherited,include_preview_notices}` | At most 256 findings with IDs/scopes/bounds/evidence/suggestions (`findings_left_out` counts the rest), and `design_advice`; no mutation |
| `preview_slide_revision` | `document`, `expected_revision`, `expected_hash`, `slide_id`, `edits`, optional `max_dimension` | Base/candidate hashes, before/after previews, affected IDs, stale part/source impact and what the edits have to say (`render_warnings`, `dropped_review`, `diagnostics`); no mutation |
| `apply_slide_revision` | Same base and edits, plus `candidate_hash`, without `max_dimension` | Normal atomic transaction result with one inverse Undo receipt |

Previews use the existing shared static renderer with 2MiB encoded/4MiB wire budgets, 160-1600px edges and 1-8 selected pages. `format` is `png` (default) or `jpeg` (quality 90, lossy). `overflow` is `shrink` (default) or `error`. Only encoded-byte overflow retries at the original size, then floor(75%) and floor(56.25%), minimum 160px, at most three distinct attempts. All pages are retained; other errors do not trigger retry. `requested_max_dimension`, `actual_max_dimension` and `quality_reduced` disclose dimension reduction, accompanied by `PREVIEW_DOWNSCALED`. JPEG selection itself is not a dimension reduction. Strict `overflow:"error"` forbids shrinking. Exhaustion returns suggestions, not partial pages or a promised resolution that will fit. Before/after images reserve 1MiB each. No network fetch, automatic font installation or file write is performed. Stale bindings are reported for inspection; export still rejects them. Diagnostics remain heuristics, not Office parity or full accessibility certification.

`preflight:true` (default `false`) checks the drawn pages in the same request, so
a look at the slides also says what is wrong with them. `preflight` is then the
report that `preflight_presentation` gives for these pages with its default
options. A page that can be drawn and not checked, such as one with more than 1024
visible objects, is shown all the same, and `preflight` is `{unavailable}` with
the reason. The report does not count toward the budgets of the images.

SDK methods: `session.previewPresentation(options?,requestOptions?)`, `preflightPresentation(options?,requestOptions?)`, `previewSlideRevision(slideId,edits,{expectedRevision?,expectedHash?,maxDimension?,signal?})`, and `applySlideRevision(slideId,edits,{expectedRevision,expectedHash,candidateHash,signal?})`. Session reads serialize with writes and reject early/late cancellation. Pure core candidates carry no session authority; callers supply and recheck the base and candidate hashes.

MCP substitutes `deck_id` for `document`. Preview tools return metadata in the first text block and standard MCP `image` blocks; `include_images:false` omits images but still renders. By default (`detail:"summary"` in all tool profiles), `preview_presentation` renders a 640px JPEG contact sheet with a 384KiB image budget and the first eight pages, and adds what the preflight of these pages found in short (below). Explicit options override these defaults; `page_scope` discloses selected/unselected counts. `detail:"full"` restores the core preview defaults. Use `get_deck_summary` for metadata without rendering. `preview_slide_revision` retains only bounded edit instructions under an opaque process-local candidate ID (16 candidates, ten-minute expiry, 128KiB each). `apply_slide_revision` accepts that ID plus the exact base revision/hash rather than replacement edits. Stale/closed-deck candidates release capacity; applied candidates are single-use. No-op applies do not add history. `author_presentation` and `aislide://authoring/workflow` expose the workflow through the official MCP prompt/resource APIs.

The summary answers of `preview_presentation` and `finalize_presentation` carry the
same short form of the report as
`preflight:{errors,warnings,findings,design_advice,more?,next_action?}`. A finding is
`{code,severity,page_index,count,message,suggestion,element_ids,part_ids?}`: all
findings of one rule on one page are one entry with their `count` and at most six
IDs, the errors come first, and those of severity `info` are left out. A piece of
advice keeps its code, pages, elements, message and first suggestion. At most twelve
entries of each list are given, and `more` says how many are left for
`preflight_presentation`, which returns the whole report. The preview takes about
170 ms longer for eight pages with it; `options.preflight:false` leaves it out, and
a delivery without a preflight has none. With `detail:"full"` the preview has no
report unless `options.preflight` is `true`, and then the whole one.

For `preview_presentation`, `preflight_presentation` and
`finalize_presentation`, page selection is nested under `options.page_indices`,
for example `{deck_id,options:{page_indices:[0]}}`. Indices are zero-based.
A top-level `page_indices` is rejected with guidance showing the correct nesting.

Template-owned `SMALL_TEXT` and `FONT_FALLBACK` findings have severity `info`
and are deduplicated by source scope, element and diagnostic before the
256-finding budget is enforced. A report that has no room for more leaves out
the least severe findings, those of the later pages first; `findings_left_out`
counts them. `affected_page_indices` and
`affected_slide_ids` list every affected selected page; `page_index` and
`slide_id` remain the representative first page. Slide-owned findings remain
individual and actionable, even when an element ID matches a template element,
with two exceptions. The `SMALL_TEXT` information about the source line
(`source`) and page number (`page`) that guided creation draws at a fixed 12px
says the same on every guided slide, so each is one finding per element ID and
message with every selected page in `affected_page_indices` and
`affected_slide_ids`. A source line or page number that the author resized is
not part of it and is checked on its own page. The dates, footers and slide
numbers of an opened presentation have the size of its template: where they are
below the floor, one `SMALL_TEXT` finding of severity `info` says so for all
selected pages, with the elements and the bounds of the first one. A consumer that groups findings
by page should read `affected_page_indices`, not only `page_index`. A
slide-number placeholder raises no `FONT_FALLBACK`, whatever font its digits are
drawn in.
Renderer warnings include their optional `scope` for this distinction.
`options.include_inherited` defaults to `true`; `false` omits inherited-only
findings, not collisions involving slide-owned objects or unprojected native
content. This is a diagnostic filter, not a change to document content.

`options.include_preview_notices` defaults to `true`; `false` omits the generic
`CHART_PREVIEW` notice, which says that the preview only comes near a chart, and
leaves every other finding as it was.

`THEME_FONT_UNSET` states that text depends on a theme font slot the template
leaves empty or omits, so PowerPoint chooses its font while the preview draws a
stand-in; see [theme fonts](authoring/fonts.md#theme-fonts-a-template-leaves-empty).
`preflight_presentation` reports it as a warning once per page and message and
lists the text in `element_ids`. Unlike `FONT_FALLBACK`, template-owned text
keeps severity `warning` and is not aggregated across pages; `include_inherited:false`
omits the template's finding. Preview warnings and `prepare_delivery` list the
affected elements once per page; `export_static` keeps the per-element warnings
(and `deny_warnings` counts them).

`SAMPLE_TEXT` warns that a text of a slide still has the words of its layout,
such as `Supporting content`. A presentation shows them like any other text.
Replace them, remove the element, or leave them when they are the words that the
slide is meant to show.

`design_advice` is a list of its own beside `findings`: what a practised author
might change so that the deck is better to look at and easier to follow. Each
piece is `{code,page_indices,slide_ids,element_ids,message,suggestions}`. It has
no severity, because it is neither an error nor a warning: nothing is refused for
it, and a good deck may leave any of it as it is. The pieces about the deck as a
whole come first and are the same whichever pages are selected; the others are
about the selected pages. At most 24 pieces are listed. They go by places, sizes
and words, and cannot tell what a slide means.

| Code | When |
| --- | --- |
| `DECK_WITHOUT_OPENING` | Five or more slides, and the first one is a content slide |
| `DECK_WITHOUT_SECTIONS` | Twelve or more slides without an agenda or a divider |
| `NO_PAGE_NUMBERS` | Ten or more slides, and none shows its number |
| `TEXT_ONLY_RUN` | Three or more slides in a row with nothing but text |
| `SAME_ARRANGEMENT_RUN` | Four or more slides in a row with the same arrangement |
| `TITLE_JUMPS` | A title a little (more than 4px) off the place that it has on most slides |
| `TITLE_SIZES` | More than two sizes among the titles of the content slides |
| `MANY_FONTS` | More than two fonts beside those of the theme |
| `COLORS_OUTSIDE_THEME` | Two or more strong colors that are not in the theme, and are no tint or shade of its colors, on three or more elements outside managed parts, or one such color on six. The words and the cells of a table count, but not a color that nobody sees, as in a cell behind a merged one; not in a deck that was opened from a file |
| `BOXES_WITH_EDGE_LINE` | Two or more boxes with words that have a strong line along their left or top edge, outside managed parts; not in a deck that was opened from a file |
| `BOX_MOSTLY_EMPTY` | Words fill less than 30 percent of the height of every box in a row; boxes lower than a quarter of the page do not count |
| `SLIDE_MOSTLY_EMPTY` | The content, with the lines between its columns, takes less than 35 percent of the height below the title; less than 20 percent where it has 60 or more half-width characters or three or more pictures |
| `SLIDE_CROWDED` | More than 900 half-width characters, which are 450 kanji and kana |
| `SECOND_HEADLINE` | A text of 14 or more half-width characters that is about as large as the title |
| `LONG_TITLE` | A title of three or more lines |
| `TITLE_REPEATED` | A text with the same words as the title |
| `MANY_TEXT_SIZES` | More than six sizes of text outside groups and managed parts |
| `CHART_DRAWN_BY_HAND` | Three or more boxes with one foot or one left edge whose lengths follow the numbers beside them, outside managed parts |
| `NEARLY_ALIGNED` | Boxes of one kind and about one size that miss a common line by 1.5 to 12px; not the texts that `compose_slide` sets in different sizes, or with and without a card |
| `UNEVEN_GAPS` | Three or more such boxes in a row or column with gaps that differ by more than 4px and hold nothing else; texts without a box only where neither their left edges nor their middles are evenly apart. The gaps between the cards of one slot of a composed slide are compared with each other, and so are those between its slots |
| `CLOSE_TO_EDGE` | Words less than 16px from the edge of the page |
| `LINE_ENDS` | A text of two or three lines that divides a katakana word, a Latin word or a number and its unit, or leaves one or two characters for its last line. A word of two characters below a line of up to twelve is no such rest |
| `PICTURE_ENLARGED` | A picture shown at more than 1.5 times its own pixels |
| `WORDS_BEYOND_VEIL` | Words on the picture of a cover, section, statement or closing slide that end more than 32px behind the longest line for which its veil was made, as after an edit in PowerPoint |

Covers, dividers, statements and closing slides are known by their layout, or by
few words of which some are clearly larger than the titles of the other slides.
They end a run, and the rules about empty boxes and slides, titles and the edge of
the page do not look at them.

`SLIDE_TRANSITION` and `SLIDE_ANIMATIONS` are page-level `info` findings (evidence
`document`) for documents opened from an imported package. `SLIDE_TRANSITION` names the
transition a slide shows in a slide show and where it is set: the slide's own `p:transition`,
else its layout's, else its master's, with the source ID and name (a transition without a
visual effect overrides the inherited one and reports nothing unless it auto-advances or
has a sound action; the automatic advance time is included when set). `SLIDE_ANIMATIONS` lists the
slide, layout and master that define animations (a `p:timing` with animation behavior or media
nodes; an empty one is not an animation); how PowerPoint inherits animations is not asserted.
`include_inherited:false` omits the effects a layout or master sets and keeps the slide's own.
They are computed from the origin package for the slides' current layouts, so slides added after
the import report what their layout sets. AISlide neither plays nor edits either element and the
preview omits them. Strip them while importing: `template` of MCP `open_presentation`, `options` of SDK
`importTemplate`, with `strip_transitions` / `strip_animations` (see Selective Template Factory). Documents
AISlide created report neither.

A tab character in left-aligned text is drawn as PowerPoint draws it: the text
behind it starts at the next tab stop of its paragraph (`tabs`) or, without one,
at the next inch (96px) from the start of the text area. `TAB_APPROXIMATION`
(warning) names the element where the place is only approximate: centred,
right-aligned, justified and right-to-left text, centre, right and decimal tab
stops, a table cell, and a chart label, which gets a space. A file that sets
another default distance (`defTabSz`) is drawn with one inch. The exported PPTX
keeps every tab.

A chart draws each label on one line. An authored chart or chart part whose
category, series name or axis title has a line break is refused with the path of
that label, also when a part is updated. An opened presentation may have such a
chart: it is drawn with a space, `CHART_LABEL_LINE_BREAK` (warning) names the
chart and the labels, and an edit may leave them as they are.

A table cell that is smaller than its own padding has no room for its text.
`TEXT_OVERFLOW` names the table and the cells, and the other slides are checked,
previewed and delivered as usual.

Default integral chart ticks omit a redundant `.0`. For a chart without
`options.style`, both the Plotters and
explicit-format Cartesian adapters reserve axis space from the actual shaped
tick labels in the selected document font. Explicit number formats remain
explicit; when labels leave insufficient plot space, preview returns an
actionable error identifying `page_index`, scope and chart ID instead of
silently clipping digits. The renderer of a styled chart does not fail there: it
wraps or leaves out labels and reports them as `CHART_LABEL_LAYOUT`. These are AISlide
rendering guarantees, not Office chart-layout parity.

`TEXT_OVERLAP` uses positioned, clipped shaped-glyph metric bounds, including
paragraph/run sizes, padding, alignment, vertical placement and group transforms.
A label at the top of a container no longer makes its entire frame collide with
the contained text. Real label/body intersections still warn. This is not exact
ink intersection; rotated bounds are conservative and warped text uses its
content frame. Text clipped outside the frame of its element is excluded from overlap
checks; it still produces `TEXT_OVERFLOW`, even if the unclipped text would
intersect another element. Native objects retained without an editing projection return
`NATIVE_OBJECT_NOT_PREVIEWED` in preview warnings and preflight findings, rather
than disappearing without a diagnostic. The original XML remains retained.

Missing native objects are aggregated per source part, with the total count,
up to four lexicographically sorted example IDs and an explicit remaining count.
Aggregate findings have no single target (`element_ids` is empty); their source
part and example IDs are reported in the message. Shared layout/master
parts are reported once per selected page batch, at their first affected page,
so these warnings do not multiply by the number of selected slides or exhaust
the 256-finding budget. Design date/footer/slide-number placeholders are
templates, not separately rendered objects, so they are excluded regardless
of slide instances or `p:hf` settings. An unprojected field instance on the slide
itself still produces a warning for that slide part. Hidden objects are also
excluded, and so are the objects of layouts and masters that a slide or a layout
hides with its `showMasterSp` flag. The static renderer remains an approximation,
not Office parity.
Native verification reuses a content-hash-keyed projection inventory for these
diagnostics, avoiding a second full origin import per preview/preflight call.
The thread-local inventory cache retains at most eight origins and 2 MiB of
serialized metadata, never source bytes or rendered output; it is not saved in
the document and does not bypass native-origin integrity or preservation checks.
Inventories larger than that cache budget are recomputed rather than retained.

Typed edits: `translate{ids,dx,dy}`, `align{ids,alignment,relative_to}`, `set_text_frame{id,x,y,width,height}`, `replace_text{id,text}`, `update_part{id,spec}`, and `update_graph{id,spec}`. One slide, 1-16 edits and up to 32 unique targets per selection; no arbitrary JSON Patch, file path, XML or source authority. Nested text coordinates remain parent-local. Locked/hidden targets and native loss reject. Generic child edits may make managed metadata stale; the preview reports this. Existing raw `transaction` remains a separate lower-level API.

### Delivery Preparation

`prepare_delivery({document,expected_revision,expected_hash,options?})` returns `{revision,hash,files,manifest}` without filesystem access or document changes. SDK: `session.prepareDelivery(options?,{expectedRevision?,expectedHash?,signal?})`; the existing session read lock and early/late cancellation checks apply. Each file has `kind`, server-independent `suffix`, `mime_type`, `page_indices`, `byte_length`, `sha256`, `base64` and optional image dimensions. Native PPTX export checks, including immutable origin and stale source-binding rejection, remain authoritative.

Options: `page_indices?`, `pdf:false`, `preview:"contact_sheet"` (`pages` / `none` also accepted), `notes:false`, `source_report:false`, `preflight:true`, `preflight_scope:"selected"` (`all` also accepted), `max_dimension:1280` (160-1600), `min_font_size:16` (8-48), and lower-only `max_output_bytes` (up to 32MiB). All options are strict. The complete PPTX is always included. PDF and images are limited to eight selected pages, and so is the preflight, unless `preflight_scope:"all"` has it inspect the whole deck, whatever is drawn (about 20 ms a page, and no more findings than for eight pages); notes and source metadata span the whole deck. The source report excludes raw source text, table rows, raw binding values and original bytes, but attributions/locators may still be sensitive. Separate plaintext notes and source-report output require explicit opt-in; the PPTX itself remains an ordinary unredacted export, with the [report](#reports-in-the-file) that its slides were made from and the notes made from it; `export_clean_copy` makes a copy to give away.

MCP `finalize_presentation({deck_id,expected_revision,expected_hash,name,options?,include_images?,detail?})` prepares the same bundle, binds safe filenames, verifies hashes and budgets, then exclusively publishes beneath the startup-approved output root. By default (`detail:"summary"` in all tool profiles), the contact sheet shows the first eight pages at 640px and the preflight inspects every page; `page_indices` limits both to the pages that it names, and `preflight_scope:"all"` with it draws these and inspects all. `page_scope` counts the distinct pages the call actually rendered (PDF, preview images) or preflighted as `selected`, the rest as `unselected` and, where fewer were rendered than looked at, the rendered ones as `drawn`, so a PPTX-only call (`preview:"none"`, `preflight:false`, no PDF) reports `selected:0` and records `page_indices` in the manifest `options` only when the call gave them, and the manifest `checks` list the pages; the PPTX always contains every slide. Explicit options override defaults; `detail:"full"` restores core defaults. At most 13 files including the manifest; 32MiB decoded total and at most 4MiB MCP response (capacity limits also apply). A thumbnail plus actual paths, hashes, sizes, check scope and manifest path are returned. `include_images:false` suppresses only the response image. Every destination is checked, all temporary files staged, and the manifest published last. Existing files are never replaced. No directory, URL or arbitrary file path is accepted from the request.

The manifest format is `aislide.delivery`, version 1. It records actual producer/core versions and MCP transport, document revision/hash, file hashes, visual page scope, checks, findings and limitations. `producer.git_commit`, `core_git_commit` and `mcp_git_commit` are the HEAD short SHAs recorded at build or start (`unknown` when unavailable, or an `AISLIDE_GIT_COMMIT` override); they do not distinguish uncommitted working-tree changes, so they do not prove a clean build. `complete` is publication success, not quality approval; preflight can report findings. No source authenticity/freshness, semantic truth, accessibility certification or Office parity is asserted. Files are not a crash-atomic group. A structured `BUNDLE_PUBLICATION_FAILED` result lists exact successful paths and pending filenames with a `not_published`, `partially_published` or `published_with_error` status. When a name of the delivery is already taken in the output directory, the code is `NAME_TAKEN` instead and `existing_filenames` lists the names that are there; the other fields are the same, and nothing is overwritten. A single-file export onto an existing name (`export_file`) fails with `<filename> already exists in the output directory; choose another filename`, without a local path. Published files are never cleaned up automatically; only owned temporary paths are removed. Cancellation after a link may leave outputs; inspect the manifest and hashes before retrying with a new name. Root checks do not establish hard immunity to hostile local path races. See [delivery workflow and example](authoring/README.md#delivery-bundles).

### Office Text And Rendering

Native Office text with `err` and `altLang` supports rich editing when the rest
of its text style is representable. `RunStyle.alternative_language` represents
`altLang`; language tags are nonempty ASCII alphanumeric/hyphen strings up to
64 bytes. Paragraph replacement preserves a unique prior alternative language
unless explicitly overridden. With mixed prior values, a replacement run's explicit
`language` inherits its uniquely associated prior alternative language. Otherwise
it must supply `alternative_language`; ambiguous mappings reject with at most eight
prior `(lang, altLang)` pairs, without text content. Explicit alternatives take
precedence. Changed paragraphs clear transient `err`/`dirty` flags;
untouched XML remains unchanged. Unknown styles and fields still reject. Batch
errors identify the operation, slide, element and first unsupported tag/attribute.

Preview, preflight (scale 1) and delivery PDF (scale 2) omit shadow, glow,
soft edge and reflection on an over-budget page's disposable rendered view.
`EFFECT_APPROXIMATION` identifies the slide, highest-cost element, scale and
budget totals. Fills, text, opacity and native PPTX remain unchanged; raw static
export stays strict, except for an opened presentation with `origin.reading`,
whose theme may give every large shape a shadow: its pages go out without them.
Preview `quality_reduced` also covers effect omission.
Other resource limits and unsupported-content errors remain enforced.

Typed `apply_operations`, including `add_elements`, returns optional
`render_warnings` for touched pages at the default preview scale
`1280 / max(width,height)`, without rendering. If prediction exceeds its own
analysis limit, `EFFECT_ANALYSIS_UNAVAILABLE` keeps the edit accepted and makes
the missing analysis explicit; actual rendering still enforces that limit.

Every edit except Undo and Redo also names the managed parts that it made stale
(`MANAGED_PART_STALE`). `resize_canvas` with `scale` makes every part that it
changes stale without naming it. `replace_text`, `replace_text_content`,
`update_paragraphs`, `set_rich_text`, `apply_text_assist` and the revision edit
`replace_text` name the texts whose new words do not fit (`TEXT_OVERFLOW`);
`edit_table` and raw transactions do not measure. The answer speaks of the document that the
whole call leaves: it has nothing about elements that a later step removed, and
no overflow that a later step made room for. `preview_slide_revision` returns
the `render_warnings`, `dropped_review` and `diagnostics` that
`apply_slide_revision` will return.

SDK `session.renderWarnings` and the MCP answers of the tools that edit a deck,
except `set_references`, expose a separate `renderWarnings:{revision,hash,status,warnings,omitted?}`
snapshot. Status is `complete`, `partial` when there are more than 256 warnings,
or `unavailable` when the answer cannot be read. A `partial` snapshot has the
first 256, and `omitted` counts the others. After a change of the theme, the
preset or the design, the warnings of the edit come first and those about the
new look after them. Later accepted edits and Undo/Redo clear stale snapshots.
Warnings are not persisted, and absence of warnings does not certify rendering
or Office visual parity.

### Selective Template Factory

`inspect_template({kind:"potx",base64})` inspects up to 8 masters, 256 layouts
and 256 sample slides before the editable document's 32-layout limit. It
returns exact package-part IDs, names, ownership, sample count, section/custom
show flags, limits and `source_sha256`, and `theme_fonts` per master: each
typeface slot of the theme with the package's font, whether the template leaves it
empty and whether AISlide has it installed
([theme fonts](authoring/fonts.md#theme-fonts-a-template-leaves-empty)). The SDK method is `inspectTemplate`,
and MCP `inspect_file({asset_id,include?,template?})` gives the same as its section `template`. That tool reads any
registered file: `include` names the sections `template` (POTX), `masters` ([master import](#master-import); PPTX and POTX) and
`fonts` (a TTF or OTF itself, or the fonts embedded in a PPTX or POTX), by default all that the kind of file can
have. A section that cannot be read is `{unavailable}` with the reason, and a file without any is an error.
Input bytes and capacity profiles retain the ordinary archive/request guards.

Each inspected master and layout also reports what its XML sets directly, read with
namespaces: `transition` (the `p:transition`, as `{kind,extended,speed?,duration_ms?,
advance_after_ms?,sound?}`, or `null` when it sets none; `kind` is the effect element's local
name, `none` for a transition without an effect, `sound` (`start` or `stop`) is present when it starts or stops a sound, and `extended` marks PowerPoint 2010+
effects, which are read from the `mc:AlternateContent` choice), `animations` (whether it has a
`p:timing` that defines an animation: behavior or media nodes, not an empty element) and `images` (the distinct internal image parts it references and their
uncompressed bytes; a layout adds `with_master`, counting shared parts once). A layout also
reports `effective_transition`, the one a slide on it inherits (its own, else its
master's, with the `source`); a transition without an effect overrides the inherited one.
`sample_slides` counts the samples that set their own, and `template_images` totals the
distinct image parts of all masters and layouts. AISlide does not play or edit transitions or
animations, and the preview omits them, but PowerPoint applies a master's or layout's
transition to every slide that inherits it. Image counts and sizes are uncompressed
bytes, not a measure of playback speed, and animation inheritance is not asserted.
`inspect_template` also accepts the import `options` below (`template` of MCP `inspect_file`) and then adds `import`: the
masters and layouts that import would retain, with the same fields after the options are
applied, the retained `sample_slides`, `template_images` and `removed:{transitions,animations}`
(one per transition removed, where an alternate-content wrapper that repeats it in its branches counts
once, and one per animation removed; an empty `p:timing` is removed but not counted). It is a dry run of the
same code on the same bytes and creates no document.

`import_template` / SDK `importTemplate` accepts optional POTX-only `options`, which MCP
`open_presentation({asset_id,template?,plan_id?,capacity_profile?})` takes as `template`. That tool opens a PPTX and
makes a new deck from a POTX or THMX; the registered file says which, and its `format` stands in the answer:
`{include_sample_slides?,master_ids?,master_names?,layout_ids?,layout_names?,
strip_sections?,strip_transitions?,strip_animations?,source_sha256?}`. Defaults keep samples, all layouts,
sections, transitions and animations. ID/name selectors resolve exactly and unambiguously, with combined
limits of 8 masters and 32 selected layouts. Master-only selection includes its layouts;
layout selection includes its owning masters. Retained samples must use selected
layouts. Set `include_sample_slides:false` to create one blank slide on the first
selected layout in source order, including templates with no source slide list.
Supply the inspected SHA to reject changed source bytes. THMX rejects options.
With `include_warnings:true` the core answers `{document,warnings}` instead of the document alone: what opening
the presentation in a POTX said, and the colors of a THMX theme that are shown only nearly
([`THEME_COLORS_APPROXIMATED`](#inherited-shape-styles-placeholders-and-page)). The SDK keeps them as
`session.importWarnings`, and MCP `open_presentation` returns them as `warnings` when there are any.
`strip_transitions` and `strip_animations` are independent and default to `false`. They remove
the `p:transition` / `p:timing` elements, including an `mc:AlternateContent` that holds only
them, from the imported copy of the retained masters, layouts and kept sample slides; the
source bytes are never modified, unselected payloads stay embedded and unchanged, and
media a removed transition refers to remains as an unreferenced part. An alternate-content
element that mixes the element with other markup is not guessed at: the import fails with the part
named. MCP `open_presentation` returns `template_effects`, the `import` report of the
same options (or `{unavailable}` with the reason when it cannot be produced).

Inspected IDs such as `ppt/slideLayouts/slideLayout2.xml` are package-part
identities used by import selectors, not document layout IDs. Imported layout
records expose this identity as `source_id` alongside document `id`, `name` and
`master_id`. MCP `open_presentation` returns compact `masters` and `layouts`
metadata, and `get_deck_summary` / SDK `session.getSummary()` lists it without
image or original-package bytes. Use the document `id`, or an unambiguous exact
layout name, for `insert` and `assign_layout`. Missing/ambiguous layout errors
list the available document IDs/names and explain package-part ID mismatches.

`strip_sections:true` removes only recognized section lists, preserving unknown
extensions. Custom shows still block structural edits and sample removal;
sample removal with managed references/guided records is also rejected.
Selection is not sanitization: unselected opaque payloads remain embedded.
Protection, macro and signature guards remain enforced. Classification labels are
retained, as in default import and native edits, so a labelled template can be
inspected and selected; its label parts, content types and relationships are
kept byte for byte, and AISlide neither verifies nor changes the label. Inert
external hyperlinks are preserved without fetching; external images/slides and
unknown resource types remain rejected by inspection and selection.
These selection controls are core/SDK/MCP APIs, not new Studio controls.

The 3 MiB encoded image budget is deck-wide and counts identical MIME/base64/
retained-SVG payloads once across slides, masters, layouts and auxiliary design.
The 128-unique-image and 64 MiB raster-work limits remain. Failures report totals,
limits, crossing owner/element, placements and distinct resources. Per-image,
complete-document, request and archive limits still apply to repeated payloads.

### Master Import

`inspect_master_source({kind,base64})` accepts explicitly selected non-macro
`pptx` or `potx` bytes. It returns `source_sha256`, dimensions, master and slide
entries (`id`, `name`, `importable`, rejection `reason`, and master
`layout_count`), warnings and `office_visual_parity:false`. Inspection is
read-only and creates no document handle or stored source. Over MCP it is the section `masters` of `inspect_file`.

`preview_master_import({document,expected_revision,expected_hash,input})`
validates an append-only design change through the ordinary transaction
guards, without accepting it into a session. Input contains `kind`, `base64`,
`source_sha256`, `mode:"masters"|"slides"`, 1-8 distinct `ids`, an ASCII
alphanumeric/underscore/hyphen `prefix` of 1-32 bytes and a nonblank `name`
of at most 60 characters. The response contains the base revision/hash,
candidate hash, complete candidate `design`, added `master_ids`, `layout_ids`,
unique `preview_slides`, warnings and `office_visual_parity:false`. The
`preview_slides` show the words that a layout has in its placeholders. On a
slide that gets the layout they are a prompt and stay out.

`import_masters` takes the same arguments plus `expected_candidate_hash`,
recomputes the candidate and returns the normal transaction result. The
immutable target origin, slide content, source records and bindings stay
unchanged. A design-less authored target gains a blank default master before
the selected additions. ID collisions, source/base/candidate mismatch, page
dimension mismatch, eight-master/32-layout totals and selected capacity
budgets reject before commit. One inverse receipt restores the prior design.

Existing-master mode copies supported masters with their owned layouts and
explicit source themes. Sample-slide mode creates one master/layout per
selected slide, with visible inherited artwork and remapped connector IDs.
Ordinary text stays fixed; existing text placeholders remain placeholders.
Unsupported XML, shape styles, theme effects or resource relationships fail
closed. Source fonts, notes, comments and citation metadata are not imported.
Protection is not stripped, relationships are not fetched, and no original
file is modified. This does not certify arbitrary Office-template fidelity.

SDK: `client.inspectMasterSource(input,options?)`,
`session.previewMasterImport(input,options?)` and
`session.importMasters(input,candidateHash,options?)`; options include
`signal`, `expectedRevision` and `expectedHash` for session operations.
Existing serialization, late-cancellation and Undo checks apply. MCP uses
the same names, replacing `document` with `deck_id`, and strict schemas;
results are JSON-only. See [Studio and MCP workflow](authoring/README.md#import-masters-from-pptx-or-potx).

The development bridge also accepts the operator-only `AISLIDE_CORE_BINARY`
environment variable at process startup, for testing a separately built CLI
while another connection uses the default executable. It must be an absolute
local path, not a relative/UNC path or a request field. The default is
`target/dev-opt/aislide[.exe]`, the executable that `npm run core:build`
builds; no host configuration or active connection is
changed automatically. Configure this explicitly in a spawned MCP client's
environment when needed, because the official SDK uses an environment allowlist.

| Operation | Request fields besides op | Result |
| --- | --- | --- |
| `new_document` | `id`, `deck`, optional `sources`, `bindings`, `report`, `parts` | Canonical document with revision 0 and content hash. `parts` are the diagrams of the deck as `compile` returns them; without them the diagrams stay groups of shapes. `report` is the one that `compile` returns; ids that it lacks are given |
| `update_report` | `document`, `expected_revision`, `report`, optional `remove`, `design_preset`, `theme` and `font_family` | Updated document, inverse receipt, changed JSON paths, the `issues` of `compile`, `slides` and, if there are any, `overwritten`, `kept_edits` and `adopted`. In a document that was made from a report, also in an opened one, the slides of the sections that say something else now are made anew in the present design, or all of them where a preset, a theme or a font is named that the presentation does not have, each with the ID of its section. A report that an earlier version made without a design keeps its slides: without a `design_preset` every change of it is refused with `REPORT_WITHOUT_DESIGN`, which names the operations of `apply_operations` for words that stand on a slide as one text; with one all its slides are made anew, and `SLIDE_EDITS_UNKNOWN` says that what was changed on them by hand is gone. The other slides stay as they are, and so do those that somebody has added. `slides` has the IDs in `kept`, `remade`, `added`, `removed` and `own`. The report has each section, item, metric and entry of a `part` that stays, by its `id`, and `remove` lists those that go; one without `id` gets that of the former one which it surely is, listed in `adopted`, and is new elsewhere; an id that is in none of these is refused with `IDS_MISSING`, and nothing changes; edits on a slide that is made anew stay where the report says the same there as before, and are replaced elsewhere: `kept_edits` and `overwritten` list the first 50 of what they said, each `{slide_id,element_id?,what,was}`, while the issues `SLIDE_EDITS_KEPT` and `SLIDE_EDITS_REPLACED` count all of them, and `SLIDE_EDITS_OVERLAP` names what lies over new content; the `bindings` to cells of `sources`, comments and settings such as descriptions go with what they are about ([changing the report later](authoring/report-sections.md#changing-the-report-later)) |
| `transaction` | `document`, `transaction: {expected_revision, expected_hash, operations}` | Updated document, inverse receipt, changed JSON paths |
| `undo_transaction` | `document`, `expected_revision`, `receipt` | Updated document and a receipt usable for redo |

Content JSON Patch paths start with `/deck`, `/sources`, `/bindings`, `/parts`, `/report`, `/references`, `/guided_record` or the immutable import origin. A batch has 1-128 operations; a stale revision/hash, failed test/path, oversized intermediate result or invalid final state aborts the batch. Revisions increase on real changes and Undo/Redo; no-op transactions do not create history. Deleting a part root also removes its metadata in that transaction, so Undo restores both. Core receipts are not signed capabilities and undergo the same validation as edits. A receipt above 512 KiB names each picture and font that the edited document still has (`aislide-kept:sha256:…`) instead of holding it, and `undo_transaction` takes these from the document: a change of all slides in a deck with photos fits in an undo history then.

### Authored Slide Import

`import_slides({document,expected_revision,expected_hash,source,source_slide_ids,prefix,after?})`
imports 1-128 distinct existing source slide IDs in selection order into a
same-canvas target, after an existing target slide or at the end when `after`
is omitted/null. `source` is a verified document whose `origin` must be absent
(`None` in Rust). The prefix is 1-24 ASCII letters, digits, underscores or
hyphens; generated slide/master/layout IDs avoid target collisions, and a
slide does not get the [ID of a removed one](#ids-of-removed-slides). Target
capacity and the eight-master/32-layout totals still apply. The transaction
produces one Undo receipt and does not change the source document.

Matching master/theme/layout content is reused; unmatched required design is
copied with the source's effective theme. Selected slides retain notes,
supported review metadata, current authored part metadata and evidence
bindings with their referenced source records. Parts that somebody has changed
by hand, native part fingerprints, stale bindings, conflicting source hashes,
native slide references and modern comment threads reject. A part that is stale
only because its page got another size comes along and stays what it is
([Page Size](#page-size)). All source embedded fonts require explicit embedding
and editing license acknowledgement; matching family/style entries must have
matching bytes and consent. Font budgets remain enforced. Differing source
notes/handout masters cannot replace the target's auxiliary design. The
[report](authoring/report-sections.md) of the target stays with the slides that
were made from it. The imported slides are none of it, and `update_report`
leaves them where they are. Review retained notes/evidence before redistribution.

SDK: `session.importSlides(sourceDocument,{source_slide_ids,prefix,after?},options?)`
uses `AuthoringOptions`. MCP requires
`{deck_id,expected_revision,expected_hash,source_deck_id,source_slide_ids,prefix,after?,close_source_deck?}`.
`source_deck_id` must be an existing authored session handle; MCP accepts
neither a source file path nor arbitrary source document JSON. The handle stays
open and counts toward the 8 open decks of an MCP session; with
`close_source_deck:true` the server releases it after a successful import (a
failed import closes nothing, and the source must differ from the target). The
option is MCP-only: the SDK has no deck registry. This is
separate from master import. Opening a native PPTX does not make it an
authored source: native cross-package slide copying remains unsupported.
Native targets retain their immutable origin and ordinary preservation
guards, which can reject otherwise valid authored additions.

## Workspace Commands

| Core operation | Fields besides op | Result |
| --- | --- | --- |
| `create_presentation` | `id`, `title` | Revision-zero document with one blank slide and the default design |
| `edit_slides` | `document`, `expected_revision`, `operations` | Atomic transaction and inverse receipt |
| `edit_elements` | Same, plus `slide_id` | Atomic top-level element operation |
| `detach_part` | `document`, `expected_revision`, `slide_id`, `id` | Remove one managed record only, preserving figures, sources, bindings and origin; one Undo |
| `resize_canvas` | `document`, `expected_revision`, `width`, `height`, `mode` | Change the page size in one transaction; `mode` is `scale` or `keep`, see [Page Size](#page-size) |
| `create_asset` | `id`, `base64`, `mime_type`, `alt`, `size`, optional `page` | Validated picture element; accepted inert SVG is retained with a PNG fallback |

Slide operations, in a batch of 1-128:

- `{op:"insert",id?,after?,title,layout_id?}` inserts after the specified slide, or appends when omitted. An omitted layout produces a blank slide; an explicit layout creates its placeholders and fills every title placeholder with `title`. An empty title clears the placeholder's sample text. The other placeholders keep the sample text of a layout that was made in AISlide, and `preflight_presentation` reports it as `SAMPLE_TEXT` until it is replaced. On a layout that came from a file they are empty: its words are a prompt, which PowerPoint shows only while the slide is edited. On the layouts of an opened file, a new slide shows a date, a footer and a slide number only where the slide before it does, or at the start the slide behind it.
- `{op:"duplicate",slide_id,id?}` creates a copy immediately after its source. Part metadata and source bindings follow the new slide ID; the metadata of a part that was changed by hand blocks duplication with the offending slide/element and `detach_part` recovery guidance.
- `{op:"remove",slide_id}` removes the slide and its part/binding records; the last remaining slide cannot be removed.
- `{op:"move",slide_id,index}` moves to a zero-based index in the final list.
- `{op:"rename",slide_id,title}` changes its displayed title (`slide.title`, exported as `p:cSld/@name` in PPTX and shown in `get_deck_summary`), not the contents of text boxes. On guided slides (`layout_id: "guided-content"`), text edits to the `headline` element automatically synchronize `slide.title` unless `slide.title` is explicitly renamed in the same transaction; on ordinary slides or legacy documents where `slide.title` was not updated, use `edit_slides` `rename` (`preflight_presentation` reports guided mismatches as `SLIDE_TITLE_MISMATCH`, info). A call that only renames leaves the [report](authoring/report-sections.md) of the presentation as it is. A removed slide takes its section along, a moved one its place, and a slide that is added is none of the report.

A slide that is inserted or copied without an `id` gets a new one, `s<number>`, with a number above that of every slide that the deck has or had. MCP `edit_slides` names such slides in `added_slide_ids`, in the order of the deck, and `import_slides` names all slides that it has added.

#### IDs of Removed Slides

What is said about a slide elsewhere, such as a review comment, names it by its ID. So the ID of a removed slide goes to no other slide of the document: an edit that gives it to one is refused with `SLIDE_ID_RETIRED`, whether it is a slide operation, also after the removal in the same call, or a transaction that adds the slide or replaces the deck. Only an undo or a redo brings the slide back, with its ID. The slides of an import that was undone count as removed.

The same holds for the ids of the sections, items and metrics of a report, and for the numbers of [the entries of a list](#ids-of-the-entries-of-a-list). Slides, report and parts count together, so a slide cannot have the number of an entry that is gone either.

`document.ids` has these IDs, `{last,retired?}`. `last` is the highest number of a removed one with an ID like `s12` or `i12`, and all these IDs up to it are refused, also those that no slide had. `retired` lists the others. It keeps the 1,024 newest, so only a name older than these can come again. The field is absent while nothing has been removed. It stands beside the revision: the hash of the document does not cover it, and an undo does not take it back. It is saved with the document in a PPTX and a session; a clean copy, a template and a document made from a template start without it. A slide that another program has added to a saved PPTX does not get the ID of a removed one either, and a slide that it has deleted counts as [removed](#presentations-edited-in-powerpoint). A template is a new document: what belongs to such a slide leaves it without a warning.

These cases are not covered:

- A transaction that removes a slide and adds one with the same ID in one step replaces the slide in its place, as one that gives two slides each other's IDs does.
- A slide of a report has the ID of its section, and `update_report` leaves it as it is. A transaction that brings another report together with its slides, compiled by itself, counts from 1 again: an ID that the presentation has goes to the new section then, and one that is used up is refused with `ID_RETIRED`.
- The pages that `set_references` adds have IDs of their own, which come again.
- An opened PPTX whose edits were all undone is saved as it was, without the IDs that these edits used up.

Slides are limited to 1-256 under the default `large` capacity profile, 1-128 under explicit `standard`, or 1-32 under `legacy`. The request-local provenance limit is 296 identities across profiles; complete-document and XML budgets still apply. Native insertion creates only the added slide/resources and relationships; existing slide bytes remain untouched when their content is unchanged. Native duplication preserves opaque slide XML and independently copies mutable resources such as chart XML and embedded workbooks. It may share immutable images and design resources. Slides carrying modern comments cannot be duplicated. A bounded origin-relative `native_source_id` is used internally for in-session copies; callers should use `edit_slides`, not set it directly.

Native slide deletion removes its slide XML, dedicated notes, relationship parts and their content-type entries. Deletion is refused if a remaining object references those parts. Other shared or opaque package resources and source documents are retained; deletion is not secure redaction. Sections/custom slide shows must be handled in PowerPoint before structural changes. Copy traversal is capped at 128 related resources and 8 MiB. Original files and import origins remain unchanged.

`detach_part` explicitly removes the selected managed-part record, including a
stale record, without deleting or regenerating its native group. SDK:
`session.detachPart(slideId,{id},{expectedRevision,expectedHash?,signal?})`.
MCP: `detach_part({deck_id,expected_revision,expected_hash?,slide_id,id})`, discoverable
through `discover_tools`. It has one Undo and retains manual edits, source bindings
and the immutable origin. The group becomes ordinary geometry; `update_part` no
longer regenerates it. Missing targets and stale requests reject; signed, encrypted
or edit-protected native packages reject. Labels are retained.

For ordinary unsigned/unprotected documents, the lower-level transaction equivalent
is `{"op":"remove","path":"/parts/N"}` with the current revision/hash and verified
record index. Prefer ID-based `detach_part`; indices can change after other edits.
Never use raw patches to bypass native protection or restore cached geometry.

Element operations are `{op:"duplicate",id,new_id}`, `{op:"remove",id}` or `{op:"order",id,index}`. They apply to the selected slide's top-level objects. Duplication remaps descendant IDs and connection references and copies bindings/part metadata, descriptions, decoration marks and table headers. `edit_selection` takes the last three along when it pastes a copy into the same presentation, but not for a cut. The copy of a title, footer or other placeholder is an ordinary text with the same look, because a slide has each placeholder once. `resize` of `edit_selection` gives one object the size of its own sides, also where it is turned. Several objects are stretched as the content of a group is, so that one that is turned nearer to its side than upright gets its width by the factor of the height. Removal also removes connectors that lose their target. Unsupported individual native copies fail rather than flatten custom formatting; duplicating the slide is the preservation-oriented alternative. All operations are undoable and require a current revision.

Assets support PNG/JPEG, inert SVG and a bounded EMF/WMF record subset converted locally to SVG. `size` is the displayed longest side, 8-640px; aspect ratio is retained. `page:{width,height}` is the page that the picture is for, 1280x720 unless it says something else; `session.addAsset` and MCP `add_asset` state that of the deck. The picture keeps its size on it, gets smaller only where the page does not hold it, and stands in the middle where its usual place would lead it over an edge. Raster files use the existing 1 MiB, 4096px and 64 MiB decode limits. SVG is limited to 256 KiB, 2,048 elements, XML depth 32, viewport 4096px, reference depth 48 and expanded reference cost 4,096. Safe text and embedded PNG/JPEG are supported within validation limits; cycles, missing/wrong-type fragment targets, external resources, scripts, `foreignObject`, styles, filters and unsupported effects reject. Outlined paths, basic shapes, gradients, clipping and masks remain supported. Raster output has a 1024px longest side, transparency and a 1 MiB limit, and is decoded again as PNG before use. Accepted SVG bytes are retained in the picture's optional `svg` field and embedded through the native SVG picture extension alongside the PNG fallback. This is not arbitrary SVG/metafile support, HTML execution or conversion into editable shape paths. These budgets are not an OS process sandbox.

SDK: `client.createPresentation(id,title?,options?)`, `session.editSlides(operations,options?)`, `session.editElements(slideId,operations,options?)`, `client.createAsset(input,options?)`, `session.addAsset(slideId,input,options?)`. Session options retain `expectedRevision` and cancellation. MCP has the same names for slides and elements and `add_asset` for insertion; mutations take `deck_id`, `expected_revision` and, for assets/elements, `slide_id`. Core/SDK `create_asset` is stateless and has no filesystem/network authority; MCP `register_assets` checks a picture in the same way and keeps it as an [asset](#local-asset-handles).

### Page Size

`resize_canvas` changes the width and the height of the page, 320-4096px each, in one revision with one Undo. SDK: `session.resizeCanvas({width,height,mode},options?)`. MCP: `resize_canvas({deck_id,expected_revision,width,height,mode})`. The `mode` decides about the content:

- `scale` scales the masters, the layouts and every element of the slides to the new page: frames by the factor of each axis, and text sizes, stroke widths, tab stops, indents and fixed spacing by the smaller of the two. An object that is turned nearer to its side than upright has its width along the height of the page, and gets it by the factor of the height. An element states a text size of 8-120px, and the words in it (`runs`) sizes of 1-400px. A text on a slide that gets larger than that has its size at its words from then on, up to 400px, where it stops; `resize` of `edit_selection` does the same. A text that would get smaller than 8px, words with a size of their own that would get smaller than 1px, and a table whose text would leave the range, are refused with their slide, their element and the size they would get. The text of a master or layout stops at the end of the range instead, a text that follows a layout stops at 8px with it, and so does the text of a chart with the [designed look](authoring/chart-look.md), whose range is 8-40px. Words there that were smaller already, such as an exponent, stop at the size that they had. A presentation with `origin.reading: 2` is saved with every level of the text styles of its masters and layouts in the new size, so that a text that is added in PowerPoint is as large as the others.
  An object of an opened file that AISlide does not read keeps its place and its size, unless it stands in a group. `render_warnings` has one `NATIVE_OBJECT_NOT_RESIZED` for each slide, layout and master with such objects, 256 at most. It names the objects and their place, to move them in PowerPoint. Its `scope` is `slide`, `layout:<id>` or `master:<id>`, and the `page_index` of a layout or a master is the first slide on it. One that no slide uses is named as well, because a slide may get that layout later: its `page_index` is 0, and the message says so.
- `keep` leaves the elements of the slides where they are. Masters and layouts stay as they are too as long as all of their elements fit the new page. When one does not, they are scaled to the page, together with the placeholders on the slides that take their frame from the layout. An element of a slide that would lie outside the page is refused with its slide, its ID, its frame and the new page size: move or resize it first, or use `scale`.

`apply_design_preset` works on a page of any size. The templates of a preset are made for 1280x720 and come to another page as `scale` would bring them there; the slides follow as they do on the usual page, and the warnings name the sizes of this page. A slide that is composed on a page of another size has the colors and fonts of the preset, but the plain arrangement of a deck without one (`design_tokens` with `source:"default"`). To give such slides its cover, section slides and margins, compose them on a page of 1280x720 and change the size afterwards, as `update_report` does with the slides of a report; the next paragraph says what that means for parts.

Every managed part that `scale` changes becomes stale, because its definition does not draw what is on the slide any more, and `update_part` refuses it until the page has its former size again. Until then it still takes the colors of another theme and can be copied, alone or with its slide, as long as nobody changes it by hand. After a page of other proportions and the way back from it the texts of the content are smaller than before, because they take the smaller of the two factors each time, and the way back is refused where one would get less than 8px: undo the change of the page instead. A part that came back that way has the smaller texts too, until an update draws it in the sizes of its definition. Set the page size before adding parts. Where parts are there already and must stay editable as parts, use `keep`, and `update_part` with a new `layout` for each part, which draws it for that frame: before the resize for a smaller page, after it for a larger one.

## Proposal Mode

Proposal mode plans a new deck with the user before anything is built: which slides, which visual on each slide, and what information each slide needs. The caller, a person or an assistant, reads the user's instruction and writes a brief; the core compiles planning candidates from that brief with fixed rule tables. No model is called, the instruction text is not interpreted, and no fact, number or source is verified or invented. Every answer carries `model_inference:false`, `classification_verified:false` and `facts_verified:false`.

| Core operation | Fields besides op | Result |
| --- | --- | --- |
| `proposal_guide` | None | The vocabulary in Japanese and English: five goals with the outlines each offers, four delivery forms, twenty relations with the visuals each leads to, the exclusions and limits, the workflow, the `Brief` and `Selection` JSON Schemas, and the three flags |
| `propose_presentation` | `brief` | `{version,status,brief_hash,language,goal?,profile?,budget,points,suggested,outlines,information,questions,next_steps,note}` and the three flags |
| `accept_proposal` | `brief`, `selection` | The plan `{version,plan_hash,brief_hash,instruction,language,goal,profile,outline_id,outline_name,slides,omitted?,inputs,information,open_items,authoring,build,confirmed_by_user:true,note}` and the three flags |
| `proposal_alignment` | `brief`, `selection`, `input: GuidedInput` | `{plan_hash,aligned,planned_slides,supplied_slides,missing?,unplanned?,duplicated?,added_after_creation?,order_changed,differences?,note}` and the three flags |

The brief is `{version:1,instruction,language,goal?,audience?,purpose?,delivery?,minutes?,slide_count?,points?,keep_order?,exclusions?}`:

- `instruction` is the user's request in their own words, 1-2000 characters. It is recorded with the proposal and not parsed. `audience` holds up to 240 characters and `purpose` up to 600. A character is a Unicode scalar, here and in the label of a point.
- `goal` is `decision`, `explanation`, `training`, `status` or `talk`. It selects the outlines and the guided profile: `consulting-decision`, `technical-explainer`, `technical-explainer` (the nearest profile, reported with `exact:false`), `status-report` and `event-talk`.
- `delivery` is `live`, `read_alone`, `hands_on` or `recorded`; `minutes` (1-480) and `slide_count` (1-128) state the length the user asked for. `slide_count` comes first. `minutes` sets the length only where a speaker presents: with `live` or `recorded`, and without `delivery`, in which case the note of the budget says that the minutes were read as speaking time. For `read_alone` and `hands_on` the minutes are not converted into a number of slides.
- `points` holds up to 24 entries `{id,label,relation?,items?,evidence?,quantities?,image?}` in the order they should appear. `label` is one line of up to 120 characters. `relation` is the caller's classification of how the things in the point relate, and it selects the visual: `peers`, `sequence`, `handoff`, `comparison`, `change`, `hierarchy`, `layers`, `architecture`, `concept`, `cycle`, `cause`, `timeline`, `magnitude`, `trend`, `composition`, `facts`, `risks`, `roles`, `image` or `statement`. `items` (1-64) is how many things are related; a visual is proposed only if it holds that many on one slide. `evidence` is `source`, `assumption` or `unknown`. `quantities:true` states that the measured values are at hand with their unit, period and denominator, and `image:true` that an approved image exists.
- `keep_order:true` states that the user gave the order of the points: no outline moves a point. A slot of the outline is then taken by a point only where that point already stands, the first points for the slots before the body and the last ones for the slots after it. Any other slide that the outline adds stays, and names in `overlaps_point` a point elsewhere that has the relation of its slot.
- `exclusions` (`visuals`, `diagrams`, `charts`, `icons`, `images`) removes candidates and never adds a requirement. `charts` also removes a diagram that draws measured values, such as ranked bars or a Sankey flow. With `images` or `visuals` the proposal asks for no image and lists none as missing: an `image` point is described in text.

The proposal has status `needs_input` while the brief has no goal; it then holds the blocking question and no outline. Otherwise the status is `ready_for_choice` and the proposal holds:

- `points`, each point once: its role, the question its slide answers, `visual` and the `information` it needs. `visual` is `{primary,alternatives?,withheld?,split?,note?}`. A candidate names a `part_catalog` preset (or `C02`/`C03` for the decision tables, or no preset for a text-led page), the reason, the number of items it `holds` and what it `needs`. `withheld` lists up to three candidates held back, each with the reason: a chart or headline figures without `quantities:true`, an image candidate without `image:true`, a pie chart in a decision deck, an excluded family, and a candidate that holds fewer or more items on one slide than the point has, with the count. When no candidate holds the items of the point on one slide, the primary one is the candidate that needs the fewest slides, `split` is that number of slides and there are no alternatives; `accept_proposal` refuses such a point until the brief divides it or reduces its items, or the user chooses `text` or a visual that holds them. When the brief rules out every candidate, the primary one is a text-led page and `note` says so. A point without a relation has no visual yet.
- `suggested`, each slide that an outline adds (an introduction, an overview, risks, a summary and so on) once, by `slot`.
- `outlines`, two or three alternative orders for the goal, one of them `recommended` with `recommended_because`. One requested slide for at most one point gets a single outline with nothing added; with more points the outlines stay, and `over_length_by` counts what does not fit. An outline lists its slides as references `{id,origin,optional,slot?,point_id?,section,role?,information?,overlaps_point?}` with the IDs `s1`, `s2` and so on. Outlines differ in where they place the points: a slot whose relation a point already covers takes the first such point instead of adding a slide; with `keep_order` it does so only where the point already stands. The requested length bounds an outline, and `budget` states it. Its `basis` is `slide_count` (the requested number), `minutes_rule_of_thumb` (with a speaker, one to three minutes per slide: a `range` from a third of the minutes to one slide per minute, and a `target` of half of them) or `content` (no length to meet: the outline follows the points). Optional added slides are left out first (`left_out_for_length`), what still exceeds the number or the upper end of the range is counted in `over_length_by`, and what the outline lacks to reach the number or the lower end in `under_length_by`. With the basis `content` the proposal asks for a length.
- `information`, what the deck as a whole needs, each entry with the status `provided`, `to_supply`, `to_confirm`, `assumption`, `unknown` or `missing`.
- `questions`, what remains to ask, each `for` the `user` or the `author` (the caller, who answers from the instruction when it tells), with `blocking`, the reason, the points concerned and the options where the answer is a fixed choice.

The questions, sections and roles are templates worded by rule: the caller rewrites them for the content.

The selection is `{outline_id,visuals?,omit?,confirmed_by_user}`. `visuals` maps an outline slide ID to a `part_catalog` preset or to `text` where the user chose something other than the primary candidate; a point without a relation needs an entry, and so does a point whose primary candidate has `split`. `omit` removes optional slides; the `C02` and `C03` tables of a decision deck stay. `confirmed_by_user` must be `true`. The core cannot verify who confirmed and records the caller's statement.

`accept_proposal` judges a chosen preset by the rule that holds candidates back, and refuses it with the reason and what to change: a preset that draws measured values or shows an image which the brief does not state to be at hand, a preset of an excluded family, a pie chart in a decision deck, and a preset that does not hold the items of the point. The table of the slide's own relation decides. A preset that only other relations list is held to the widest number of items those tables give it. A preset that no table lists is judged by what the part catalog says of it: a chart needs values, and so does a part that cannot be made from its catalog example once the example's values are taken out, such as ranked bars, a heatmap or a Sankey flow; an example with an image needs an image; and no number of items is known. A choice outside the slide's own table is planned as `other`, with an open item to confirm that it fits. A decision plan keeps at least one slide with a part between its two tables, because each decision names the slide that supports it.

The plan lists the slides with the chosen visual (`choice` is `recommended`, `alternative` or `other`) and their information. `inputs` gives the catalog's synthetic example for each preset in use: it shows the input shape only, and image bytes are replaced by a placeholder. `open_items` lists what is missing, assumed, unknown or still to confirm, each with how to handle it. `authoring.context` follows from the delivery, and `build` lists the steps. `plan_hash` is the SHA-256 of the canonical plan with the hash field empty, so the same brief and choice always give the same hash, and a choice that spells out a default gives the hash of the choice that leaves it out. `omitted` lists the removed slides in the order of the outline.

`proposal_alignment` compares a guided input with every slide of the plan by slide ID, by visual, by profile and by language. The visual of a supplied slide is the preset of its part, or `C02`/`C03` for a decision table. `planned_slides` counts all slides of the plan, and `missing` lists the planned slides with a part or a decision table that the input lacks. Planned text-led pages that the input lacks are listed in `added_after_creation` instead, because guided creation has no text-only page; a slide that the input does supply for one is a `visual` difference. `duplicated` lists the slide IDs that the input repeats, which guided validation refuses: every copy is compared with the plan, and the order of the input is that of the first copies. A difference is a question to settle with the user, not an error. The content of the slides is not compared.

SDK: `client.proposalGuide(options?)`, `client.proposePresentation(brief,options?)`, `client.acceptProposal(brief,selection,options?)` and `client.proposalAlignment(brief,selection,input,options?)`, with the types `ProposalBrief`, `ProposalSelection`, `PresentationProposal`, `PresentationPlan` and `ProposalAlignment`.

MCP keeps what it proposed, so that later calls name it by ID instead of sending the brief again:

| MCP tool | Inputs | Result |
| --- | --- | --- |
| `set_proposal_mode` | `mode`: `on`, `off` or `status` | `{proposal_mode,changed,startup,source,persistent:false,instruction}` |
| `propose_presentation` | None | The guide of the core without its two schemas, plus `proposal_mode` |
| `propose_presentation` | `brief` | The proposal plus `proposal_id`: `pr-` and the first 16 hex digits of `brief_hash` |
| `accept_proposal` | `proposal_id`, `outline_id`, `visuals?`, `omit?`, `confirmed_by_user` | The plan plus `plan_id`: `pl-` and the first 16 hex digits of `plan_hash` |
| `get_presentation_plan` | `plan_id` | The stored plan |

The mode is off by default. `--proposal-mode on` at startup or `set_proposal_mode({mode:"on"})` turns it on for the server process; the choice is not saved. While the mode is on:

- `propose_presentation`, `accept_proposal` and `set_proposal_mode` join the initial tool list: thirteen tools and about 51.2KB of serialized JSON instead of ten and about 40.8KB. `set_proposal_mode` and `accept_proposal` are not marked read-only (`readOnlyHint:false`), because they change what the tools that start a deck accept: a client that asks before it runs a tool which changes state asks for them. A server started with the flag also says in its initialization instructions to propose first; a switch from the prompt returns that instruction in the tool result, because the instructions are fixed at initialization.
- The tools that start a new deck require `plan_id`: `create_presentation`, `create_guided_presentation`, `compile_report`, `generate_report`, `compile_data_report` and `open_presentation` with a template or theme. Without it they answer with the steps to take and with how the user can turn the mode off. `compile_report` with `deck_id` changes a deck that exists and needs none. The requirement is that a plan exists: these tools do not check that what they build follows it.
- Opening a file, recovery and every edit of an existing deck are unchanged.

In either mode the proposal tools are found through `discover_tools`, and a creation tool accepts `plan_id`; its answer then carries `plan:{plan_id,plan_hash,outline_id}`. Only `validate_guided_presentation` and `create_guided_presentation` compare with the plan: with `plan_id` they add `plan_alignment`. Creation does not refuse an input that differs from the plan; it reports the difference. `create_presentation`, `compile_report`, `generate_report`, `compile_data_report` and `open_presentation` name the plan in their answer and compare nothing.

The server keeps the 16 proposals made last and the 16 plans accepted last in memory until it restarts. An unknown ID is refused with the instruction to propose again, and the same brief and choice return the same IDs. The `aislide://authoring/proposal-workflow` resource and the `author_with_proposals` prompt hold the steps. The mode makes the server ask for a plan before it starts a deck. It cannot verify that a person saw the proposal.

## Review Mode (experimental)

Review mode shows a deck to the user on a page of this machine, each slide as the core renders it, and collects the user's comments for the assistant: on an element, on a point, on a whole slide or on the whole deck. The assistant reads them, edits the deck with the usual tools and answers each comment; the page follows the edits by itself. A request can carry up to three part presets of `part_catalog`, which the user picks from sample pictures, and the assistant can answer a request for candidates with presets and the reason each fits. The first request of a comment can also carry up to three images that the user attaches, as a reference or as material; the assistant sees them with the request and can register them as assets. When the user wants no more changes, Finish review on the page tells the assistant so. It is an experiment of the MCP server: the page renders through the core's `preview_presentation`, and the comments never enter the presentation. Nothing in it calls a model. A comment is the user's request, not a verified fact, and the assistant's answer is its own statement, which nothing checks.

The mode is off by default and is set at startup only: with `--review-mode on`, the first `open_review` starts the page server. There is no switch from the prompt, because the mode opens a local port, which is the operator's decision. With the mode on, the four tools below join the initial tool list: fourteen tools and about 47.8KB of serialized JSON instead of ten and about 40.8KB, or seventeen and about 58.1KB together with proposal mode. The initialization instructions then say when to open the review and which tool reads the comments, and `aislide://authoring/workflow` and `aislide://authoring/proposal-workflow` add the review to their steps. Without the flag the tools do not exist, and `discover_tools` does not list them.

| MCP tool | Inputs | Result |
| --- | --- | --- |
| `open_review` | `deck_id` | `{deck_id,url,title,revision,hash,width,height,slide_count,comments_version,counts,ai_waiting,pending,finished,saved_to,save_error,next_action}` |
| `list_review_comments` | `deck_id`, `status?` (`open` by default, `addressed`, `needs_user`, `resolved` or `all`), `slide_id?` (only the comments of that slide, none on the whole deck), `after?` (a comment number); or only `attachment_ids`, 1-9 IDs of images that requests carry | `{deck_id,revision,hash,counts,submission?,finished?,more?,next_after?,comments,images?,attachments_not_shown?,next_action}`, followed by an MCP `image` block for each image in `images`; with `attachment_ids` only `{deck_id,images?,attachments_not_shown?,next_action}` and the images, and nothing is marked seen |
| `update_review_comments` | `deck_id`, `updates`: 1-50 entries `{comment_id,version,status,note,suggestions?}` with the status `addressed` or `needs_user`; `suggestions`: 1-3 entries `{preset_id,reason}` | `{deck_id,revision,updated,counts,comments}`, each comment `{id,number,status,version,addressed_revision?}` |
| `wait_for_review` | `deck_id`, `timeout_seconds?` (1-600, default 300) | What `list_review_comments` returns, with `submitted:true`; after Finish review `{submitted:false,finished,deck_id,revision,hash,counts}`; after the timeout `{submitted:false,timed_out:true,waited_seconds,deck_id,revision,hash,counts}`; all with `next_action` |

- `url` is `http://127.0.0.1:<port>/review/<deck_id>#token=<token>`. The system picks the port when the first review opens, and the token, 24 random bytes in base64url, serves every deck of the server process. The assistant gives the user the whole URL. When the page loads, it moves the token from the address bar into the session storage of the tab.
- A comment that the assistant reads names its slide (`slide_id`, the current `slide_index`, `slide_title` and `slide_exists`), its `target`, its `version` and its `thread`. The target is `element`, with `element:{id,layer,path,type,label,exists,frame}`, where `layer` is `slide` for an element of the slide itself, or `layout:<id>` or `master:<id>` for one that the slide shows from its layout or master, and which every slide using them shows too; `point`, with `point:{x,y}` in canvas pixels; `slide`; or `deck`, for a comment on the whole deck, such as a request for a slide to add at the end, which names no slide: its `slide_id`, `slide_index`, `slide_title` and `slide_exists` are null. `path` lists the IDs from the outermost group of that layer to the element and `frame` gives its frame, both as they are now: for an element that the slide no longer shows, a removed or hidden one for example, `exists` is false, `id` and `frame` are null and `path` is the one it had when the user commented. For a slide that is gone, `slide_id` and `slide_title` stay as the user saw them, `slide_index` is null and `slide_exists` false. `type` and `label` are those that the user saw. A comment on an element also has the point that was clicked, which goes with the element: it stays at the same place in the `frame`, and where it was once the element is gone. The thread lists the user's requests and the assistant's notes in order, each with `author` (`user` or `assistant`), `text`, `at` and the deck `revision` of that moment; a request that the user edits before an answer takes the time and the revision of the edit. It keeps 20 entries: the first request and the latest ones. A request of the user may carry `parts`, the part presets that the user attached, each `{preset_id,name,category,category_name}` with the names that `part_catalog` gives it; the text of the request says what to do with them, such as redrawing the slide with one, adding one or comparing them. The assistant reads a preset, its synthetic example included, with `part_catalog` and `preset_id`, and `next_action` says so when an open request carries presets. The first request may carry `attachments`, the images that the user attached, each `{attachment_id,name,mime_type,width,height,byte_length}` (see [Images](#images-in-requests)). A note of the assistant may carry `suggestions`, the same fields with the `reason` it gave (below). `created_revision` and, once a comment is addressed, `addressed_revision` give the revisions of the deck. At `created_revision`, the slide of the comment is as the user saw it when they chose the target (see below). The `version` starts at 1 and grows each time the user edits the comment or replies to it.
- A comment keeps the ID of its slide and that of its element. No other section, item or entry of a list gets the ID of one that is gone, so an undo brings back what the comment is on, also in a session made by `recover_presentation`. A node, an edge or a group of a graph, and what somebody has drawn, is whatever has that ID now. Where the slide is another one by now, as when `compile_report` with `deck_id` makes it anew, the comment is on the first of these that is there:
  1. The element with the same ID. A name such as `s2-primary` or `s2-message` stands for a place on the slide of a report ([names](authoring/report-sections.md#changing-the-report-later)). There the element has to be of the same kind, where a text and a shape count as one, and on a closing slide `message` has to be the title or the body as before: it is the body where the slide has a title of its own, such as `s2-title`.
  2. Another element of the same item, or of the same node, edge or group of a graph: a card, for example, that is an entry of a list now. An element of the same kind comes first.
  3. The diagram `s2-primary` in which the element stood, unless it stood for an item that is gone.
  4. The slide as a whole. `exists` is false then.

  So a comment on a text that has moved to another place, such as the sentence of a statement that is a quote now, is on the slide, and so is one on an item that is a part of one text with the others now.
- `update_review_comments` records what the assistant did: `addressed` when it changed the deck, with a note on what changed, or `needs_user` with its question or the reason it changed nothing. The note joins the thread and is shown to the user. Each update gives the `version` of the comment that the assistant read: once the user has edited the comment or replied, an answer to the earlier request would close the new one, so the call is refused and the assistant reads the comment again. When the user asks for part candidates, as the page's Ask the AI for parts does, the assistant answers with `needs_user` and `suggestions`: one to three presets of `part_catalog`, each with a `reason` of at most 240 characters that the user reads. The page shows their sample pictures with the reasons, and the user attaches those they choose to a reply. Nothing checks that a suggestion fits; the assistant's reason is its own statement. All updates apply or none: an unknown comment, a comment named twice, a comment of another version, a comment the user resolved, an unknown preset and a preset suggested twice refuse the call. A call cancelled before it records anything, such as while the catalog is read for its suggestions, records nothing, and a retry with the same versions records the answers once; the read of the catalog goes on for the page. The response names each updated comment by `id`, `number`, `status`, `version` and `addressed_revision`, without its thread, so that it cannot outgrow its budget once the notes are recorded.
- Reading open comments, with `list_review_comments` or `wait_for_review`, marks them seen on the page and takes a pending sending (below), reported as `submission:{id,at,comment_count,remaining}`. A read returns the comments in the order of their numbers while they fit in 1 MiB of JSON, and at least one, so that its response stays within every capacity profile. `more` counts those that did not fit, and `next_after` gives the number of the last comment returned: the same read with `after` set to it returns the rest, whatever their status. Numbers are never used again, so a comment added in between comes at the end. A read takes only the comments that it returns, whether it is limited to one slide or stopped by that size: `remaining` counts the other comments of the sending, which stay pending for the next read. These two tools are marked read-only because they change no deck; `open_review` and `update_review_comments` are not, because they open the page and change what it shows.
- None of the review tools waits for the deck: they take no turn in the queue of core calls, and the deck stays free for edits while `wait_for_review` waits. They are not recorded as the deck's `last_operation`. `close_deck` ends the review of the deck: a waiting `wait_for_review` fails with "The deck was closed", and the page says that the deck is closed. `open_review` refuses a deck that is not open, including one closed while the first review starts the page server, so it never returns a URL that does not work.
- `finished:{at,revision}` reports that the user pressed Finish review on the page (below): they want no more changes. It holds while the deck shows that revision and the user has made no new request since. `open_review` and the page report it, or null; `list_review_comments` reports it when it holds; and `wait_for_review` returns it at once, without comments, so that the assistant stops waiting for the page. `next_action` then tells the assistant to report what the review changed and to ask whether the user wants the file. `finished.unsent_resolved`, present when there are any, lists the comments that the user resolved before their last request reached the assistant (below): `next_action` then tells the assistant to read them with `list_review_comments({status:"resolved"})` and to ask the user whether they still want those changes, not to apply them unasked. Such a comment carries `unsent_resolved:true` when the assistant reads it.
- For a call with a progress token, `wait_for_review` reports progress at once and then every five seconds. A client that ends a tool call after a fixed time should reset that time on progress (`resetTimeoutOnProgress` in the TypeScript SDK) or pass a shorter `timeout_seconds`. A cancelled call stops waiting.

The page lists the slides on the left, shows the current slide in the middle and its comments on the right. It outlines the element under the pointer with the element's frame from the document. Along a side shorter than 8 screen pixels, such as the height of a straight connector, an element is found within 4 pixels of its middle; its outline is still its frame. The elements include those that the slide shows from its layout and master, but not their placeholders, which the core does not draw on slides; groups are resolved to slide pixels, flipped ones included; frames are not rotated; hidden elements are left out; and every element that the core draws on the slide has a frame: the core takes at most 256 elements, those in groups included, in a slide, a layout and a master each, and the page takes up to 768. Until the image of a slide has loaded, the slide takes no clicks; if the image cannot be loaded, the page says so and offers to load it again. A click opens a comment form whose target is one of the elements under the pointer, innermost first, the point itself or the whole slide; buttons above the slide comment on the slide as a whole or on the whole deck. A comment on the whole deck asks for a change of the deck as a whole, such as a slide to add at the end. It has no pin and counts on no slide; the list shows it under its own heading whatever slide is shown, first when the list shows all slides, and before the comments of the slide otherwise. When the slide shown has no comment that the status filter lets through, a note says so of that slide, so that it does not deny the comments on the whole deck listed above it. The form names each element by its type and a label: the start of its text as the core draws it on that slide, where a slide number field gives the position of the slide in the deck, as the image shows it, and not the cached text of the field; the first row of a table; the alternative text of a picture; or the title of another element, if it has one. A comment keeps that label as what the user saw. Comments appear as numbered pins in the color of their status:

| Status | Meaning | On the page |
| --- | --- | --- |
| `open` | The user's request, not answered yet | Edit, resolve or delete |
| `addressed` | The assistant changed the deck; its note says what | Resolve, or reopen with a reply |
| `needs_user` | The assistant asks a question or says why it changed nothing | Reply, which reopens the comment |
| `resolved` | The user accepted the answer | Reopen |

The Japanese page calls the status of a resolved comment 解決済み and its button 解決済みにする, so that the button does not read like Finish review (レビューを完了). An open request that has not been sent is marked Not sent on its card. A resolved comment is not sent, and a read lists open comments only, so resolving an open request that the assistant has not read, whether it was sent or not, leaves it undone: the page asks first, as it does before a deletion. The comment then holds `unsent_resolved:true` until a new request opens it again, the card says that it was resolved without sending, and a finish of the review names it (above).

An edit or a reply makes the comment a new request: it is open again and counts as neither seen nor sent. Send to AI, the button at the top, hands the open comments to the assistant: it marks them sent and leaves one pending sending. A waiting `wait_for_review` returns it at once; otherwise the next `wait_for_review` or `list_review_comments` takes it. The page shows whether the assistant is waiting. When it is not, the user tells the assistant in the conversation to apply the comments, and the assistant calls `list_review_comments`.

Finish review, the button beside it, tells the assistant that the user wants no more changes. It is for when nothing is left to send: while a comment is open, the page keeps the button disabled and the server refuses it with 409 and the code `open_comments`, so the user sends, resolves or deletes such comments first; the page's notice names Send to AI first. The button also waits until the image of the slide shown has loaded in the revision of the page: the user finishes what they have looked at, not a revision whose image is still loading or could not be drawn. The page names the `revision` and the `hash` of the deck whose slides it shows. An edit and its undo make a new revision of the same content, which a poll finds without loading the slides again; when the last poll found the content of the slides, the page names the revision of that poll. When the deck has changed since, by an edit of the assistant that the page has not loaded yet, the user has not seen that revision: the server refuses the finish with 409 and the code `deck_changed` and records nothing, and the page loads the new revision, which the user looks at before finishing again. The page asks before it finishes while text typed on the page is not saved, or while questions from the AI have no answer. Finishing changes no comment: an answer of the assistant that the user did not resolve stays as it is. A pending sending, whose comments are all resolved or deleted by then, is dropped. A waiting `wait_for_review` returns `finished:{at,revision}` at once, and so does every later call while the review stays finished, which it does until the user makes a new request (a new comment, an edit or a reply) or the deck changes: after an edit of the assistant, the user looks at the new revision and finishes again. The page shows "Review finished" in place of whether the assistant is waiting. When the assistant is not waiting, the user tells it in the conversation, and `list_review_comments` reports the finish. Finishing again changes nothing.

The form of a new comment, of an edit and of a reply offers Choose parts and Ask the AI for parts. Choose parts opens a gallery of the presets of `part_catalog`, listed by family (charts and diagrams) and category; a Japanese page gives the categories Japanese names, while the names of the presets and the text of their samples stay in English. A search looks through the IDs, the names and the category names. Each preset shows a sample picture, labelled as a sample, that the core draws from the synthetic example of the catalog: it shows the form of the part, not facts. The user chooses up to three presets, which the form shows by name and category and which the user can take away. They go with the request, and the text says what to do with them. Ask the AI for parts adds a request for two or three candidates with their reasons to the text; the assistant answers it with `suggestions` (above), which the page shows as samples with the reasons and a box to tick, on the latest answer of a comment that waits for the user. Reply with the chosen parts opens a reply that carries the ticked presets and a few words that the user can change. A comment asked again meanwhile from another tab, which its card may not show yet while the user types in another form, takes no such reply: the page opens none, draws the card as it is now and says so. A reply that carries presets needs text, and the server refuses one without (400). An edit names the presets of the request as its form holds them: none takes them away, and an edit that names none keeps them. A comment asked again without a reply ends with the assistant's answer; its edit adds the request anew after the answer, and the presets of the last request go with it unless the edit names others. The thread shows the presets of each request with their samples. The page treats the presets chosen in a form as it treats typed text: while they are not saved, Cancel, Escape, opening the form of another comment, Finish review and closing or reloading the tab ask first; presets changed while a form is being saved stay in it; a form whose save is refused keeps them; and when the deck is closed, the page lists their IDs with the text to copy and closes the gallery, or keeps it from opening when the catalog is still being read. A reply that Reply with the chosen parts opens counts as unsaved from the start, though the page filled in its words. The gallery can be opened while a form is being saved. The form then stays from the click on Choose parts, while the page reads the catalog, until the gallery closes, whatever the save answers, and Attach gives it the presets chosen in the gallery, even one that the form lost meanwhile, as when a refused save starts the form again from the comment as it is now, takes away those that the user took away in the gallery, and keeps those that the form took in meanwhile, such as the presets of a request asked again. A new comment whose add comes back while the gallery is open on it becomes the edit of the comment just added, and the form of a comment found deleted becomes a new comment; the gallery goes with either, and with a new comment that the user gives another place while the page reads the catalog. Presets beyond three are not dropped, when the form of a deleted comment joins a new comment that holds presets already or when Attach adds to presets that the form took in: the page writes their IDs at the end of the text and says so.

The page reads the presets from `GET /api/decks/<deck_id>/parts`, `{note,max_per_request,presets}`, each `{id,name,category,category_name,family}` and, where the catalog has them, `use_when` and `avoid_when`, which the gallery shows when the pointer rests on a preset; and a sample from `GET /api/decks/<deck_id>/parts/<preset_id>`, a PNG at most 640 pixels on the long side. The server reads the catalog once. It draws the samples of a category together, when the first of them is asked for: four presets to a core call, one page each, on a document of its own that no tool sees and that it drops once drawn. Like a page of the deck, each of these calls is a read-only caller named `review_page`. A call that the core refuses is split down to one preset, so that only a preset that cannot be drawn fails; a call that fails because the core is busy, out of time or cancelled is not split, and the page asks again later; the samples that the calls before it drew are served all the same. The server keeps up to 24 MiB of samples and the page keeps those it has shown while it is open. A request whose presets include an unknown ID, or more than three, is refused with 400; a preset named twice counts once. A comment stores the IDs, and so does the comment file. A review service without part presets, which the MCP server never is, answers these requests with 404 and the code `parts_unavailable`, and refuses requests and answers that carry presets the same way.

The page asks the server for the state of the deck every 1.5 seconds, or every 5 seconds while its tab is hidden. When the revision changes, it loads the frames and the images of the slides again, so the assistant's edits appear without a reload; the polls go on while an image loads. The server keeps the image of a slide under what the slide shows (its fingerprint) and the options it is drawn with, so the core draws again only the slides that the change touched; an edit of notes or a title, or slides that change places, draws nothing. An image that the core drew smaller than asked, to fit its batch into the output limit, is kept for its revision only. While the user is in the form of a comment, the cards wait, also when the slide shown is removed; they are drawn again when the form closes, or at the next poll once the user is out of the form. The heading over waiting cards leads to the slide on which their comments are by then, and pointing at such a card frames the element that its comment is on by then. The page itself does not scroll. The answer to a change from the page carries the `version` of the list after the change and, for a comment, the comment as stored. Until its next read of the list, the page holds the comment as stored, but only while its last read is older than that version: a read made after the change, by a poll while the answer was on its way, holds the change already, and may hold newer ones, such as an answer of the assistant, that the comment as stored would undo. The images are PNG files that the core renders as `preview_presentation` does, at most 1280 pixels on the long side and four slides per core call. The core refuses a call as a whole when one of its slides cannot be drawn, such as a slide with a chart whose labels do not fit, so the server renders the slides of a refused call again in smaller calls, down to one slide: only the slide that cannot be drawn shows its reason. A call that fails because the core is busy or out of time is not split. Each of these core calls is a read-only caller of its own, never a part of the tool call that opened the review: it waits for its place in the core lanes under the same busy timeout as a tool call, a tool call that cannot wait meanwhile gets a busy reply that names it `review_page` as `active_tool`, and `get_deck_summary` does not report it as a change in progress. The server draws nothing more of a revision that the deck no longer shows, not even the rest of a refused call: once a call of the assistant has changed or closed the deck, the core calls for the revision before it are cancelled, whether they wait for their place in the core lanes or run, so that their places go back to the assistant's edits and previews. The server keeps the images of the current revision, up to 48 MiB, and drops those of an earlier one. The page keeps up to 16 MiB of them, the least recently used going first but never the image of the slide shown, and shows copies 336 pixels wide in the slide list; a new revision drops both. An image that does not come because the deck changed meanwhile, or a thumbnail that does not come because the core is busy, is asked for again at the next poll. An image that fails, or has not come after two minutes, shows the reason and a button to try again.

Text that the user types stays until it is saved or thrown away. Text typed on while a form is being saved stays as well: after a change, in its form; after a reply or a new comment, in a form that edits what was just saved, which the user can save again. An edit or a reply names the `version` of the comment that its form was opened on. When the comment has been saved again since, from another tab for example, the server refuses the save with 409 and the code `comment_changed` and stores nothing, so a save that arrives after a newer one cannot bring the older text back. A save that no longer fits the status of the comment is refused the same way: an edit once the assistant has answered the comment or it was resolved, neither of which makes a new version, and a reply once the comment is open again; so is resolving a comment that is resolved already. An action on a deleted comment gets 404 and the code `comment_gone`. The page then shows the comment as it is now and keeps the text in the form that fits it: an edit of the request while the comment is open, which replaces the request that is there now, and otherwise a reply, which opens the comment again. The user checks it and saves again, and that save names the current version. A form whose text the user has not changed closes instead. The text of a deleted comment goes to the form of a new comment: on the same element while the slide still has it, or else at the same point or on the whole slide; the user adds it or cancels. A form whose comment the page reads as deleted before the user saves does the same when the cards are drawn again: at a poll once the user is out of the form, or when the user shows another slide or changes the filter. The card of a comment being edited stays in the list whatever slide is shown and whatever the filter, under the heading of its slide when that is another one, so that its form and the text in it stay in reach. A form also opens on the comment as the page last read it, which can be newer than its card while the user is in the form of another comment, and as the kind that fits its status. A form sends one save at a time: its button stays disabled until the answer comes. Resolving and deleting take no version; while the form of a comment is open, its card offers neither. While the deletion of a comment is on its way, its card offers nothing, so that no form opens on a comment that is going away and takes text that the deletion would throw away; a deletion that fails gives the buttons back. A new comment that the user gives another target or place meanwhile keeps its form and its text. A new comment being written stays while the user looks at other slides; if a new revision removes its slide, a click on a slide gives the comment a new place, and an undo that brings the slide back gives it the one that the user chose. A new comment is added only while its slide is still as the page showed it when the user chose the target. With the frames of each slide, the page gets a `fingerprint` of the slide, a hash of what its image is drawn from: the elements and the background of the slide, its layout and master and whether it hides the graphics of the master, the theme, the slide size, the embedded fonts that text is drawn with (those whose license is acknowledged) and, when the slide shows its page number, that number. The title, the notes and the review data of the slide are not drawn: a new title or new notes do not change the fingerprint. The page sends the fingerprint that the slide had when the target was chosen; when the slide has changed since, by an edit of the assistant for example, or the deck no longer has the slide or the element under the ID that it had then, the server refuses the comment with 409 and the code `slide_changed`, and stores nothing. The page then shows the slide as it is now and keeps the text. It chooses the same element again while the slide still has it, and otherwise the point that was clicked, or the whole slide, never another element; the user checks the target and adds the comment again. When the slide itself is gone, the user chooses another place. An edit of another slide does not refuse the comment, unless the slide shows its page number and the edit changes its place in the deck, as adding or removing a slide before it does. Cancel, Escape and opening the form of another comment ask before they throw typed text away, and a key that an input method takes, such as Escape that cancels a conversion, does nothing on the page. The browser asks before the tab is closed or reloaded with such text, and when the deck is closed, the page shows the text to copy.

The server keeps the comments in its process. With `--output-dir`, it also writes each change to `aislide-review/<deck_id>.json` in the output folder, `{format:"aislide.review",version:1,deck_id,title,updated_at,note,finished,comments}`, through a temporary file that it renames; the file never holds the token. `finished` records the last Finish review as `{at,revision}`, or null once a new request has taken it back; the deck may have changed since. `saved_to` names the file (`null` without `--output-dir`), and `save_error` reports a write that failed. The file is a record for the user: the server does not read it back. In it, the ID `""` stands for a slide or an element that a changed report no longer has. A deck that is opened again or recovered has a new handle, so its review starts empty. A deck has at most 200 comments, a comment or a note at most 2000 characters, a request at most three part presets, a first request at most three images, and an answer at most three suggestions with a reason of at most 240 characters each; a request from the page is at most 64 KiB, and an upload of an image at most 2 MiB.

Only this machine reaches the page and its data:

- The server listens on 127.0.0.1 and answers only requests whose `Host` is `127.0.0.1:<port>`. A web page that rebinds a name of its own to that address (DNS rebinding) gets 403.
- Data requires the token in the `X-AISlide-Review-Token` header (401 otherwise). A page of another origin cannot read the token from the URL, and a request whose `Sec-Fetch-Site` is not `same-origin` gets 403. A change of comments also requires `Origin: http://127.0.0.1:<port>` and `Content-Type: application/json`.
- Every response carries `Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' blob:; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'`, `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `Cache-Control: no-store`, `X-Frame-Options: DENY` and same-origin opener and resource policies. The page loads nothing from elsewhere, and it puts every text from the deck or a comment into the page as text, never as markup.
- Whoever has the URL can see the slides, change the comments and have the page read image files of this machine by their paths (see [Images in requests](#images-in-requests)) while the server runs: treat it like a password. Neither the page, a render for it nor a waiting `wait_for_review` keeps the process alive: when the MCP connection ends, the page server closes its connections, the renders under way are cancelled, and the URL stops working. A comment file being written is finished. A new process has a new port and a new token.

### Images in requests

The form of a new comment, on a slide or on the whole deck, and the edit of a first request that the assistant has not answered take up to three images, apart from the three part presets. The user attaches them with Attach images, which opens the file picker; by pasting into the text when the clipboard holds image files and no text, such as a screenshot; by dropping files on the form; or by writing the full path of an image file in the text, in quotes or 「」 when it holds spaces. The page reads only the paths that the server can read, which the state of the page names in `path_style`: from the drive on Windows (`windows`), such as `C:\Pictures\logo.png`, and from the root elsewhere (`posix`), such as `/Users/me/logo.png`. A drive starts a path wherever it stands, as in `画像はC:\Pictures\logo.png`. A path from the root starts after a space, a mark or a bracket, never within a word of any script, and names a folder before the file: a `/` within a word belongs to a relative path, such as `素材/logo.png`, or to a path that a space cuts, and the rest read as a path of its own could name another image on this machine. The extension ends a path when a space, a mark or a letter of another script than Latin follows it, as a particle does in `C:\Pictures\logo.pngを`, unless the word goes on to a `\` or a `/`, as the name of a folder does. The page reads such a path once the typing pauses, and at the latest when the form is saved: the save waits for the images on their way, those of paths written meanwhile included. When an image could not be attached while the save waited, the save stops and says why; saved again, the comment goes without that image. A path that the text of the request held already, or that the form tried before, is not read again, and the page never reads a path from an answer of the assistant. A reply and an edit of a later request carry no images: images go with the first request only, before the assistant answers it.

The page takes PNG, JPEG, WebP, GIF and SVG images, which it tells apart by what the file holds rather than by its name, as the server does when it reads a path, and converts each before it uploads it. It draws a PNG, JPEG, WebP or GIF image anew, at most 1568 pixels on its longest side: a JPEG image stays JPEG, and another image becomes PNG, or JPEG on white when the PNG would be larger than 1 MiB; a GIF image keeps its first frame. Drawing the image anew leaves out the metadata of the file, such as where a photo was taken. An SVG image of at most 256 KiB is kept as it is, with a PNG preview of 512 to 1568 pixels on its longest side that the page and the assistant see in its place; the server never serves the SVG image itself to the page. The preview takes the size that the image gives itself, with width and height in absolute units or with one of them and the shape of its view box, and 1024 pixels on its longest side for an image that gives only a view box; an image without a view box shows what a browser shows of it, at the size that it gives, 300 by 150 pixels for what it does not give, and its preview scales that evenly. The page reads the size from the image rather than from the browser, as browsers differ in the size that they give an SVG image without one of its own. The form shows each image with its name and a button that takes it away, in the order in which the user attached them, however long each upload takes, and the thread of a comment shows the images of its first request, each shown large on a click. Images count as unsaved, as typed text does: Cancel, Escape, opening another form, Finish review and closing the tab ask first, and images uploaded for a form that is thrown away are dropped. The file picker holds the form that it opens on, as the gallery of parts does, until it gives its files or is dismissed: a save or an add that comes back meanwhile leaves the form open, as the edit of the request or of the comment just added, a form whose comment is deleted meanwhile becomes a new comment, and the files chosen go to that form. A form whose comment the assistant answers meanwhile lets go of the images that it took in and says so; a form whose request was saved from another tab meanwhile holds the images of the request as that save left them, with the images that the user took away or attached in the form, so that saving it deletes only the images that the user took away; a reply form that turns into the edit of a request holds the images of the request; a form whose comment was deleted gives them to the new comment with its text, up to three with the images that the new comment holds, and names those that did not fit; and when the deck is closed, the page lists their names with the text to copy, though not the images.

`POST /api/decks/<deck_id>/attachments` takes `{name,mime_type,data,preview?}`: `mime_type` is `image/png`, `image/jpeg` or `image/svg+xml`; `data` is the image as base64, at most 1 MiB for PNG and JPEG and 256 KiB for SVG; and `preview`, `{mime_type:"image/png",data}`, comes with an SVG image only. The server checks the format and reads the size from the header. An SVG image is UTF-8 text with an `svg` root element, which may have a prefix that its start tag binds to the SVG namespace (`<s:svg xmlns:s="http://www.w3.org/2000/svg">`), as browsers and the core read it, and declares no entities. The server answers 201 with `{attachment:{id,name,mime_type,width,height,byte_length}}`, or 400, 413 or 415 with the code `attachment_invalid`. `name` keeps the last part of a path, without control characters, at most 120 characters. The image then waits for a comment, at most twelve images of a review at once, of every tab of the review. Each open page names the waiting images that its forms hold whenever it reads the state, every 1.5 seconds, or 5 in a hidden tab, with `GET /api/decks/<deck_id>?holding=<id>,<id>`; the form that uploads an image holds it from the start. Beyond twelve, the oldest image that no page has held for three minutes, such as one of a tab that was closed, gives way to an upload. While pages hold all twelve, the upload is refused with 409 and the code `attachments_waiting`, which the page shows: an upload in one tab never takes away an image that a form of another shows. `GET /api/decks/<deck_id>/attachments/<id>` serves the image, or the preview of an SVG image. `POST` there with `{action:"discard"}` drops an image that waits, and refuses one that a comment holds with 409 and the code `attachment_bound`. A new comment or an edit names its images in `attachments`, at most three IDs, each counted once. An edit of the first request replaces them: `[]` takes them away, and an edit without `attachments` keeps them. An image that the server no longer keeps, such as one that gave way, or one that another comment holds, is refused with 409, the code `attachment_gone` and the IDs in `missing`, which the page takes away from the form. Images that a reply or an edit of a later request names are refused with 400 and the code `attachments_closed`. An edit that leaves an image out deletes it, and so does deleting the comment.

`POST /api/decks/<deck_id>/files` with `{path}` returns the bytes of an image file whose path the user wrote, with its type, for the page to convert as it does a dropped file. The path is a full path on this machine, from the drive on Windows, of at most 1024 characters; quotes around it are dropped. The server reads no network share (`\\server\share\...`, `//server/...` or a drive mapped to one, 403). It follows each link on the way itself, once it has read where the link leads, so that a link to a network share is refused before the system connects to the share, as the system would to follow the link (403). A path through more than 32 links is refused, as links that lead to each other would never end (400). The server reads the file that it checked: when a link has taken the place of a folder on the way, or of the file, meanwhile, it stops (400). It reads a file only when its content is a PNG, JPEG, GIF, WebP or SVG image, whatever its name (415), of at most 20 MB, or 256 KiB for SVG (413), and answers a missing file with 404. Each refusal has the code `file_unreadable`. Like every call of the page, this one needs the token of the review URL and no other key: whoever holds the URL, the user and the assistant that gave it to them, can have the server read an image file anywhere on this machine, outside the folders of `--asset-dir` that bound `register_assets`.

The read that marks a comment seen, by `list_review_comments` or `wait_for_review`, shows the images of its first request while the assistant has not answered the comment: after the JSON text, an MCP `image` block per image, PNG or JPEG, with an SVG image as its preview. `images` names them in that order, each `{attachment_id,comment_id,name,mime_type,width,height,source_mime_type?}`, where `source_mime_type` names an SVG image. A response that holds images stays within 4 MiB, the text included, with the entries of `images` and their copy in `structuredContent` when the response has one: the images that do not fit are named in `attachments_not_shown`, and `next_action` says to see them with `list_review_comments({deck_id,attachment_ids})`, which shows images of requests again in the same way. An edit of the request makes it unseen, and the next read shows its images again; so does a reply that reopens a comment that the assistant has not answered, such as one that the user resolved before the assistant read it. Once the assistant has answered a comment, it saw the images with the request, and a read does not show them again. With review mode on, `register_assets` also takes `{deck_id,review_attachment}`, the ID of such an image, beside files and bytes, and adds `attachment_id`, `comment_id` and `place_with`, the call that places it, to the asset: a PNG or JPEG image as uploaded, with the width and height that the core reads from it, at most 4096 pixels, for the operation `add_picture` (`apply_operations: add_picture`), which takes PNG and JPEG only; an SVG image as SVG for the tool `add_asset`, which keeps it as a vector with a PNG fallback, when the core takes its content; and otherwise, as for an SVG image with elements that the core does not keep, or one that it does not read as XML, such as one that declares a document type (`<!DOCTYPE svg ...>`, which drawing programs often write), its PNG preview for `add_picture`, with `source_mime_type` naming the SVG image. Another failure of the core, such as a cancellation, registers nothing. They count toward the limits of the asset registry, 32 assets and 64 MiB, and an image registered twice gives the same asset; the tool does not place them. An image is the user's material or reference, not a verified fact: nothing checks what it shows or whether it may be used.

The server keeps the images of a review in its process, at most 128 MiB, and refuses an upload beyond that with 413 and the code `attachments_full`. With `--output-dir`, it writes each image that a comment holds to `aislide-review/<deck_id>/`, beside the comment file, as `<id>.png`, `<id>.jpg` or `<id>.svg` with `<id>.preview.png`, and deletes the files with the image; the comment file names the images of each request. The files stay when the deck is closed. `save_error` reports a write or a deletion that failed: the server tries it again at the next change of the comments or of their images, and the error stays until no file is left to write or delete.

## Guided Authoring

| Operation | Inputs | Result |
| --- | --- | --- |
| `best_practice_profiles` | None | Four purpose-specific English profiles and default color |
| `best_practice_guide` | `profile_id` | English common/profile guide, pattern capabilities, limits and Rust-derived `GuidedInput` schema |
| `validate_guided_presentation` | `input: GuidedInput` | Pure preflight `{ready,issues,diagnostics?,warnings?,warnings_omitted?,review_required,expression?,semantic_truth_verified:false,office_visual_parity:false}`. Slide problems from every slide are collected in `issues`, each led by the input's slide ID and the part field path (or the slide's own `field`), and in `diagnostics` (`{code,slide_id,preset?,path?,field?,evidence_ids?,message,measured_px?,available_px?}`): a text that does not fit at its fixed size (`PART_TEXT_OVERFLOW`, `PART_MISSING_GLYPHS`) or on the finished slide (`LAYOUT_TEXT_OVERFLOW`, `LAYOUT_MISSING_GLYPHS`), and a part that cannot be created (`PART_INVALID`, with `path` for a diagram node or group outside the canvas and for a chart label with a line break). Through MCP the one-line and three-line rules of part texts and the paired item counts of comparison panels are `PART_INVALID` diagnostics here, while `create_guided_presentation` rejects them. `warnings` (`SOURCE_LINE_SHORTENED`, `SMALL_TEXT`, and for a `diagram/custom` part the graph findings `GRAPH_LABEL_OVERLAP`, `GRAPH_LABEL_BORDER_OVERLAP`, `GRAPH_EDGE_LABEL_WRAPPED`, `GRAPH_NODE_LABEL_SHRINK_LIMIT`, `GRAPH_NODE_LABEL_SHRUNK`, `GRAPH_NODE_DETAIL_SHRUNK` and `GRAPH_NODE_PADDING`, see [Graph Diagnostics](#graph-diagnostics)) do not change `ready`; at most 200 are listed, and `warnings_omitted` counts the rest. `expression` is the deck's part mix: `{slides,parts:[{preset,slides,instances}],other_presets?,longest_runs:[{preset,slides,first_slide_id,last_slide_id}],relationship_diagrams,relationship_presets,without_parts,note}`, information for review and never a quota |
| `create_guided_presentation` | `id`, `input: GuidedInput` | New `{document,validation,profile_id,model_inference:false}`; no existing document or file is replaced |

Profiles are `consulting-decision`, `technical-explainer`, `event-talk`, and `status-report`. The [guided authoring contract](authoring/README.md) defines the evidence, headline ledger, numeric JSON pointers and decision issue fields. All actual document behavior is computed in Rust; no model or source URL is contacted. `ready` means compilable input and measured text layout, not factual or semantic verification. Notes and creation records require privacy review before redistribution.

Optional `input.authoring` controls reading/projection context, comfortable/compact density, standard/relaxed spacing, body font floor (12-40 scene pixels), headline size (28-64) and font family. Omission preserves legacy typography; `{}` opts into profile defaults. Supplying only `headline_style`, `slide_limit` and/or a `ledger_notes` mode does not activate typography overrides. Existing `brand_color` remains the palette override. These are creation settings, not a retained styling policy for later part regeneration.

The body floor applies to content, including matrix cells, chart data labels,
Sankey labels, journey stages and agenda metadata. Only diagram group headers,
edge labels/badges and `flow/cards` step-number pills retain their fixed sizes
while still using the requested font family. This is a semantic exception, not
a general exemption for short or low-height text. A diagram's edge label (`label_font_size`, 16 when omitted),
edge badge (`badge.font_size`) and group heading (`header_font_size`, 18 when omitted) below the floor are not raised: validation and creation list each as a `SMALL_TEXT`
warning with its path, its drawn size and the size to ask for (the floor divided by the scale the part is drawn at, an estimate; for a badge or a group heading it also gives the `badge.size` or `header_height` that size needs, which `validate` and, for a badge, the layout check of the finished slide require),
and `preflight_presentation` words the finding the same way. Without typography overrides,
briefing text retains the legacy 12px floor, including step pills; explicitly
small diagram annotations can remain below 12px.
Frame padding scales with resized content; pictures and small square/circular
markers are contained and centered in their scaled slots without changing
their aspect, and picture crops remain unchanged. Text scales by the smaller
of the two axis factors, within 8-120px: the font size of each element and,
with it, the sizes written on its rich runs (up to 400px) and paragraph spacing
given in points. The heading and detail of a diagram node and the heading of a group are
such runs, so they are drawn at the scaled size, like edge labels; the same
holds for `add_part` on a `preset-visual-content` layout and for `update_part`
of a part without `layout`. Guided creation keeps a run that was at least 12px
on the part canvas from ending below 12px. Text that still
does not fit rejects creation rather than silently shrinking body text.

Generated page footers use a native `slidenum` field plus the AISlide-owned
`aislide_slidetotal` cached field. Structural transactions, including imports,
reordering and removal, update these managed footers; `refresh_fields` also
refreshes them. Field identity survives native export/reopen and Undo restores
the previous caches. Ordinary page-like user text is not rewritten. The total
is maintained by AISlide, not an Office-calculated total-pages field; changes
made solely in other applications may need an AISlide field refresh.
New generated field IDs use DrawingML `ST_Guid` lexical form (`{UPPERCASE-UUID}`);
native field IDs already in a source are retained. Managed `slidenum` and
`aislide_slidetotal` do not produce `FIELD_CACHED_TEXT`; date/time and unknown
fields still report that they use stored display text.

Page footers are now dynamic-field text, not freely replaceable labels.
`replace_text_content` cannot modify or remove the field runs. Use
`refresh_fields` for their caches, or `set_text_style` on the authored source
for font/bold styling; it retains the field IDs and kinds.
`set_rich_text` rejects replacement of field-bearing paragraphs even when the
caller retains those IDs. After native reopening the style, the frame and the
padding of such a text can change as those of any other text, also with
`resize_canvas`, `replace_font` or a design preset: its fields stay fields with
their IDs, kinds and values. A document that keeps the reading of an earlier
version ([above](#inherited-text-styles)) changes the style only where AISlide
wrote the text itself and refuses it for the others.

Numeric evidence declarations cover factual data, not recognized layout/style
positions: root column counts and body sizes for their supported preset kinds,
comparison-panel body sizes, and diagram header dimensions, padding, label
sizes and manual edge waypoints are not factual claims. Numeric chart/measurement
values still require evidence or a declared assumption. The newly recognized
style exclusions are role/path-specific, not a global exemption for matching
key names. Existing geometry/binding exclusions, including supplied map
latitude/longitude positions, remain unchanged; coordinate authenticity and
prose quantities still need human evidence review.

The groups and charts that guided creation, a report or `compose_slide` draws
receive deterministic accessibility descriptions
from supplied titles, subtitles, labels, axes, categories, series/values and
diagram connections. Where a part has no title, that of the slide stands there. Descriptions omit repeated title/subtitle labels and empty
connection sections. Matrix, RACI, heatmap and Harvey-matrix descriptions retain
row/column associations rather than only listing flattened labels.
The descriptions are written in the language of the guided input: Japanese
text for `language: "ja"` (`題名。ラベル：利用者、アプリ。つながり：1.
利用者からアプリへ：開く。`), and English headings for every other language
(`Title. Labels: User; App. Connections: User -> App (open)`). A report and a
composed slide in a deck without a guided input name no language: Japanese words
on the slide give the Japanese form. A connection
leaves out what has no label: an unlabeled edge has no `()`, an unlabeled node
leaves its end out (`from User (open)`, `to App (open)`; `利用者から：開く`,
`アプリへ：開く`), and an edge between two unlabeled nodes is its label alone.
An edge that would leave only one node's name, or nothing, is not listed.
A `flow/sequence` part names its participants and then its messages by number
in the order they are sent: `題名。参加者：利用者、アプリ。メッセージ：1.
利用者からアプリへ：開く。2. アプリから利用者へ（応答）：表示。` and
`Title. Participants: User; App. Messages: 1. User -> App (open); 2. App ->
User, reply (show)`. A message of a participant to itself reads
`アプリの内部処理：確認` and `App -> itself (check)`, and its reply to itself
`アプリの内部処理（応答）：確認` and `App -> itself, reply (check)`.
The ten presets that choose their text size (`gantt-chart/schedule` to
`list/code`) are described by what they say and not by a list of their labels:
a schedule by its period, its tasks with their dates and states and its
milestones, a check matrix row by row with the words of its marks, a quadrant by
its axes and the place of each item, a checklist by status, an organization
chart by who reports to whom, a code block by its length, its highlighted lines
and its remarks (the code itself stays text on the slide).
Picture/icon `alt` is retained. Titles are bounded to 500
Unicode scalars and descriptions to 4000; overlong descriptions carry an explicit
truncation marker and do not alter source data. This metadata is a starting
point for human accessibility review, not model inference or certification.

Such a description carries `generated: true` in the slide's
`review.accessibility`, and `update_part` writes the descriptions of a part's
root group and charts again from its new definition. So does any other edit
of what the description tells, such as `update_chart`, a text in the diagram,
the title of the slide where the description begins with it, or a changed report.
What is told from the definition alone, such as the cells of a matrix or the
messages of a sequence, follows only the definition, and a drawing keeps its
description after `detach_part`. A description that a
client writes or changes is the user's: a
`transaction` (SDK `transact` and `replaceDeck`, MCP `apply_transaction`) and `set_accessibility`, alone in the core and the SDK or in a batch,
keep `generated` only on a description that they leave exactly as it was, at
the same element of the same slide. A deck read with MCP `get_document` therefore
goes back through `apply_transaction` unchanged, while a changed title, description
or `decorative` drops the mark, so `update_part` keeps the user's text; a
client cannot mark its own text as generated. This holds for a description
written back to the core's text, too: once a client has changed a description,
`update_part` does not tell it by its text. The operation `set_accessibility` does not
accept `generated`, and Undo restores the mark.
The mark is not saved in the PPTX. `open_presentation` (SDK `openPresentation`) gives it back to each description of a group
or a chart that equals the description that the core writes for it,
and the rules above apply from then on. The comparison accepts
the Japanese and the English form, whatever the language of the deck.
`update_part` then writes the description again: in the language of the creation
record (`guided_record`) where the document keeps one, otherwise in the
language the description is in. No other way of opening a
document gives it back: Studio, SDK or MCP recovery keeps the marks that the
document was stored with. A description that an earlier version of AISlide
stored without the mark is therefore the user's, and `update_part` keeps its
text. To have the core write such a description again, export the presentation
and open the PPTX before the next `update_part`; use `set_accessibility` to
correct a description that `update_part` has already kept.

`authoring.ledger_notes` is `full` (default, byte-for-byte legacy note text),
`summary` (speaker text first, separator, readable question/claim/evidence
references), or `none` (speaker text only, empty when not supplied).
`speaker_notes` allows 4000 Unicode scalars per slide; complete notes allow
8000 including all generated text and separators, with no silent truncation.
The full ledger repeats the pictures of a slide, and one icon is about 6000
characters of base64. MCP therefore uses `summary` for an input with
[icons by name](#icons-by-name) that sets no `ledger_notes`. An input with
prepared pictures needs `summary` or `none` set.
Summary/none preserve the complete typed creation input, excluding duplicated
speaker notes, in `document.guided_record:{version:1,input}`. Retrieve it via
MCP `get_document` or SDK `session.document.guided_record`; it also roundtrips
through session copies and the PPTX's AISlide Custom XML. The separate
record is capped at 1 MiB serialized JSON; total provenance XML remains capped
at 2 MiB, and summary/none creation rejects input whose escaped provenance would
exceed it. Stored records are validated structurally (XML 1.0 characters in
strings and keys, at most 30 nesting levels below the provenance root, exact
reread of the generated XML including CR); guided content checks run
only at creation. Removing `/guided_record` also removes it from the
PPTX output. `inspect_document` (MCP `preflight_presentation` with `checks:["personal_data"]`) scans the record and managed part metadata, discloses `aislide_provenance`, `managed_parts` and `stale_parts` counts on `definition` findings, and `export_clean_copy` removes the record when `definition` or `notes` is selected and always detaches `stale` part definitions so pre-edit spec text is not retained. `definition` also removes all other metadata of AISlide (leaving visible slide elements editable while detaching `update_part`/`update_graph` regeneration). `unused_media` counts every part that no slide shows or uses, not only images: also charts and their workbooks, which PPTX files exported by AISlide before issue 214 was fixed can still hold after a chart was changed or deleted. Selecting it in `export_clean_copy` removes them. Whatever the selected categories take out, its own data goes too. `none` does not redact evidence
from the file. The record is captured at creation, not automatically updated
after edits or authenticated as truth.

`authoring.headline_style` is `sentence` (default) or `keyword`.
Keyword mode waives only Japanese consulting headline length and adjacent
sentence-form variation checks. Valid `sentence_form`, logical support,
evidence, numeric declarations, forbidden dash/self-reference checks and the
consulting numeric-claim limit still apply. `authoring.slide_limit` is an
integer 32-128, default 32; actual slides must number 1 through that limit and
fit the selected capacity profile. For a 39-page technical outline use
`profile_id:"technical-explainer"` with
`authoring:{headline_style:"keyword",slide_limit:39}`; this sets a ceiling,
not a request to generate missing pages. Omitted options retain prior behavior.

All profiles accept `native-part` with an existing `PartSpec`. Consulting multi-page inputs require 3-6 stable issues, an opening `C02` summary and closing `C03` decision grid. Both are dedicated native templates with purpose-sized columns; analysis references must point to real body pages. The 48-item consulting catalog is selection guidance with explicit `native-template`, `composition-required`, or `guidance-only` status, not 48 implemented automatic templates.

MCP exposes `best_practice_guide`, which returns the profiles when it gets no `profile_id`, and the two operations below it. It allocates an opaque new `deck_id` only after successful validation and cancellation checks, within the existing eight-deck limit. File output still requires a separate `export_file` call. SDK creation returns `{session,validation,profile_id,model_inference:false}` through `client.createGuidedPresentation(id,input,options?)`; getter/validator methods are `bestPracticeProfiles`, `bestPracticeGuide` and `validateGuidedPresentation`. Use the returned revision; creation and later manual edits are not a continuously maintained semantic-proof record.

MCP also keeps the guided inputs it validated, so that a deck is sent once and a correction sends only the slides that change. `validate_guided_presentation` returns `input_id`: `gi-` and the first 16 hex digits of the SHA-256 of the input's JSON. The server keeps the four inputs validated last, each up to 8 MiB, in memory until it restarts; a larger input is validated and gets no `input_id`. `create_guided_presentation({input_id})` creates from the stored input. `validate_guided_presentation({input_id,replace_slides})` replaces whole slides of the stored input by `id` (1-32 slides), validates the result and stores it under a new `input_id`; the other slides and fields stay as stored. The same call takes the other changes, alone or together, in this order: `remove_slides` (IDs), `replace_slides`, `add_slides` (1-32 whole slides, at the end, after the slide that `add_after` names, or first with `add_after:null`), `slide_order` (the ID of every slide once), `remove_evidence` (IDs), `put_evidence` (entries that replace the one with the same `id` or are added) and `set` (`profile_id`, `title`, `audience`, `purpose`, `governing_message`, `language`, `brand_color` and `issues`, each replaced whole, and the named options of `authoring`). An input can therefore be sent in parts: the fields with the first slides and their evidence, then `add_slides` with `put_evidence` on the `input_id` of the call before; `issues` name what an unfinished input still lacks. A change that repeats an ID or names one that is not there is refused as a whole, and the stored input stays. Icons by name are kept by name beside their pictures: when `set` changes `brand_color`, the icons of every slide get the new color, as in the same input sent whole. Each call takes exactly one of `input` and `input_id`, and an unknown `input_id` is refused with the instruction to send the input again. Validation reports an input that breaks a document rule and still stores it; creation from that `input_id` is refused with the rule and its path. The core operations and the SDK are unchanged, and core validates on every call: what the reuse saves is sending and writing the same input again. With `plan_id` both tools add `plan_alignment`; see [Proposal Mode](#proposal-mode).

## Metadata Parts

| Operation | Request fields besides op | Result |
| --- | --- | --- |
| `part_catalog` | None | Version, 145 presets (including five interactive prototypes; a preset may carry search `keywords`, one whose boxes look like the cards of the deck `boxes:true`, one that says by a color which values are good and which are bad `signals:true`, and one whose words stand in the middle of their boxes `centered:true`), `related` (parts a preset does not cover: the managed `diagram/custom` graph with keywords, use_when/avoid_when and an `add_part` example), Rust-derived `PartSpec` schema, style and default bounds |
| `create_part` | `id`, `spec`, optional `theme`, optional `look` | Validated ordinary `Element::Group`; does not create persistent metadata. `look` is described under [Parts With Boxes](#parts-with-boxes) |
| `insert_part` | `document`, `expected_revision`, `slide_id`, `id`, `spec` | Atomic `TransactionResult`, including part metadata and undo receipt |
| `update_part` | Same as insert | Regenerates a current metadata part; retains placement unless an explicit layout changes it. An unchanged specification changes nothing: the document keeps its revision and hash |

`PartSpec` is `{version:1, preset, title, subtitle?, data, layout?}`. The data of `diagram/custom` has a `title` and a `subtitle` of its own in `data.graph`. Where the part has a blank one it takes that of its data, wherever a `PartSpec` is given, and answers and saved files have it in both places; two different texts are refused. The IDs of the general presets are `<category>/balanced`, `<category>/focus` and `<category>/labeled`; not every category has all three. Three additive open-list IDs are described below. Root IDs are nonempty and at most 40 characters; title/subtitle limits are 80/120. The catalog provides a valid synthetic example for every preset. Unknown fields and unsupported preset/data combinations fail.

| New preset | Structure | Items |
| --- | --- | --- |
| `list/rows` | Aligned heading/detail rows, without automatic numbering | 2-8 |
| `list-horizontal/columns` | Open columns for equal-status concepts | 2-4 |
| `list-enumeration/grid` | Unordered text grid: two columns through four items, otherwise three | 2-8 |

These use native text with `@dk1` headings and `@dk2` detail, without enclosing
rectangles, accent rails, icons or position-based colors. They accept the same
`items` data and layout overrides; label/detail limits remain 48/120 Unicode
scalars and measured fitting can still reject dense text at the 12px floor.
Their catalog entries add optional `recommended`, `use_when` and `avoid_when`
metadata. Consumers must not assume every category has exactly three presets.
Studio sorts recommendations first and selects them on the first visit to a
category, while retaining explicit legacy selections, drafts and existing
instances. There is no automatic migration or deck-wide rearrangement.

`data.kind` selects a strict union: `chart` (categories, series, x_axis/y_axis), `items` (label/detail/value, center), `tree` (id/label/parent nodes), `network` (nodes and indexed edges), `matrix` (rows, columns, rectangular cells), `groups` (named item groups), `timeline` (periods and indexed tasks), `waterfall` (steps, totals, unit), or `map` (named longitude/latitude/value points).

`PartData` with `kind:"matrix"` also accepts `corner_label?: string` for the
row/column heading intersection. Omission defaults to the empty string;
`null` and nonstrings reject. The limit is 48 Unicode scalars, with XML 1.0
character validation and the usual layout bounds/fit checks. It applies to
both `matrix` and `contrast` in all three variants: `balanced`, `focus` and
`labeled`. Balanced/focus render editable native text; labeled uses the
native table's top-left cell. For example, use `"corner_label":"Criterion"`;
source-provided Japanese labels are also supported with suitable fonts.
Empty labels are omitted from canonical serialization and retain the old
blank rendering, hashes and generated IDs. A nonempty label changes the
specification and its derived rendering identities normally.

New parts normally use theme-linked native objects at `{x:64,y:144,width:1152,height:512}`. On a page that is too small for that, such as one of 960x540, they take the same share of the page. Their definition has that place as its `layout` from then on, and an update without a `layout` draws a part on such a page for the frame that it has then. On a page that is larger in both directions, such as one of 1920x1080, all of the part is larger, its text, lines and indents included, as `scale` of a [change of the page](#page-size) makes it. A definition with a `layout` is drawn there as it is. In `preset-visual-content`, insertion instead fits the native group to that layout's `preset-visual-region`, preserving aspect ratio and normalizing child coordinates, fonts, indents and strokes. Where a text would be clipped in that size, the part is drawn for the region itself, which its definition has as its `layout` from then on. Updates preserve the fitted coordinate space and outer placement. The ordinary compiler's text fitting bottoms out at 12px; the explicit visual-region fit follows the model's 8px floor and can require a wider layout for dense content. Chart values remain raw in embedded XLSX, including percentage stacks. This is deterministic compilation, not model inference.

An explicit `layout:{x,y,width,height,show_title?}` bypasses automatic preset
region fitting. Coordinates must be finite and nonnegative, dimensions
positive, and both the frame values and right/bottom edges within 4096px;
insertion must also fit the actual slide. `show_title` defaults true and then
needs a nonempty `spec.title`, because a blank title would only reserve an empty
band (see the `part` block above). False
removes the part title/subtitle and maps its body below the former 88px band
into the requested frame. Geometry and absolute table tracks are normalized;
text fitting enforces a 12px floor and rejects measured overflow or missing
glyphs. Where a word of up to 24 characters is wider than its box, all texts of
that size get smaller together, down to 12px, before the word is divided at the
end of a line. A longer one, such as an address, is divided.
Fitting does not guarantee that every preset fits every region. Titleless
charts keep nonempty axis labels and units, including `Share (%)`: the unit
stands above the native chart, which takes the rest of the frame. Waterfall units are also retained.
Other body elements crossing the removed band still reject. The text inside a chart part has
the size of the labels around it, chosen from the size of the frame. On a slide that `compose_slide` makes
from a pattern, the text of the other parts grows up to the body size of the slide where they have room for
that ([How A Content Slide Is Set](#how-a-content-slide-is-set)). Omitted `layout` preserves the existing
placement path. Retain the layout specification when regenerating a part.

`layout.fit` selects how the 1152x424 body canvas (1152x512 with the title)
maps into the frame. `stretch` (default, legacy) scales each axis
independently, so circles, arcs and hexagons become ovals when the frame aspect
differs. `contain` scales both axes by the smaller factor and centers the
result, leaving empty margins instead of distortion; text fitting and the 12px
floor apply to the smaller result. Briefing parts and [parts with
boxes](#parts-with-boxes) lay out natively within the frame and are unaffected. The chart presets (`pie-chart`, the bar, area, line and
`scatter` graphs and `water-fall`, each `balanced`, `focus` and `labeled`) lay out for a
`stretch` frame too: a ring stays round and text keeps its size. A frame narrower
than 560px has the figure above the chart, and the table beside or below it, where
the chart gets larger. With `contain` the texts of these presets shrink with the
part, but not below 12px. A frame that is too small for the chart and its texts is
refused with a message that says so. With `stretch`, small square markers and images
(number badges, milestone diamonds, icons, unit tiles) are re-squared around
their centers so they never distort. In a diagram the ends of the lines at such a
shape, its icon and its text go with it. A part with a text that its shapes cannot
hold in this frame is refused when it is made, not only by the export.
`part_aspect({spec})` classifies the
rendered geometry, not the category: `free` (rectangles, text, tables, native
charts), `tolerant` (large diagonal edges, arrows, chevrons, ovals; 1.15) or
`strict` (large circles, curved outlines, square shapes or images; 1.05), and
categories whose area, unit count or geography encodes data are strict at
1.02. Visual preflight reports `PART_ASPECT_DISTORTED` when a stretched part
exceeds its measured tolerance. A definition that `create_part` would refuse is
refused here as well, unless only a text is too long for its frame: another frame
can hold it.

This placement override applies to part creation/direct insertion. Guided
creation subsequently fits its part into the guided body region, so use
direct insertion or complete typed elements for exact slide coordinates.
Pictures and icons preserve their aspect within those scaled guided slots.
The `labeled` chart parts put a table beside or below the chart: one row per
category and one right-aligned column per series, with exact values, thousands
grouping and the same number of decimals within a column (for example `41,172`
and `7,497`, or `4.3` and `2.2`). Values are not abbreviated to fit; the text
of the table shrinks, but not below 12px, and long names wrap. Native chart values are
unchanged. Focus/KPI magnitude formatting remains separate.

`Document.parts` is optional when empty. An instance contains `slide_id`, `element_id`, `spec`, `render_sha256`, optional `native_sha256`, `stale`, for a part that guided creation made `text_finish`, for a part whose text may grow to the size of the text around it `text_up_to`, for a part whose preset has one of the marks `boxes`, `signals` and `centered` ([Parts With Boxes](#parts-with-boxes)) `look`, and for a part that came to a page of another size with its slide ([Page Size](#page-size)) `scaled`: how many times as wide (`across`) and as high (`down`) as its definition draws it it is there, and the hash of what it looks like there. Hashes cover rendered children and original native group/resources, including chart workbooks. Root-only movement/resizing in Studio is allowed; mismatched manual/native edits mark the part stale and block semantic update. Missing fingerprints on existing native roots also mark stale. There is no automatic regeneration and no cryptographic authentication. The native hash is of what the XML says, so a save in PowerPoint without an edit does not mark a part stale: `crates/aislide-core/src/xml_meaning.rs` lists what PowerPoint writes in its own way. Anything else marks it stale, also XML that AISlide does not know. This has limits. A change of only the theme colors, or of only the labels of a chart group whose series all have labels of their own, does not mark a part stale. Of the charts, only a column chart without highlighted categories is checked against a file that PowerPoint saved; another one can be stale after such a save. Ordinary native objects remain available even without metadata.

`text_finish` is what `update_part` needs to draw a part of a guided deck again as creation finished it: `{kind:"preset"}` or `{kind:"event_talk"}` for an input without typography settings, and `{kind:"authored",body_floor,line_spacing,paragraph_spacing,font_family?}` for one with them. The two spacings are those of its paragraphs in 1/1000 percent: `line_spacing` is `95833` with the standard spacing and `108333` with the relaxed one. A changed specification is drawn at the text sizes, line spacing and box padding of the deck; text that does not fit at its smallest size is refused in the words of creation, not drawn smaller. This works the same after saving and reopening, and does not depend on `authoring.ledger_notes`. A part without the field is drawn at the sizes of its preset.

`text_up_to` is the body size of the slide in pixels. The part is drawn with its text up to that size where it has room for it ([How A Content Slide Is Set](#how-a-content-slide-is-set)), by `compose_slide` and by every later `update_part`. It is stored and read like `text_finish`. `add_part` and `insert_part` give it to a new part with a `spec.layout`: the `type_scale.body` of the [design tokens](#design-tokens), so that a part in a large frame is as easy to read as the text beside it. They do so for no part with boxes, which choose their size for the frame, and for no diagram, whose nodes have the sizes that you give them. A part without the field, such as one that an earlier version made or one without a `layout`, has the text sizes of its preset in every update.

#### IDs of the Entries of a List

The entries of `icon_rows` (`rows`), `agenda` (`items`), `open_steps` and `rail_steps` (`steps`) and `milestones` (`events`) have an `id` of at most
16 characters. `add_part` gives `i<number>` to each entry without a name of its own, above every number that the document has or had, so the
ID of an entry that is gone goes to no other one. A name has a small letter first and then small letters, digits and hyphens; `to` and
`slide-<number>` are refused (`ID_INVALID`), and so is an ID that is there twice (`ID_REPEATED`).

To update a list, send its entries back with their IDs. `update_part`, `apply_operations` and the other edits of a part then do this:

- An entry with an `id` is the one of before, whatever it says and wherever it stands. An `id` that the part does not have is refused (`ID_UNKNOWN`).
- An entry without `id` is the one that said exactly the same, if there is one, and else a new one. Where new ones come and others go, the
  answer names both in `render_warnings` (`PART_ENTRIES_NEW`).
- `PART_ENTRY_IDS_MOVED` names labels that have the ID of another entry by now, as after counting all of them anew. Comments, descriptions and links
  stay with the ID.
- In a list that a report has made, an entry of the report is not replaced by another one, nor the list by a part of another kind: that is refused
  with `IDS_MISSING`. Give the entry back with its `id`, or [change the report](authoring/report-sections.md#changing-the-report-later). A copy of the
  list and a part of your own on the slide are not in the report and can be changed as any other part.

A copy of a part keeps the IDs of its entries under its own name. `create_part`, which belongs to no document, counts entries without an ID from `i1`.

#### Parts With Boxes

The catalog marks with `boxes:true` the presets whose entries stand in boxes: `before-after`, `cycle`, `set`, `list-set`, `list-horizontal` and `list-enumeration` in the variants `balanced`, `focus` and `labeled`, `cross/balanced`, `cross/focus`, `layer/balanced`, `layer/labeled`, `list/focus`, `list/labeled`, `list-horizontal/kpi-cards`, `list-horizontal/icon-cards` and `contrast/panels`. It also marks `matrix/labeled`, a native table that looks like the tables of `compose_slide` in every design. The boxes of the others look like the cards of the deck (`card` of the [design tokens](#design-tokens)). They are drawn in the size of their frame, so nothing in them is stretched, with the largest text that fits and is no larger than the text of the slide. A box ends where its words end, and what a tall frame has left stays free. In a frame that is too small for that text, `add_part`, `insert_part`, `update_part` and `create_part` draw the whole part smaller, but never smaller than a drawing of 1152 x 512 px scaled into the frame, and preflight names text that has become hard to read. `compose_slide` and guided creation refuse the part instead, because the text sizes of their slides are those of the design. Key figure cards and icon cards have fixed sizes and are refused in both cases; on a page larger than 1280 x 720 they grow with the page. `balanced` and `focus` of `list-horizontal` and `list-enumeration` and `list/focus` have thin lines between their entries in every design.

It marks with `signals:true` the presets that say by a color which values are good and which are bad: `list-horizontal/kpi-cards`, `horizontal-bar-graph/bullet`, `water-fall/variance`, `matrix/heatmap`, `matrix/risk` and `flow/journey`. The colors mean the same in every design. Good is the accent color or, where that is close to a red, the first color of the theme that is not, and a blue (`2B6CB0`) in a theme of reds. Bad is a red (`C0392B`). What is neither has the color of the secondary text or, where nobody would tell that from the other two, the one of the text or a gray. The middle zone of a risk matrix is a yellow or an orange of the theme, and so is what lies on the worse side of the midpoint of a heatmap, because a value below an average is not bad by itself. Where the good color of a theme is a yellow or an orange as well, the better side of a heatmap has the first accent color between a blue-green and a violet, or a blue (`2B6CB0`), so that the two sides never look alike. The bars of `gantt-chart/schedule` and the boxes of `list/checklist` have the same colors. A key figure whose `status` is `good` or `bad` has a dot in that color beside its label, or the color under its label where the cards have a name on a color; `accent` sets a color of your own.

It marks with `centered:true` the presets in which a word stands at the middle of the height of its box and a name next to what explains it, in which no box stays empty where the entries have no explanations, and in which lines end where a reader pauses, as they do on composed slides: `flow`, `vertical-flow`, `tree`, `correlation`, `venn`, `pyramid`, `puzzle` and `step` in the variants `balanced`, `focus` and `labeled`, `matrix`, `triangle` and `gantt-chart` in `balanced` and `focus`, `radiation` in `balanced` and `labeled`, and `layer/focus`. They look alike in every design. In `gantt-chart/focus` a percentage stands in the larger part of its bar, the one that is done or the one that is left.

`add_part`, `insert_part`, `compose_slide`, recipes and guided creation take the look from the deck. `create_part`, which knows no deck, takes `look:{surface,radius?}`, with a `surface` of the `card` of `get_design` and a `radius` of 0-64px, and draws `{"surface":"tint","radius":10}` without it. The look is stored with the part and read like `text_finish`, and `update_part` keeps it, also when the deck has another preset by then. Only a part with one of these three marks has a `look`; all others look alike in every design.

When a slide gets another theme, by `apply_design_preset`, `apply_theme`, `update_design`, `set_master_theme` or a layout of another master, its parts go along and stay current. A color that names a slot of the theme follows by itself. A color that was worked out from the theme, such as a pale tint of the accent color, the words on it or the color of a good value, becomes the one that the part would be drawn with in the new theme. Words, sizes, places and the look of the boxes stay. Only a part with a text that has no room in the new typefaces is drawn again for the frame that it has, as `update_part` does it, and where that does not help either it stays as it is. A part that was changed by hand and figures without a record keep their fixed colors, and so does the picture of an icon, which has the color that it was drawn in.

An unchanged specification is not drawn again, even where this version would draw it differently from the version that made the part, unless one of its texts has no room in the typefaces of its slide. To have it drawn anew, change the specification, for example its title, and change it back; the document then has two more revisions.

To give a part another size, send `update_part` with a new `layout` in `apply_operations`. `set_frame` moves a part and keeps it current; a new size makes it stale, and leaves its text as large as it was, so that the text can overflow and stop an export. `resize_canvas` with `scale` makes parts stale too (see [Page Size](#page-size)). `update_part` refuses a stale part with its ID and its slide: undo the edit that changed it, keep the part as it is, or insert a new one.

The `schema` that `part_catalog` returns publishes the limits that the validators enforce for every preset, as `minLength`/`maxLength` (Unicode scalar values), `minItems`/`maxItems` and `minimum`/`maximum`, so a caller can build an input that passes. Presets share a variant and can narrow its limits (`set/*` takes two or three `groups` where the other group presets take up to six, and the frame limits how many rows or cards fit), so each published range is the widest any preset accepts, and the validation error names the narrower one. Some rules cannot be expressed in the schema and are enforced by the validators only: a list whose length must equal another list's (`values` of each row for `columns`, `cells` for `stages`, the two panels of `comparison_panels`, which the description of `panels` states), the line rules of texts (LF only and at most three lines for most briefing texts, one line for others; the MCP input schema publishes them as a `pattern` as well), uniqueness of IDs, cross-references between IDs, indexes and their order, the frame a preset needs, and the other fields of one record. Part values (`value`, `values`, `plan`, `actual`, `midpoint` and the like) must also be finite and within ±1e15, and the schema publishes that range on each of those fields. Wherever the schema publishes a `minLength` of 1, the validators also reject whitespace-only text, which `minLength` cannot say. Tests probe every published bound against the validators and compare the MCP input schema with the core schema, so a bound that moves in one place and not in the other fails.

SDK: `client.partCatalog()`, `client.createPart({id,spec,theme?,look?})`, `session.addPart(slideId,{id,spec},options?)`, `session.updatePart(slideId,{id,spec},options?)`, `session.detachPart(slideId,{id},options?)`. Session options accept `expectedRevision` and cancellation; detach additionally accepts `expectedHash` through `AuthoringOptions`. Late transport success after cancellation cannot commit. MCP: the tools `part_catalog`, `create_part` and `detach_part`, which requires `deck_id`, `expected_revision`, `slide_id`, `id` and optional `expected_hash`, and the operations `add_part` and `update_part` of `apply_operations`, with `slide_id`, `id` and `spec`. Detach removes only metadata, retaining the native figures, manual edits and source bindings in one undoable transaction, including stale records. Protected native packages reject detach.

### Interactive parts (prototype)

The catalog includes `interactive/summary`, `interactive/dashboard`,
`interactive/timeline`, `interactive/comparison`, and `interactive/map`:
145 presets across 37 categories. These are typed components, not imported
HTML or a connection to PowerPoint Copilot's private web-extension catalog.

Core operation `preview_interactive` and SDK
`client.previewInteractive({id,spec,state?,theme?})` return
`{element,state,visible_ids,powerpoint_interactive:false,executes_imported_html:false,transient:true,limitations}`.
The MCP tool has the same input. The native group is a read-only projection;
previewing does not modify any document, revision, or Undo history.

Use a catalog example with `data:{kind:"interactive",spec:{version:1,template,
source,groups,dimensions,items,initial_state}}`. Each item has a stable ASCII
`id`, `label`, `detail`, optional `action`, `group_id`, nonnegative `value`,
`unit`, qualitative dimension `values`, and up to three `metrics` with
`label`, textual `value`, and `qualifier`. There are 2–8 items and at most four
groups/dimensions. The source and metric qualifiers are caller-supplied
evidence, not factual verification; catalog values are explicitly synthetic.

`data.spec.appearance:"showcase"` opts into native rich presentation for the
same five templates (minimum 1200×720); omitted/default `"plain"` retains
existing output. Rich compiled views may include
`hotspots:[{item_id,x,y,width,height}]`. These are bounded, unique visible item
IDs and use the same geometry as the native card/bar/stage drawing. The HTML
runtime exposes them as keyboard-operable selection buttons; arbitrary HTML,
URLs or actions are not accepted. They only change transient selection.
Rich views also include `controls_frame:{x,y,width,height}` inside the native
view. The runtime anchors compact controls to that frame, hides duplicate
item buttons and lets the drawing fill the canvas. Plain views keep their
existing controls. Control-frame geometry rejects unknown fields, negative
sizes and out-of-view bounds.

State is `{selected_id,group_id?,dimension?:0,scale?:"linear"}`. A selected
item must exist and belong to the active group. Dashboard logarithmic bars
use `log(1 + value)` so zero is defined; the displayed values remain original
values and the scale is labeled. Comparison values remain qualitative text.
Timeline represents ordered stages, not a date axis.

Send `add_part` / `update_part` with a new
`initial_state` to save the chosen default and its native representation in
one undoable transaction. Metadata and the default survive a single-PPTX
save/open. Manual native child edits use existing stale-part guards.
Rendering uses native-sized text and rejects insufficient space instead of
silently shrinking labels. The default frame is 1152×512; minimum 960×480, or
960×400 when `layout.show_title` is false (the 80px title band is not drawn, so
the body keeps the same height). Explicit JavaScript labs (below) keep their own
960×480 canvas minimum and reject shorter frames. The rejection names the slide
ID, the element ID and the frame (for example `slide slide-1 element short is
960x400`). Before any export, `preflight_presentation` reports
`INTERACTIVE_LAB_FRAME_TOO_SMALL` (info) for each interactive part below
960×480; it is information only, because the export decides whether a lab is
wanted. Enlarge the frame to at least 960×480, or leave the part out of
`javascript_labs` and export its typed content.

The separate experimental core operation `export_copilot_interactive` (MCP `export_interactive` with `target:"copilot"`) uses the
observed `fa000000210` / `sdxcatalog` / `en-US` reference with a JSON-string
`contentBlockHtml` containing AISlide-generated self-contained HTML. It requires
`acknowledged_experimental:true`; SDK:
`session.exportCopilotInteractive({acknowledged_experimental:true})`. MCP also
requires `deck_id`, a new `filename` and approved output directory. It publishes
the PPTX and integrity manifest only, not an AISlide Office manifest. This is
not a supported public Copilot authoring API or verified Copilot-host playback;
no imported HTML is copied/executed and no licensing/policy checks are bypassed.
The own-add-in path below remains unchanged.

For an explicit built-in JavaScript experiment, that same SDK/core/MCP export
also accepts `javascript_labs:[{slide_id,element_id,kind}]`, at most eight
unique existing managed interactive roots. The only kinds are `simulator`,
`network`, `priority`, `playback`, `comparison`, `quiz`, `explorer`, and `canvas`.
The core embeds an AISlide-owned, compile-time runtime and synthetic example
data; callers cannot supply JavaScript, HTML, URLs, or external modules.
Unknown kinds/fields, duplicate/missing targets and over-capacity selections
reject. Normal typed parts and the own-add-in path remain unchanged.

These lab pages perform live local computations and interactions rather than
switching precomputed views. They reset on reload and do not persist or transmit
input. Their native group/PNG fallback is an **explanatory summary**, not an
identical screenshot of the live experiment; retain the ordinary editable PPTX
for explaining the operation offline. `javascript_lab_components` reports the
selected count and `powerpoint_playback_verified` remains false. See the
[JavaScript expression experiments](authoring/powerpoint-interactive.md#javascript-expression-experiments).
The core supplies their native component `canvas:{width,height}` to the trusted
runtime (960–4096 by 480–4096). Layout is budgeted at that size and contained
uniformly in the WebView, rather than using viewport-width web reflow. A part
without a `layout` on a page larger than 1280×720 has the component size that it
has on the usual page. The lab, and the typed views of both exports, are enlarged
with the part, so that their text is as large as on the slide.
Explanatory text and long tables are paged; short native canvases can switch
visual/control panels without losing state. Delivery checks must reject internal
vertical scrolling and clipped controls, not merely hide scrollbars.

The core operations `compile_interactive`, `powerpoint_addin_manifest`, and
`export_powerpoint_interactive` provide the separate
[PowerPoint content add-in path](authoring/powerpoint-interactive.md). It
requires an installed AISlide-owned add-in, a trusted Windows development UNC
catalog and a trusted HTTPS runtime. The export includes active references,
JSON typed-state views, a PNG snapshot and native group MCE fallback; it never
impersonates Copilot or executes imported HTML. SDK equivalents are
`client.compileInteractive({id,spec,theme?})`,
`client.powerpointAddinManifest(runtimeUrl)` and
`session.exportPowerpointInteractive({runtime_url,catalog:{kind:"file_system",
location}})`. Source session/history are unchanged. MCP `export_interactive` with
`target:"powerpoint"` takes `runtime_url` and `catalog` and requires the
approved output directory and a new PPTX filename; its integrity manifest is
published last. Runtime interactions never write Office settings.

Studio's **Interactive part** dialog provides template selection, keyboard
buttons, group/dimension/scale controls, stage navigation and JSON validation.
Close/reset does not save transient interactions; **Save default** explicitly
inserts/updates the part. Ordinary PPTX, PDF and PNG exports contain only the
native/static default view. They do **not** activate the Office add-in; select
the explicit PowerPoint interactive export for that separate runtime path.
Neither path executes imported HTML, fetches imported external relationships,
or adds support for importing Strict-OOXML Copilot web extensions. The Studio
CSP is unchanged.

### Layout patterns

`layout_patterns` returns 61 original slide-body patterns (focus, split, stack,
columns, grid, compound, sequence, compare, text, media and structure) with
ratio, relationship tags, `use_when`, `avoid_when`, suggested parts, optional
count range, fallback, spacing tokens and guidance. `resolve_layout_pattern`
takes `{pattern_id, canvas?, body?, design?, options?:{mirror?, message_band?,
reference_band?, count?, body_size?}}` and returns integer slot frames with
their kind, accepted content, minimum size, approximate full-width character
capacity, `fits`, `issues` and `fallback`. Without a `body` they stand in that of
the [design tokens](#design-tokens) of a deck with this `design`, with its gaps, and
so below the titles of its slides. The MCP tool passes the design of `deck_id`.
Without a `design` this default body is x=48, y=120 and
1184x540 on 1280x720; canvases narrower than 1.5:1 (for example 960x720) use a
40px margin and narrower support/contrast gaps. `reference_band` ends the
default body at the reserved reference band. The titles, subtitles, sentences and
messages of `structure/cover`, `structure/section`, `focus/statement`,
`text/quote` and `structure/closing` are placed by the design of the deck, so
their capacity is what `compose_slide` accepts there: in the deck whose `design`
is given, otherwise in every design of AISlide. Patterns allocate body regions only
and do not change part rendering; they are deterministic guidance, not a
visual-quality certification.

SDK: `client.layoutPatterns()`, `client.resolveLayoutPattern(input)`,
`client.rankLayoutPatterns({part, canvas?, part_title?})` and
`client.partAspect(spec)`. Resolution with `options.part` adds `part_fit`
`{distortion, fit, area_used, tolerance}` to slots that accept parts; ranking
orders patterns by the share of the body the part fills without exceeding its
tolerance. The read-only MCP tool
`layout_patterns` is always found by `discover_tools`: search with
`query`/`relationship`, or pass `pattern_id` with `deck_id` or `canvas` to resolve
frames. `part_preset` ranks patterns for that part or adds `part_fit` during
resolution.

For mixed reusable content, prefer [typed managed batches](#typed-authoring-batches)
through `session.applyOperations` / MCP `apply_operations`. The MCP
tool `apply_graph` takes the revision only, not `expected_hash`.
Read metadata through MCP `get_document({deck_id})` and its `parts` array;
there is no registered `get_part` or `get_parts` tool. This full-document read
can include sources/origin; with `slide_id`, or with `slide_id` and `id`, it reads
one slide with its parts, or one object with its `spec` and `stale`. Export
and reopen retain supported part metadata, but not the in-memory Undo history.

## Architecture Graphs

Graphs have a separate catalog, not an additional preset counted among the 111 parts.

| Core operation | Fields besides op | Result |
| --- | --- | --- |
| `graph_catalog` | None | Six shapes, ports, routes, limits, schemas, three synthetic examples. MCP `part_catalog({preset_id:"diagram/custom"})` gives them with the schema as `data_schema` |
| `architecture_icons` | None | Read-only `{version:1,release,configured,message,providers,icons}` compiled catalog |
| `architecture_icon_assets` | `ids`: 1-60 distinct catalog strings, each at most 256 bytes | Read-only `{icons:[{id,base64,mime_type,alt,width,height}]}`; PNG bytes from the consented local pack |
| `create_graph_icon` | `base64`, `mime_type`, optional `alt` | Validated `GraphIcon`; SVG to PNG, larger PNG/JPEG fitted to 256px, no document mutation |
| `create_graph` | `id`, `spec`, optional `theme`, `include_diagnostics` | Native group by default; `{element,diagnostics}` when explicitly requested |
| `layout_graph` | `input` without coordinates | `GraphSpec` [arranged along its arrows](#diagrams-without-coordinates), or on a grid with `columns`; no document mutation |
| `transform_graph` | `spec`, `operations` | Validated candidate specification; no document mutation |
| `insert_graph` / `update_graph` | `document`, `expected_revision`, `slide_id`, `id`, `spec` | Atomic transaction, metadata and inverse receipt |
| `apply_graph` | Same identity fields, `operations` instead of `spec` | Applies operations to a current managed graph in one transaction |

`GraphSpec` remains backward-compatible version 1: `{version:1,title,subtitle?,show_title?,nodes,edges?,groups?,arranged?}`; `arranged:true` marks a graph that was arranged along its arrows, whose text is not enlarged a second time when a slide draws it. Coordinates are absolute within 1152x512, with nodes/boundaries below the 88px title band by default. `show_title:false` omits title/subtitle objects and permits content from y=0; omission retains the band. Minimum size is 64x40; card nodes default to 176x80. There are 1-48 nodes, at most 64 edges and 16 boundaries, with boundary depth at most four. IDs are 1-24 ASCII letters/digits/hyphens/underscores, unique across all three collections; the names of the drawn elements come from them, so keep the ID of an entry when its label changes. Root ID limit is 40 characters. Title/subtitle limits are 80/120; node labels 160, edge/boundary labels 64. The `schema` that `part_catalog` and `graph_catalog` return publishes these bounds as `minLength`/`maxLength`, `minItems`/`maxItems` and `minimum`/`maximum` on `GraphSpec`, `GraphNode`, `GraphEdge` and `GraphGroup`, so callers can read them without a failed call. Because a node or boundary has to fit the canvas, `x` is published up to 1088 and `y` up to 472 (the canvas minus the 64x40 minimum), `width` and `height` up to 1152 and 512; a position that satisfies each bound can still fail together with the size, and `y` below 88 needs `show_title:false`. Route points of a manual edge lie within 0-1152 and 0-512 (from y=88 while the title band is shown). The rendered scene still obeys 256 elements per slide and document size limits; not every combination of collection maxima fits.

- Node: `{id,label,label_fit?,detail?,detail_font_size?,detail_fit?,text_align?,heading_bold?,kind?,x,y,width?,height?,fill?,stroke?,color?,font_size?,group?,icon?,presentation?}`. Kinds: `rectangle`, `rounded_rectangle`, `ellipse`, `diamond`, `cylinder`, `cloud`. Font size 12-40, default 18; colors accept RGB/theme references. Default fill/outline/text: `@lt1`/`@accent1`/`@dk1`. `presentation` is `card` (default) or `icon`; icon mode requires an icon and retains the six kinds and four logical ports.
- Edge: `{id,source,target,source_port?,target_port?,label?,route?,bend?,color?,arrow?,start_arrow?,dashed?}`. Ports: `auto`, `top`, `left`, `bottom`, `right`. Route: `straight` (default) or `elbow`; `bend` (0-1) says where an elbow between two opposite sides bends, by default in the middle. End arrow defaults true; start arrow/dashed false; color `@dk2`. Endpoints must reference distinct existing nodes.
- Boundary: `{id,label,x,y,width,height,fill?,stroke?,parent?,icon?}`. Defaults `@lt2`/`@dk2`, with solid outlines. A member or child boundary must fit below its parent's 40px heading with 8px side/bottom padding. Missing parents, cycles, excess depth and containment violations reject. Core coordinates stay absolute; React Flow uses relative child positions only in the UI, with stable outer-first rendering.

Node `detail` is a nonblank description of at most 240 characters, rendered as
separate editable native body text below the heading with an 8px gap, not
flattened into an image. `detail_font_size` requires detail, accepts 12-40 and
must not exceed `font_size`; default is `max(12,font_size*0.8)`.
`text_align` accepts left/center/right, defaulting to left with detail and
center without it. `heading_bold` defaults true; detail text is not bold.
Omission retains the previous label-only presentation. Small frames or long
text can fail fitting. `diagram/custom` parts also accept an explicit
`PartSpec.layout`; its `show_title` controls the rendered graph title, with
the old band removed from coordinates when hiding a previously titled graph.
Manual waypoints receive the same coordinate translation as nodes and groups.

`GraphGroup.header_color?: string | null` selects an RGB/theme text color,
defaulting to `@dk1`; it never implicitly adopts a potentially pale outline
color. `GraphNode.label_fit` is `wrap` (default, omitted from serialization)
or `shrink`. Wrap keeps `font_size` for as long as the wrapped label fits its
node. A label without a detail that is still too tall is drawn smaller, in 1px
steps down to 12px, and `GRAPH_NODE_LABEL_SHRUNK` (warning) gives the size that
was asked for, the size that was drawn and the height that would hold the
label; below 12px the node is refused. Under a heading with a `detail` nothing is
reduced: text that does not fit is refused, except that a `PartSpec.layout` lower
than the diagram reduces it with the same warning. Shrink prefers one line,
testing the final text frame in 0.5px steps down to 12px without altering hard
newlines. If one line still cannot fit, normal readable wrapping remains and
diagnostics report the limit.
These options preserve legacy rendering when omitted, except `detail_fit`.

`GraphNode.detail_fit` is `wrap` (default, omitted from serialization) or
`shrink`. A detail keeps the size it asks for: `detail_font_size`, or 80% of the
heading size (at least 12px). A `PartSpec.layout` lower than the diagram can
leave it too little room; it is then drawn smaller, and
`GRAPH_NODE_DETAIL_SHRUNK` says so as a warning. Earlier versions silently reduced it by 0.5px steps,
down to 12px, whenever a wrapped last line held only one CJK character, without a
diagnostic. That reduction now happens only with `shrink`, and each detail it
reduced is reported as `GRAPH_NODE_DETAIL_SHRUNK` (information, with the node ID,
the starting and final sizes, and whether the node specified the size or uses the
default). Existing documents keep the geometry they were saved with. A diagram
that is rendered again, for example by `update_part`, draws such a detail at its
full size and wraps with a short last line; widen the node, shorten the detail or
add a line break where that matters, or choose `shrink`. Text that is smaller than
the preflight floor in a node of a verified managed diagram is reported by
`SMALL_TEXT` with the node ID, whether the detail or the heading is small, its
drawn and requested sizes, and the repairs to make through `update_part` or
`update_graph`.

### Graph Diagnostics

`create_graph` keeps its bare `Element` response unless
`include_diagnostics:true` is supplied. The opt-in result is
`{element,diagnostics:{status,findings}}`; the element is identical to the
default result. Status is `complete`, `partial` or `unavailable`, never an
Office or semantic-quality approval. Findings are capped at 64 and the report
at 32 KiB, and contain `code`, `severity`, `graph_id`, `entity_id`, `element_ids`,
`bounds:[x,y,width,height]`, `message`, and optional `slide_id`, `lines`, `font_size`.
Bounds are in the final graph group's local coordinate space.

Codes include `GRAPH_LABEL_BORDER_OVERLAP`, `GRAPH_LABEL_OVERLAP` (warning: in a
diagram that is arranged along its edges also for an arrow that runs through the
words of a label, with the arrow in the message), `GRAPH_EDGE_THROUGH_NODE` (warning: an edge runs through a node that is none of its
ends, and on which none of them stands), `GRAPH_EDGE_LABEL_WRAPPED` (info),
`GRAPH_NODE_LABEL_WRAPPED` (info), `GRAPH_NODE_LABEL_SHRUNK` (warning; info
where `label_fit:"shrink"` asked for it), `GRAPH_NODE_LABEL_SHRINK_LIMIT`
(warning), `GRAPH_NODE_DETAIL_SHRUNK` (info where `detail_fit:"shrink"` asked for
it, else warning) and `GRAPH_NODE_PADDING` (warning). The engine raises the top and bottom padding of
node text to the 8px floor of preflight's `CONTAINER_PADDING` whenever the
measured text still fits with a pixel to spare: centered labels as before, and now
also the top-aligned text of a node with a `detail`, whose padding used to stay at
10% of the node height (7.6px for a 76px node). When the text does not fit, the
layout is kept (explicit node sizes are never changed and text is never clipped).
For `rectangle` and `rounded_rectangle` nodes of at least 100x60, the cards that
preflight checks, `GRAPH_NODE_PADDING` then names the node, its text height and
the node height that would keep the floor.
Node-label findings name the node shape that holds the text and report its text
frame as bounds; overlap findings and `on_overlap:error` messages likewise name
the node or boundary shape rather than an internal label frame.
Automatic label search includes group-border stroke strips as well as nodes,
headers and badges; it can retain a warned fallback when space is exhausted.
Explicit positions remain authoritative. `on_overlap:error` rejects those
collisions, including borders; default `warn` retains the position.

An automatic edge label keeps the frame of its one line for as long as a free
position exists. At the requested `label_font_size` the search tries, in this
order: the middle and the quarters of each route segment on both sides, 8, 16
and 24px from the segment, with 3px kept free around the frame; then every 5 %
of the four longest segments at the same distances, first with the 3px and then
without (a frame that touches nothing is not an overlap finding either); then
the same positions further from the segment in 8px steps, as far as the edge's
own nodes reach across it (240px at most), so that a label can pass the node
beside it, again first with the margin and then without. Only when none of these is free does the frame narrow to 75 %, 50 %
and one character of the width, which breaks the label where the line ends, and
after that the font shrinks towards 12px. When nothing is free at all, the
fallback is the candidate with the fewest real overlaps, then the fewest added
lines, then the larger font, then the least within the 3px margin. A label that ends up with more
lines than the author broke is reported as `GRAPH_EDGE_LABEL_WRAPPED` with
`lines` and `font_size`; move the nodes it connects apart, shorten it or set
`label_placement`. A label with `label_placement` keeps its one-line frame and
is not reported as wrapped, unless `label_placement.width` (16-1152) gives the
width in which it wraps.

Outside a graph transaction, the findings an author has to act on are repeated
where the diagram is checked: `validate_guided_presentation` and
`create_guided_presentation` list `GRAPH_LABEL_OVERLAP`,
`GRAPH_LABEL_BORDER_OVERLAP`, `GRAPH_EDGE_THROUGH_NODE`, `GRAPH_EDGE_LABEL_WRAPPED`,
`GRAPH_NODE_LABEL_SHRINK_LIMIT`, `GRAPH_NODE_LABEL_SHRUNK` and
`GRAPH_NODE_DETAIL_SHRUNK` as warnings, and `GRAPH_NODE_PADDING` of a
`diagram/custom` part among `warnings`, with `path` pointing at the edge label,
the node or the size that was not kept (`/data/graph/edges/0/label`,
`/data/graph/nodes/0/font_size`), and `preflight_presentation` reports all but
the last for a verified managed diagram under the check `diagram_labels`, with
the same code and severity, the label and the elements it touches as
`element_ids` and the part in `part_ids` (a card without its padding is
`CONTAINER_PADDING` there). The message starts with the edge or node and the diagram:
`Edge 'e2' of diagram 'guided-part-1': ...`.

Successful graph insert/update/apply, including no-ops and diagram parts in
mixed batches, add optional core transaction `diagnostics` for the final
affected graphs. SDK mutations still return `AislideDocument`; read the
defensive-copy `session.graphDiagnostics` snapshot, bound to revision/hash.
MCP mutation replies expose this as optional `graphDiagnostics`. Later
successful operations without diagnostics and Undo/Redo clear the snapshot;
failed operations retain the previous accepted state. Diagnostic failure is
nonfatal and reported as incomplete; it must not discard a successful edit.
Diagnostics are not stored in documents, hashes, PPTX metadata or Undo receipts.

Preflight omits a graph badge's overlap with its own connector only when
current managed metadata, render fingerprints, actual badge attributes and
the specified route agree. Hand-authored, stale, unverifiable and other-edge
crossings remain reportable, as do badge/label collisions. The same verification
decides how a connector is checked against a managed diagram's group frame: a
verified frame is a drawn region that the diagram paints its connectors above, so
only a connector over the heading's own text (with 4px of margin) is reported as
`CONNECTOR_LABEL_INTERFERENCE`, and the cross-lane connectors every swimlane has
are not. A changed or unverifiable diagram keeps the frame test. Findings about
slide-owned objects inside a managed part carry `part_ids` (the part's element ID,
for example `["lanes"]`), which tells you to repair them through `update_part` or
`update_graph`; the field is omitted for other findings. Generic chart
parity notices become one informational `CHART_PREVIEW` finding per selected
page, which `options.include_preview_notices:false` omits; specific
`CHART_PRESENTATION` limits remain warnings. `office_visual_parity` remains false.

`GraphIcon` is `{base64,mime_type,alt?}` in direct core/SDK calls, with PNG/JPEG bytes rather than a path, URL or raw SVG. MCP accepts that form, a handle of `register_assets`, `{asset_id,mime_type?,alt?}`, whose SVG it draws, or an [icon by name](#icons-by-name), `{name,color?,stroke_width?,alt?,decorative?}`, and puts inline data in the place of both before calling core. The `schema.$defs.GraphIcon` entry that MCP returns from `part_catalog` and `best_practice_guide` documents the three forms. The catalogs from core, the CLI and the SDK describe only the inline form, and core rejects `asset_id` and `name`. Set `icon` to null or omit it on a complete replacement to remove an icon; an icon-mode node must also return to `presentation: "card"`. Each payload uses the existing 1 MiB/4096px/64 MiB decoder bounds; total encoded node and boundary icons share a 3 MiB budget. Document/metadata/response budgets can reject a graph before these maxima. Use the core operation `create_graph_icon` for generic imported images: inert SVG becomes PNG at a 256px longest side, larger PNG/JPEG images are downsampled in their format, and smaller rasters retain their bytes. Over MCP the handle of an SVG in an `icon` field is drawn that way, and `prepare_assets` makes a large PNG or JPEG smaller. Cloud PNGs bypass this helper to preserve originals up to 512px. Normal `create_asset` behavior is unchanged. Alt text is at most 500 characters.

Omitted presentation preserves legacy card output, including the aspect-fitted picture beside the label at up to 48 graph pixels. Icon mode places a picture above an editable label with a transparent native connection anchor; Studio service icons start at 160x140 with 16px labels. The text of an icon node starts 8px under the room of the icon and is aligned to the top, with or without a `detail`. The icon takes what the text leaves, at most 55 % of the node height and 96px: a label without detail reserves two lines (2.5 times its size), and a heading with a detail reserves 1.25 times the size per line plus the 8px gap, or what the heading and the detail measure at the node width where they wrap by themselves (a heading with `label_fit:"shrink"` counts as one line). The icon gives way to wrapped text down to 24px; text that needs more is rejected as not fitting. Node headings and details are written as paragraphs inside the node shape (or icon-mode anchor), with text padding reproducing the fitted label frame and an 8px-scaled space before the detail, so Office moves and resizes the text with its shape. Boundary headers are likewise written inside the boundary rectangle. Centered single-frame labels raise thin top/bottom padding toward 8 px only when the measured text still fits. A boundary with an icon becomes a nested PowerPoint group of its rectangle and picture. A node icon stays a separate sibling picture because AISlide connectors attach only to siblings; direct Office movement of only the node shape does not move that picture. Edge labels and badges remain separate objects because PowerPoint connectors cannot hold text. Logical boundary nesting is metadata, not nested PowerPoint groups. Graph-editor movement moves the complete node. Vendor colors and proportions remain unchanged, not live theme bindings.

Operation batches contain 1-128 entries. `put_node`, `put_edge`, `put_group` carry a complete typed `node`, `edge` or `group`. `move` takes `{ids,dx,dy}`; `remove` takes `{ids}`; `align` takes `{ids,alignment}` with left/center/right/top/middle/bottom; `layout` takes `{columns}` in 1-8; `arrange` takes an optional `direction`, `right` or `down`, and places the whole graph [anew along its edges](#diagrams-without-coordinates). Selection is 1-120 unique existing IDs. Alignment requires at least two nodes. Moving an ancestor moves every descendant once, including multi-selection. Removing a node removes incident edges; removing boundaries promotes direct children to the nearest remaining parent without changing absolute bounds. Grid preserves sizes and fails when they do not fit; with boundaries, all nodes must belong to a group. Grid is disabled/rejected for nested boundaries, which `arrange` takes. Validation is atomic.

Native output uses ordinary shapes with embedded node and boundary text and attached `p:cxnSp` objects with `straightConnector1` or `bentConnector2/3/4`. Manual routes and other `routing.custom` polylines are written as open freeform `p:sp` shapes (`a:custGeom`, no fill) marked with the `urn:aislide:connector:v1` extension that keeps endpoint bindings, because PowerPoint refuses packages whose `p:cxnSp` uses custom geometry; Office edits them as freeform lines without glue, and AISlide reopens them as connectors. Editing a route that an earlier export stored in `p:cxnSp` rewrites it in the freeform form. Shape-specific connection indices are independent of logical port direction. Standard adjustment values/flips retain reverse and vertical routes. Raw connector `routing` accepts only representable 2-4 normalized points plus `start_arrow`/`dashed`; arbitrary waypoints, curves and unsupported formulas fail closed. Routing is deterministic midpoint routing, not obstacle avoidance. Straight and elbow edges align endpoints that are less than 0.01 px apart on an axis, the smallest connector frame, so an offset endpoint that faces the center of the other node's side draws a straight or bent preset. In Office, moving a node shape moves its embedded text; edge labels, badges and node icon pictures stay where they are.

For native routes (`custom` omitted/false), normalize the frame to the route's
bounding box. After horizontal/vertical flips, the start must be `[0,0]` and the
end a different corner with coordinates 0 or 1. Accepted examples:

| Preset | Points after flips |
| --- | --- |
| `straightConnector1` | `[[0,0],[1,0]]`, `[[0,0],[0,1]]` or `[[0,0],[1,1]]` |
| `bentConnector2` | `[[0,0],[1,0],[1,1]]` |
| `bentConnector3` | `[[0,0],[0,1],[1,1]]` or `[[0,0],[t,0],[t,1],[1,1]]` |
| `bentConnector4` | `[[0,0],[0,t],[1,t],[1,1]]` |

Here `t` is in 0..1 at 1/100000 adjustment precision. Reverse routes use the
corresponding reflected coordinates. An interior horizontal line such as
`[[0,0.5],[1,0.5]]` is not a native preset: change its frame and use
`[[0,0],[1,0]]`, or set `routing.custom:true` to retain the interior path as a
freeform line. Validation errors show the rejected points and both remedies;
the API does not silently move or resize the frame.

Managed graphs use `Document.parts` with preset `diagram/custom` and data `{kind:"diagram",graph:spec}`. They share native/render fingerprints, root placement preservation and Undo/Redo with parts. External edits mark the part stale, a save in PowerPoint without an edit does not, within the limits that [`Document.parts`](#metadata-parts) has; updates of a stale graph fail rather than overwrite manual content. Ordinary native objects remain editable without metadata only within the supported native subset; unknown XML still guards against unsupported replacement.

The recommended mixed-batch `add_graph` accepts top-level
`layout?: PartLayout | null`; `update_graph` accepts no layout and preserves
the existing part layout. This is distinct from `GraphSpec.show_title`.
When the stored layout shows the band (its `show_title` defaults to true) and
`GraphSpec.show_title` is true, the graph needs a nonempty `title`: `add_graph`
rejects a blank one, and `update_graph` cannot introduce one, with the message
that `add_part` gives. `GraphSpec.show_title:false` and `layout.show_title:false`
leave no band to reserve. A graph without a layout (core `insert_graph`, which SDK
`addGraph` calls, takes none) keeps its legacy placement and is not checked.
Use `get_document({deck_id})` and its `parts` array to inspect `spec.layout`, since
`get_document` with `slide_id` and `id` returns the whole part, with its PartLayout; the graph is its `spec.data.graph`.
Managed graphs count toward the same 128-entry metadata total.

SDK: `client.graphCatalog()`, `client.createGraphIcon({base64,mime_type,alt?})`, `client.createGraph({id,spec,theme?})`, `client.transformGraph(spec,operations,{theme?,layout?})`, `session.addGraph(slideId,{id,spec},options?)`, `session.updateGraph(...)`, `session.applyGraph(slideId,{id,operations},options?)`. Options include `expectedRevision` and cancellation. MCP inserts and updates a graph with the operations `add_graph` and `update_graph` of `apply_operations`; other names are unchanged. `apply_graph` requires `deck_id`, `expected_revision`, `slide_id`, `id` and `operations`. `get_document({deck_id,slide_id,id})` returns `{deck_id,revision,hash,slide_id,element,spec,stale}` without unrelated sources; `spec.data.graph` is what `update_graph` takes. No new filesystem/network authority is granted.

Catalog SDK methods are `client.architectureIcons(options?)` and `client.architectureIconAssets(ids,options?)`; MCP uses the two read-only core names. `configured` checks consent for this exact catalog, not all assets. Each asset batch rechecks consent and all selected file hashes, PNG magic/dimensions, 1 MiB per-file and 4 MiB raw-batch limits before any return. Strip `id`, `width` and `height` before passing assets to strict `GraphIcon`. Requests accept no paths, URLs or manifests. Only the host may set `AISLIDE_ICON_PACK_ROOT` to an absolute local version directory. Lexically invalid paths and Windows remote/unknown drives reject before filesystem probes; subsequent ancestor/opened-file checks reject symlinks and reparse points. There is no runtime network access or external-relationship fetch. See [setup, rights and concurrent-filesystem limitations](authoring/cloud-icons.md).

## Source And Generation Operations

`ingest` takes `input: {name, format, base64, ocr?, ocr_language?, attribution?}`. Formats are `csv`, `json`, `xlsx`, `markdown`, `text`, `pdf`, `png`, `jpeg`. Attribution fields are `citation`, `url`, `license`, optional `derived_from_sha256` and `transformation`. URLs are metadata only. The result preserves raw-byte identity and a separate extracted-content hash, source tables with exact locators, plain text, page/word evidence, and limitations.

`data_report` takes a source document, `mapping: {title, period, table_index, category_column, value_columns, row_start, row_count, chart_kind}` and optional `options` and `id` as `compile` does. Indices are zero-based. It creates twelve slides, or more where the design has no room for the rows on three pages, with native charts/tables/process graphics, and field bindings, which name the chart or the table that shows the value; it is deterministic source compilation, not AI generation. Missing/formula/nonnumeric selected cells fail rather than becoming zero. An error names the cells, rows and columns of the file. A file name of more than 80 characters is shortened on the slides; the notes have all of it.

MCP `compile_report` compiles a supplied `ReportInput` deterministically and
answers the `slide_ids` to go on with, and in `sections` the ids of the report in its order,
each `{id,items?,metrics?,part?}`, where `part` has those of the entries of a list. To change the deck, change the outline that you sent, or the report with its ids from
`get_document` with `binary:"omit"`, and send it whole with `deck_id` and `expected_revision`;
what goes is named in `remove`, and `adopted` lists the ids that entries without one have got
([changing the report later](authoring/report-sections.md#changing-the-report-later)). It is the only tool with `destructiveHint:true`:
with `deck_id` it can replace what was edited on the slides, which no undo brings back when
that takes more than the 4 MiB of an undo history, so a client can ask before the call. It is in the initial tool list, because it is
the shortest way from an outline to a designed deck. Without a
`design_preset` the deck has `trust`. Its
section layouts ([a deck from an outline](authoring/report-sections.md)) are not a general PPTX replication
engine. Use guided technical outlines, parts/native graphs or complete typed
elements according to the required evidence structure and placement control.
Typed batches do not add
a stateful core, general preflight overlap
aggregation, finding prioritization or contrast analysis. Preview shrink
retries separately reuse at most eight request-local SVG/warning entries,
up to 16 MiB and within the existing 128 MiB working-allocation budget.
Only equal or smaller already-validated scales reuse scenes; parsing,
rasterization and encoding still run at the requested scale. There is no
cross-request cache. Ordinary transaction processing avoids unneeded JSON
copies of unbound elements and duplicate byte scans, but still validates
each operation, source bindings, hashes, native origins and resource limits.
Requests still serialize complete documents and start a core process;
latency remains workload-dependent, not constant-time.

`generate` takes `input: {prompt, source_text?, slide_count, allow_remote?, max_repairs?, outline?, design_preset?, theme?, font_family?, language?}` and an optional `id` as `compile` does. Each outline entry is `{title, layout}`. Model configuration comes only from the host environment. `max_repairs` accepts 0 or 1, default 0 and in the MCP tool `generate_report` 1; repair is a separately authorized model call for report validation, not HTTP retry. Provenance includes model, local/remote mode, source hash, duration, attempts and `verified:false`. Model output never grants filesystem/network authority. `language` (`ja` or `en`) instructs the model to write all slide text in that language. `design_preset`, `theme` and `font_family` compile the draft as described for `compile`. The model request has a `layout_budget` of that design: per language the most characters of the titles, the subtitle and, for each layout, of the strings of `body`, with their number, and the shapes of tables. In schema mode the schema has the same limits. A text at a limit fits. A title of the outline without room is refused before the model is asked; a draft that does not fit is a validation failure eligible for the single repair, which gets the whole list.

`compile` takes `report`, optional `options:{design_preset?,theme?,font_family?}` and an optional `id`. With an `id` it answers with the finished presentation, `{document,issues}`; `data_report` does so with the source and its links, and `generate` adds `provenance`. The SDK makes a session of that: `client.createReport(id,report,options?)`, `client.createDataReport(id,source,mapping,options?)` and `client.generateReport(id,input,options?)` answer with `{session,issues}`, and the first two take `setup` in their options. Without an `id` `compile` returns `{deck,issues,parts?,report}`; `parts` holds the definitions of the diagrams and `report` is the one that was given with an `id` for each section, item and metric, both for `new_document`. A picture that a slide shows is named in it by its hash. The deck carries only the master and layouts of its preset, which is `trust` when none is named; covers fill the title, subtitle and date line of `preset-cover` (the period and the first body line share the date line), and every other section becomes a composition in a [layout pattern](#layout-patterns):

| Layout | Patterns, in the order in which they are tried where the content allows them |
| --- | --- |
| `section`, `closing` | `structure/section`; with next steps `structure/closing` |
| `agenda` | `structure/agenda`, with a body `focus/full-band`, both with the part `list/agenda` |
| `statement`, `quote` | `focus/statement` or `text/quote`, then `text/reading`. A statement that would be no larger than the title of other slides takes the second way too, unless it is as short as one sentence or has a picture; strings with headings take those of `columns` |
| `columns` | `split/1-1`, `columns/3`, `grid/2x2`, `columns/4` or `grid/3x2` for 2 to 6 cards, then rows: the part `list/icon-rows`, or `text/label-detail`. Five names take `columns/5-compact` where each has at most about six full-width characters, otherwise `grid/3x2`, and as sentences the rows |
| `metrics` | `split/1-1`, `columns/3`, `grid/2x2`, `columns/4`, with a chart `compound/kpi-chart`; the conclusion of the body stands in the message band, for a single metric beside it |
| `table` | `focus/full`, with a body `compare/table-full`, then `split/2-1`. A table that needs the page has the body above it, in `focus/full` with `lead` |
| `chart` | `focus/full`, with a body of one line `focus/full` with `lead` unless the chart is round or has more than eight horizontal bars, then `split/2-1`, `stack/2-1`, `split/3-2`, with items `compound/main-stack` and `stack/2-1` first, the latter last where a note stands below. Charts take the [look of new charts](authoring/chart-look.md) |
| `process` | `sequence/steps-h`, `sequence/steps-v`; the list first where explanations are long. Longer ones stand beside their names in `text/label-detail`, and at last on the part `vertical-flow/rail` |
| `timeline` | `focus/full` with the part `flow/milestones` |
| `image` | By the form of the picture `split/2-1`, `split/3-2`, `split/1-1`, `compound/main-stack`, `stack/2-1`, `focus/full` or `focus/full-band` |
| `diagram` | `focus/full`, with one sentence `focus/full-band`, with more `split/2-1`, `split/3-2`, `stack/2-1` |

A [note or a source](authoring/report-sections.md#conclusions-notes-and-sources) in the body stands below all of that in small print, as the element `<slide>-note`, and below a statement as its attribution. Where no way has room for it, it stands together with the rest of the body.

The first candidate whose slots and text fit at token sizes and whose diagram keeps its text at 14px or more wins. Without one the report is refused, and the error lists every section that has no room, with its fields and the candidate that comes closest. CLI: `generate input.json out.pptx --design-preset <id>`; the diagrams stay managed parts in the file.

The core's report schema is generated from Rust types in schema mode and further constrained by the requested count/outline. Not every OpenAI-compatible server supports every JSON Schema keyword; runtime validation remains authoritative. The pinned local llama.cpp qualification includes a regression for `items` masking `prefixItems`.

## Graphics And Inspection

Review operations `modern_comment`, `set_table_headers` and `export_clean_copy`, and the core requests `check_accessibility` and `inspect_document`, which are the checks `accessibility` and `personal_data` of MCP `preflight_presentation`, have their contracts in [Phase 6 review](authoring/review-phase6.md). `check_accessibility` also returns `contrast_checked` and `contrast_unsupported` (text elements compared with a known solid background, and those that could not be) and a `reason` on each unsupported contrast issue. Modern threads are optional and separate from legacy comments; repeated rich-body edit/reopen preserves end-paragraph namespaces, while native thread/reply array reordering rejects rather than being silently ignored. PII candidates are masked, numeric-location manual findings and never cleanup categories. Inspection does not return content-derived paths. PDF consumes explicit table-header metadata; anchor, old-client omission and Office/assistive-technology limits remain explicit.

- `object_catalog`: no fields; returns the allowlisted preset shapes, 24 chart kinds (18 classic and six chartEx) and table limits. See the [chartEx contract and histogram compatibility exception](authoring/chart-ex.md); the Office-compatible histogram encoding has two Open XML schema errors per histogram resource.
- `create_object`: `id`, `kind` (`text`, `shape`, `table`, `chart`, `line`, `arrow`), optional `preset`, `rows`, `columns`, `page:{width,height}`; returns a validated element. An object is made for a page of 1280x720. For another `page` it gets the same share of the sides of a smaller page, with its text at its size, and all of it is larger on a page that is larger in both directions. A table whose columns get too narrow for its words there has smaller letters, but none below 8px. Rows and columns that have no room on the page even so are refused, and the message asks for fewer of them. Shape presets are OOXML names from the catalog; chart presets are chart kinds. Tables are 1-12 rows by 1-8 columns and have the [look of composed tables](#the-look-of-new-tables). Factory chart values are synthetic, and a factory chart has the [look of new charts](authoring/chart-look.md).
- `design_defaults`: no fields; returns a theme, one master and four layouts without changing a document.
- `design_presets`: no fields; returns seven original `{id,name,default?,design,rules}` presets, with `default:true` on the one that a new presentation gets for which none is named, each with one master and 21 layouts: cover, section and statement without a picture and with one at each of three places, closing without one and at two, and six for content. Rules include side margin, gutter, heading/body sizes and named layout regions.
- `preset_photos`: no fields; returns `{version,origin,license,license_url,photos}`, the [preset photos](#preset-photos) with all that the catalog says about each.
- `design_tokens`: `deck`; returns the derived [design tokens](#design-tokens) without changing the deck.
- `apply_design_preset`: `deck`, `preset_id`, optional `include_warnings`; accepts `public`, `minimal`, `stylish`, `pop`, `dynamic`, `trust` or `luxury`. Returns the deck, or `{deck,warnings}` with `include_warnings:true`. The warnings name texts that got smaller, do not fit or stay as they were (`PRESET_TEXT_REDUCED`, `PRESET_TEXT_OVERFLOW`, `PRESET_TEXT_KEPT`); the SDK keeps them in `session.renderWarnings` and MCP returns them as `renderWarnings`. Adds or replaces a verified dedicated preset master and its layouts, retaining original masters and slide content. The master and layouts that every new deck starts with make way when they are unchanged; slides on them move to the preset's layouts of the same name. A deck with version 1 of the templates moves to version 2 and keeps what was added to its master and layouts. A deck whose cover, section, statement and closing layouts have the drawings of an earlier version loses these, also with the preset that it has already. Texts that follow their layout take its new look, and [cover, section, statement and closing slides](#cover-section-statement-and-closing-slides) are set again. The colors of [parts](#parts-with-boxes) follow; other elements stay as they are. Foreign/edited templates, conflicting IDs and insufficient capacity fail before commit.
- `update_design`: `deck`, `design`; validates the complete design and propagates inherited placeholder geometry/style while preserving text.
- `apply_theme`: `deck`, `theme`; binds previous-palette RGB values to theme slots and retains unrelated custom colors, on slides, layouts and masters, down to single words and the cells of a table. Single words and the words of a cell that have the RGB value of `lt1` or `dk1` keep it, so that a white or a dark that you chose for them stays, and the fill of such a cell stays with it. The masters of notes and handouts keep theirs. In an opened presentation, a color that the file writes as a lighter or darker shade of a slot stays that shade and follows its slot, also where another slot has the same RGB value; send `origin` for that. A font you name is written even when it equals the one shown for a slot the template left empty; send `fonts.unset` back unchanged to keep a slot empty ([theme fonts](authoring/fonts.md#theme-fonts-a-template-leaves-empty)). Does not install fonts or fetch resources.
- `set_master_theme` / `set_design_field`: owner-scoped theme overrides and dynamic-field/footer updates; see the [typed master-field contract](authoring/master-fields-themes.md#interfaces). A field that is new there gets its place and its text size from the footer or the number beside it, [as the fields are described](authoring/master-fields-themes.md#fields). `design_capabilities` (MCP `authoring_capabilities` with `topic:"fields"`) reports the supported design subset and limitations.
- `apply_design_preset`, `update_design`, `apply_theme` and `set_master_theme` also take the optional `origin` and `parts` of the document of an opened presentation. Send them with its deck, as the SDK does: a text whose look the file does not let AISlide write anew then stays as it is. Without them the edit of the document is refused because of that text. With `include_warnings:true` each of the four returns `{deck,warnings}`, whose warnings name the texts for which [other fonts](#cover-section-statement-and-closing-slides) have too little room. The `parts` may be those of any document: with them the warnings leave out the texts of [parts](#parts-with-boxes) that will be drawn again when the deck goes into the document.
- `assign_layout`: `deck`, `slide_id`, `layout_id`; assigns/resets a layout, retains matching text, creates missing placeholders (with sample text or empty, as `insert` does) and detaches obsolete ones.
- `create_picture`: `id`, `base64`, `mime_type`, `alt`, optional `page`; returns a decoded, fitted picture element.
- `create_diagram`: `id`, `steps`, optional `page`; returns native rectangles, text and connected arrows in a group. Both are made for a page of 1280x720. `page:{width,height}` names another one, on which they take as much room and are as large as there.
- `compile`: `report`; returns a scene, issues and the report with its ids. `sample` returns the explicitly synthetic twelve-slide input.
- `validate`: `deck`; returns structural status and a canonical deck with serde defaults applied.
- `measure_layout`: `deck`; reports text/table metrics, fonts, overflow and missing glyphs, never Office parity.
- `inspect`: `base64`; lists simple top-level text runs.
- `patch_text`: `base64`, `part`, `shape_id`, `run_index`, `expected`, `text`; returns a new archive or an optimistic conflict.
- `roundtrip`: `base64`; inspected no-op archive. `package_manifest`: `base64`; all part byte lengths and SHA-256 values.
- `export`: `deck`; structural-only PPTX. `provider_status` and `ocr_status` report configuration/capability, not content quality.

## Authoring Model

`deck.design` is optional and contains `{theme, masters, layouts}`. Each master is `{id, name, background, elements, theme?}`; each layout is `{id, name, master_id, source_id?, background?, elements}`. `source_id` records an imported package-part identity, not an alias accepted by layout assignment. A master's optional theme overrides the default design theme for its layouts and slides; omitting it restores inheritance. Background colors and element colors accept six-digit RGB or `@dk1`, `@lt1`, `@dk2`, `@lt2`, `@accent1` through `@accent6`, `@hlink`, `@folHlink`. Theme slots themselves must be RGB, not references. Theme fonts are `{major, minor, east_asian, complex_script, unset?}`; `unset` lists the typeface slots a template leaves empty (`empty`) or omits (`absent`), and the ones an edit has named since (`written`), where the four names are the fonts AISlide draws with rather than the file's setting ([theme fonts](authoring/fonts.md#theme-fonts-a-template-leaves-empty)).

Native backgrounds, fills, text, explicit chart `schemeClr`, gradients and effects resolve through the 12-attribute color map (`p:clrMap`, layout/slide/notes `p:clrMapOvr` / `a:overrideClrMapping`, and `a:masterClrMapping` `sld -> sldLayout -> sldMaster` inheritance verified on PowerPoint 16.0 build 20430 in #32; chart `c:clrMapOvr`, `chartStyle`/`chartColorStyle` and auto palettes are not remapped), while `dk1`/`lt1`/`dk2`/`lt2` address theme slots directly. Masters without `<p:bg>` resolve `@bg1` via `p:clrMap`, and `import_masters` writes default `p:clrMap` while keeping `@slot` colors. Modern comment text belongs to no color map and resolves scheme colors through the default map.

Layouts or slides without `<p:bg>` whose `p:clrMapOvr` remaps a solid parent background project that color (`inherit_background: false`). No-op saves keep original XML. Clearing a synthesized background (`layout.background: null` or `inherit_background: true`) or editing ancestor backgrounds/artwork into a child's remapped color map fails closed, and parent-background or layout edits write explicit `<p:bg>` on synthesized child parts.

Remapped placeholder text whose resolved color differs from its layout placeholder's sets `inherit_layout: false`, so editing that text can write explicit formatting instead of following the layout. Layout changes fail closed if unmodeled, timing, diagram or chart `schemeClr` values would change.

Incomplete/extension color maps (including notes) or overrides remapping explicit `a:schemeClr` ancestor artwork emit `NATIVE_COLOR_MAPPING_UNSUPPORTED` without claiming Office visual parity. An explicit override that repeats the standard mapping does not warn merely because `overrideClrMapping` is present. The artwork check takes the shapes that show: a slide with `showMasterSp="0"` is not checked against those of its layout and its master, and a layout with it not against those of its master. Writing `@slot` backgrounds, elements, charts or rich notes on unresolvable color maps fails closed while title, plain-notes, RGB-only slide insertions and unrelated theme/master-name edits succeed. See [master fields and themes](authoring/master-fields-themes.md) for owner isolation and native preservation limits.

Slides optionally contain `layout_id`, `inherit_background`, `hide_master_graphics`. A slide with `hide_master_graphics:true` shows neither the shapes of its layout nor those of its master. A layout may carry `hide_master_graphics:true` too: the shapes of its master are then left out on every slide of that layout, and its own stay. Send `false` to show them again. Text and shape elements accept `format: {italic?, underline?, alignment?, vertical?, bullet?, font_family?, hyperlink?, placeholder?, inherit_layout?, autofit?, paragraphs?}`. Alignment is left/center/right/justify; vertical is top/middle/bottom; bullet is none/bullet/numbered. Fonts may be explicit names or `@major`/`@minor`. Hyperlinks are absolute HTTP(S)/mailto URLs without embedded credentials or control characters; the application never fetches or activates them.

Supported native hyperlink edits remain editable after saving and reopening.
Geometry-only edits reuse existing external hyperlink relationships. Changed native
exports and explicit clean-copy exports remove external hyperlink relationships
that are not referenced by any relationship-namespace attribute in their owning
XML part, including references in unmodeled extensions. Other relationship kinds
are retained. Ordinary no-op exports and Undo to the original deck preserve the
original archive bytes, including any unused relationships already in that source.
This cleanup is not a complete privacy scan or a license to flatten unsupported
mixed-link text or native formatting.
Distinct relationship IDs for the same external destination do not count as
mixed links. Genuinely different per-run targets remain guarded.
An orphan relationship part whose owning source part is missing is retained
unchanged: cleanup does not treat an uninspectable owner as proof that its
links are unused. Such a malformed package is not certified as valid OPC.

`format.paragraphs` represents rich runs and paragraph formatting, not HTML. It supports run styles, numbering, indentation, spacing and tab stops within bounded typed inputs. When paragraphs are present, the element's `text` must equal their run texts joined with newline separators. An entry with `continued:true` is no paragraph but a line that goes on with the one before it, behind a line break (`a:br`, Shift+Enter in PowerPoint). It has `runs` alone: alignment, margin and spacing are those of its paragraph, other values on it are ignored, it has no bullet and no space before it, and the numbers of a list go on behind it. Opened presentations have their line breaks as such lines, and `replace_text_content` keeps them while it leaves the break in place. The first entry cannot be one, and table cells, speaker notes and comments have none. Unknown or unrepresentable native rich content remains protected rather than flattened. Font measurement and rendering do not establish Office typography parity.

`bullet_color` gives the bullet or the number of a paragraph a color of its own, as RRGGBB or a theme slot such as `@accent1`; without it the marker has the color of the text. In an opened presentation a list has the bullet color that its layout or its master gives it, and only another one is written into the text. A theme color with a change of its own, such as a darker shade, is given as the RGB that it shows. The file keeps how it is made while the bullet keeps its color.

Paragraph numbers use OOXML units, unlike the canvas's pixel coordinates:

| Property | Unit | Example |
| --- | --- | --- |
| `line_spacing`, `space_before`, `space_after` with `kind:"points"` | 1/100 pt | `{kind:"points",value:1200}` = 12 pt |
| The same properties with `kind:"percent"` | 1/1000 percent, of a single line for `line_spacing` and of the text size for the spaces | `{kind:"percent",value:100000}` = 100%; `120000` = 120% |
| `margin_left`, `indent`, `tabs[].position` | English Metric Units (EMU) | 9525 = 1 px; 12700 = 1 pt; 228600 = 0.25 inch |

A single line is 1.2 times the text size, whatever the typeface is: at 24 px,
`line_spacing` 100% sets the lines 28.8 px apart and 90% 25.92 px. A text without
`line_spacing` has lines 1.15 text sizes apart (27.6 px). Its file says 95.833%,
and when that is opened, the deck has `95833` or no `line_spacing`: both mean the
same. No line is lower than its text. For lines a certain multiple of the text
size apart, divide it by 1.2: `116666` gives 1.4. In an opened presentation, a
text for which neither its paragraph nor its layout, its master or the defaults
state a line spacing has single lines, so the deck says `100000`. The same goes
for a table cell whose paragraphs state none; what the defaults of its file say is
not read. An edit of something else leaves the file without a word about it: such
a cell keeps its `100000` when its style is replaced or cleared, unless the new one
has `text_format.paragraphs`.

For a 0.25-inch hanging indent, use `margin_left:228600, indent:-228600`.
These units and wire shapes apply to the SDK, MCP rich-text tools and rich notes;
they are not automatically converted from points or pixels.

For example, paragraphs containing `First` and `Second` require
`text:"First\nSecond"`, not `text:"First Second"`. Mismatch errors explain the
newline join and show at most 160 Unicode scalars of the expected text, with a
truncation marker when needed. `set_rich_text` derives the canonical text instead
of requiring it twice. Measurement and rendering share rich-paragraph font-size
and line-height calculations: explicit run sizes determine the paragraph size;
frame defaults apply only to unspecified styles and empty paragraphs.

The lines of a paragraph start at `margin_left`, the first one at `margin_left +
indent`. A bullet or number stands at `margin_left + indent`, and the text behind
it goes on to `margin_left`: wrapped lines start below the text, not below the
bullet. A bullet that is wider than this room pushes the text of its line
further. Measurement and rendering lay a paragraph out with the same code, and
the exported PPTX has the same margin and indent. The defaults follow the
`font_size` of the text element, rounded to EMUs, and a value that the paragraph
states takes the place of its default:

| | `margin_left` | `indent` |
|---|---|---|
| No bullet | `1.5*font_size` for each `level` | 0 |
| `bullet` | `font_size`, and `1.5*font_size` for each `level` | `-0.7*font_size` |
| `numbered` | `1.5*font_size`, and as much again for each `level` | `-1.5*font_size` |

A default `indent` never reaches further out than the margin.

A bullet has the size, color, weight and font of the first run of its paragraph,
and an empty paragraph shows none. A number goes on from the one before it on its
level that has the same `numbering` and `number_start`. Paragraphs of deeper
levels may stand in between and count on their own; any other paragraph starts
the list again. The bullet of centered or right-aligned text is drawn in front of
its first line; PowerPoint may place it elsewhere, so previews report it as
`BULLET_LAYOUT_APPROXIMATION`. None of this is Office typography parity.

AISlide exports separate frame defaults when run styles override them, so
reopening does not promote the first large/bold run into the defaults for the
remaining paragraphs. Uniform multiline text retains its legacy plain-text
editing path.

Optional `visual` styles represent supported transforms, visibility/locking, gradients, effects, picture masks and text warps; applicability and bounds depend on element type. These are modeled DrawingML properties, not arbitrary CSS or full Office effect support.

`polygon` elements contain bounds, 3-4096 normalized finite `[x,y]` points in `[0,1]`, fill, stroke and stroke_width. Shape/polygon fill accepts `none`. Straight polygons export as a closed native DrawingML path. Optional `visual.path` adds bounded move/line/quadratic/cubic/close commands and supported compound contours with holes; `points` must match its complete point/control-point list. Native point, path and style edits require representable original geometry and affected XML. Boolean operations, including fragment, adaptively flatten supported curves with a 0.25px target before polygon clipping; this is not exact arbitrary curved geometry. Arbitrary formulas, arcs and multiple separate native path records remain unsupported and preserved.

Placeholders are top-level text elements with `{kind, index}`. Kinds are title/body/subtitle/footer/date/slide_number. An inherited slide placeholder must match its layout geometry and style. Use the design/layout operations, or set `inherit_layout:false` before individual changes. These pure core operations return a candidate deck; commit it using `transaction` for revision/hash checks, source binding checks and undo. SDK session methods perform both steps under one busy guard.

Master/layout-owned fields support dynamic slide numbers (`slidenum`), explicit-date caches and ordinary footer placeholder text. `refresh_fields` evaluates `datetime1..13` for `en-US`, with caller `reference_date` and optional `reference_time` (`HH:mm:ss`, required for datetime8..13). Other locales, missing times and unknown kinds retain caches and return warnings. Known field instances retain inheritance after native reopen without replacing their UUIDs, caches or raw paragraph extensions. See the [field contract](authoring/master-fields-themes.md#fields).

`update_rich_notes` accepts `{document,expected_revision,slide_id,paragraphs}` and atomically synchronizes mandatory `Slide.notes` with optional `notes_paragraphs`. Notes allow 8,000 Unicode scalars; ordinary rich text still allows 4,000. `update_auxiliary_design` accepts `{document,expected_revision,design}` where design is `{width,height,notes_master?,handout_master?}` and each master is `{name,background,theme,elements}`. These are separate auxiliary masters, not slide masters requiring layouts. Both return normal transaction results and support Undo. MCP uses `deck_id`; SDK exposes `updateRichNotes` and `updateAuxiliaryDesign`. Native unsupported paragraph edits, ambiguous masters, auxiliary removal and native notes-page resizing fail closed. See [native preservation and UI limits](authoring/master-fields-themes.md#rich-notes-and-auxiliary-masters).

Imported origins remain immutable. Supported design, ordinary-shape, rich-text, visual and path edits use native preservation checks against the original package. A newly modeled property is not automatically forbidden solely because it was absent before, but unsupported original XML cannot be silently replaced. Check the returned object capabilities and operation-specific limits; a preview is not authority to rewrite arbitrary imported content. No other file is required for supported edits.

## Capability Discovery

MCP `authoring_capabilities({topic?})` answers `{limits,shapes,fields,models}`, or the one of them that `topic` names:

| Topic | What it holds |
| --- | --- |
| `limits` | What core `authoring_capabilities` and SDK `client.authoringCapabilities()` return, with the entries of their `limits` beside the others, and `open_decks`, the number of decks that can stay open: sizes of requests, documents and images, `capacity_profiles`, `font_limits`, and what batches, previews, deliveries, imports, reviews and local models support |
| `shapes` | Core `object_catalog`: preset shapes with their adjustments, chart kinds with what each supports, and the table limits |
| `fields` | Core `design_capabilities`: fields, themes of masters, notes and handout masters |
| `models` | `provider` is core `provider_status`, the text model of `generate_report` and `text_assist`; `segmentation` is `segmentation_status`, the local image model |

They are no guarantee that an arbitrary imported object is writable. No answer holds a schema or a list of operations: `get_tool_schema` and `discover_tools` have these for MCP. The [SDK method declarations](../packages/client/index.d.mts) and [payload types](../packages/client/types.ts) define search/replacement, selection, image/table/vector editing, bounded Boolean operations, review and comments. Their native preservation, revision and cancellation requirements still apply.

`search_text` (core operation, MCP tool and SDK `searchText`) returns `{matches,truncated}`: at most `max_matches` matches (default 100, 1-1024) in document order, and `truncated:true` when more exist. A match goes over a line break inside a paragraph (`continued`), which counts as nothing, and also as a space where somebody typed it in the place of one: `the whole company` is found in a title that ends its first line behind `the`, and so is a URL that is divided behind a slash. `start`, `end` and `expected` are those of the stored text, and a query that contains a line break is compared as it is. A caller that only checks for a text or reads the first few matches therefore never has to guess the total; raise `max_matches` or narrow the query to see the rest. `replace_text` stays strict: `replace_all` fails with a Limit error (`more than N text matches; ...`) instead of replacing a prefix, while `selected` matches taken from a search with the same options apply even when that search was truncated. A selected match beyond the first `max_matches` is rejected with a conflict that names the limit. Before this contract the SDK returned the bare match array and `search_text` failed once more than `max_matches` matches existed, returning none.

`replace_font` (core operation and MCP tool with `expected_revision`, `from` and `to`; SDK `replaceFont`) gives another name to a font wherever texts, masters, layouts, the theme and the themes of single masters state it, and installs nothing. In an opened presentation a text that PowerPoint gave something AISlide cannot write anew, such as an equation among its words, keeps its font. The answer names 256 of them at most (`FONT_TEXT_KEPT` in `render_warnings`, with the `scope` `slide`, `layout:<id>` or `master:<id>`), and the rest is replaced. A document that nothing changed keeps its revision.

See the [current support boundaries](support-matrix.md#current-single-file-path), [local proofing and text-format painter](authoring/proofing-format-painter.md), [local-only model assistance and segmentation](authoring/local-ai.md), [opt-in document fonts](authoring/fonts.md), [master fields and themes](authoring/master-fields-themes.md), and [chartEx contract](authoring/chart-ex.md). Capability discovery itself performs no inference and certifies neither model quality nor Office/font compatibility. Optional proofread/translation and U2NetP segmentation use the separate local-only contracts, review/revision/cancellation guards and rights requirements.

## MCP Mapping

### Lightweight Discovery And State

The default `compact` profile initially advertises ten tools: `discover_tools`, `get_tool_schema`, `get_deck_summary`, `compile_report`, `create_presentation`, `edit_slides`, `apply_operations`, `preview_presentation`, `finalize_presentation`, and `register_assets`. While [proposal mode](#proposal-mode) is on, `propose_presentation`, `accept_proposal` and `set_proposal_mode` are advertised with them, and while [review mode](#review-mode-experimental) is on, `open_review`, `list_review_comments`, `update_review_comments` and `wait_for_review`. `discover_tools({query?,offset?,limit?})` returns names and concise descriptions, of the tools and of the operations of `apply_operations`, best hits first. Any word of the query makes a hit, and a word that few of them have counts for more; a word that is the name, a word of it or the beginning of one counts most, then one that begins a word in the first sentence of the description, then in the rest, then any other. `unmatched_terms` lists the words that nothing has. An operation comes as `{operation,tool:"apply_operations",description,show_with}`, where `show_with` is the `get_tool_schema` call for its fields, and a term that is the name of a [removed tool](#removed-tools), or of a tool whose mode is off, as an entry of `unavailable:[{name,use}]`. `get_tool_schema({name,only?,complete?})` returns one self-contained JSON Schema, as described below. Profiles control initial tool discovery and `structuredContent` duplication, not authorization or `detail` defaults: the full runtime validator is unchanged, and `--tool-profile full` exposes all tools while keeping `detail:"summary"` as the default when `detail` is omitted across `preview_presentation`, `finalize_presentation`, `part_catalog`, `layout_patterns`, `get_design` and `find_icons`. (Migration note: previously `--tool-profile full` restored `detail:"full"` when `detail` was omitted; callers that relied on implicit full responses under `--tool-profile full` must now pass `detail:"full"` explicitly.)

A published schema is short: it shows what most calls need, and names the rest
together with the call that shows it. The initial batch schema has text, rect, shape
and connector elements, pictures, managed parts and metadata; it names the
other elements and operations, and of the data of a part only its `kind`. Fields
of an object that few calls need are named in its description (`Also axis,
bubble_sizes, …`). Three calls go further:

| Call | Answer |
| --- | --- |
| `get_tool_schema({name})` | The short schema of the tool. It joins the tool list, unless it stands there already |
| `get_tool_schema({name,only})` | 1-32 names of operations, element types, kinds of data, part presets or such fields, with all their fields: `{name:"apply_operations",only:["table","update_chart"]}` or `{name:"create_part",only:["flow/swimlane"]}`. An operation then has a description that the listed schema leaves out. A tool of the initial list keeps its listed form, so the list does not change |
| `get_tool_schema({name,complete:true})` | The whole schema, which also takes the place of the short one in the tool list |

What a short schema leaves out is no restriction: a call that the server accepts
agrees with every published form of its schema, and the runtime validator is the
same for all of them. Four tools outside the initial list are retained, a complete
batch schema among them; the oldest one makes room for the next, and eviction
restores the short batch declaration without rejecting otherwise valid calls. Each
change is announced as a tool-list change. For a managed part,
`part_catalog({preset_id})` returns an example and its `data_schema`, so no other
schema has to be read before `add_part`.

A definition stands where it is used, or once in local `$defs` where a reference is
shorter; schemas are generated lazily and cached. No cross-tool schema registry is
assumed. The official SDK still validates calls against the original Zod schema. The
initial list of ten tools is about 40.8KB, and a test keeps it under 40KiB; the
list of `--tool-profile full` is about 0.81MB. The initial batch schema is about 17KB,
1 to 25KB with one name in `only` (the longest is `compose_slide`), and about
110KB complete; that of `create_part` is 3 to 5KB with one preset and 52KB complete. These
are serialized JSON bytes, not token counts or an end-to-end timing guarantee.

`undo` and `redo` answer with `{deck_id,revision,hash,can_undo,can_redo}`: the state that the next edit starts from, as after every other edit, and whether there is another step to take. With the full tool profile, too, an edit whose answer names the revision names the hash.

`get_deck_summary()` returns everything that is open and the room left: `decks` with IDs, titles, revisions/hashes, slide counts, Undo/Redo state, last successful operation and last presentation export, and `max_decks`, the number of decks that can stay open at once (8); `sources:[{source_id,name,format,byte_length,sha256,table_count}]` and `max_sources` (8); and `assets` with `usage` and `root_count`, the number of `--asset-dir` folders. Every tool that adds a deck (`create_presentation`, `create_guided_presentation`, `open_presentation`, `recover_presentation`, `generate_report`, `compile_report`, `compile_data_report`) fails with the same message once that many are open: `At most 8 open decks per session (8 open). Use get_deck_summary to find handles you no longer need and close_deck to release one; export unsaved work first.` A deck that an overlapping call is still opening counts toward the limit, and the message then names both numbers, for example `(6 open, 2 opening)`. `close_deck` releases a handle and its Undo history; `authoring_capabilities` reports the limit as `limits.open_decks`. `get_deck_summary({deck_id,offset?,limit?,slide_id?})` returns up to 32 slides (16 by default), each with `open_comments`, the number of its active comment threads; selecting a slide instead returns paginated element IDs, parent IDs, parent-local frames and at most 160 Unicode scalars of text per element, and with the same `offset` and `limit` its `comments:[{id,format,parent_id,author,status,text_preview,text_truncated}]`: a reply names the comment that it answers as `parent_id`, and `format` is `modern` or `legacy`. `next_offset` identifies more entries. Neither call clones the complete document, calls core, renders, writes files or includes image bytes, original packages, source text or notes. SDK consumers can use `session.getSummary({offset?,limit?,slideId?})`. Summaries do not prove a slide is finished or visually correct.

Summaries also include `masters:[{id,name}]` and
`layouts:[{id,name,master_id,source_id?}]`. These bounded metadata lists are
independent of slide/element pagination and contain no design element payloads.

Compact successful mutation replies include current revision/hash and Undo/Redo flags. Stale revision/hash guards are unchanged: hashes are not silently omitted or replaced with the latest value. The server automatically tracks successful operations and exports; callers do not need a manual progress file to recover an open handle after context loss. This is process-local memory, not crash recovery or automatic plaintext persistence. Export or explicitly retain recovery data before reconnecting.

`part_catalog` returns 12 entries without examples/schema by default in every profile; `preset_id` returns one example and `data_schema`, the JSON Schema of the `data` that this kind of part takes. `find_icons` defaults to 20 entries and takes a `library` and a `category`. Both accept `query`, `offset`, `limit`, and `detail:"full"`. Unfiltered `detail:"full"` (including when `query` is omitted or whitespace-only) returns the complete catalog (`part_catalog` includes all examples and `schema`, while filtered `part_catalog` with `detail:"full"` returns matched examples without `schema`). `discover_tools`, `part_catalog`, `layout_patterns`, and `find_icons` split `query` on whitespace; `discover_tools` matches any term (one of one or two Latin letters or digits only as a whole word), Lucide icons [their own way](#typed-authoring-batches), the others match items containing all terms, as case-insensitive substrings in any order. When a nonempty `query` matches zero items of a catalog, the response includes `match_mode:"all_terms"`, `terms`, `unmatched_terms`, and up to five `partial_matches:[{id,name,matched_terms}]` ordered by matched-term count descending and then candidate order (original catalog order, or `part_preset` ranking order when `layout_patterns` is called with `part_preset`). For `find_icons` such a match has the `name` that an icon field takes and the `title`.

`preflight_presentation({deck_id,checks?,options?})` answers `{deck_id,revision,hash}` and one report for each of `checks`: `layout` (the default, and the only one that takes `options`: the core request `preflight_presentation` for the pages of `options.page_indices`, at most eight and by default the first eight; its `page_scope:{total,selected,unselected}` counts the pages left out), `measurements` (`measure_layout`), `accessibility` (`check_accessibility`) and `personal_data` (`inspect_document`), the last three for the whole deck. The structure of a deck is checked by every edit and every opening.

### Removed Tools

These names were MCP tools and are none any more. A call of one changes nothing and answers with the call that does its work now, whatever its arguments are; `get_tool_schema` and `discover_tools` give the same answer. The operations take the fields that the tools took, beside `deck_id`, `expected_revision` and `expected_hash`, which every edit, `get_deck_summary` and `get_document` give as `revision` and `hash`. When their mode is off, the tools of [review mode](#review-mode-experimental) say how to start the server.

| Former tool | Now |
| --- | --- |
| `add_elements` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_elements","slide_id":"s2","elements":[{"type":"rect","id":"box","x":72,"y":120,"width":500,"height":80,"fill":"@accent1"}]}]})` |
| `set_frame` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_frame","slide_id":"s2","id":"t","frame":{"x":72,"y":120,"width":500,"height":80}}]})` |
| `set_frames` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_frame","slide_id":"s2","id":"t","frame":{"x":72,"y":120,"width":500,"height":80}},{"op":"set_frame","slide_id":"s2","id":"box","frame":{"x":72,"y":120,"width":500,"height":80}}]})` |
| `set_text_style` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_text_style","slide_id":"s2","ids":["t"],"style":{"bold":true}}]})` |
| `set_surface` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_surface","slide_id":"s2","ids":["box"],"surface":{"fill":"@accent1"}}]})` |
| `set_effects` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_effects","slide_id":"s2","ids":["box"],"effects":{"shadow":null}}]})` |
| `set_text_padding` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_text_padding","slide_id":"s2","ids":["box"],"padding":null}]})` |
| `set_rich_text` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_rich_text","slide_id":"s2","id":"t","paragraphs":[{"runs":[{"text":"New words"}]}]}]})` |
| `compose_slide` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"compose_slide","slide_id":"s2","id":"page","spec":{"title":"The message","pattern":{"id":"focus/full"},"slots":{"primary":{"kind":"part","spec":{"version":1,"preset":"flow/open-steps","title":"Steps","data":{"kind":"open_steps","steps":[{"label":"Ask"},{"label":"Decide"}]}}}}}}]})` |
| `set_slide_background` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_slide_background","slide_id":"s2","color":"@lt2"}]})` |
| `set_connector` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_connector","slide_id":"s2","id":"line","connector":{"color":"@dk1","stroke_width":2,"arrow":true}}]})` |
| `set_picture_crop` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_picture_crop","slide_id":"s2","id":"photo","crop":{"left":0.1}}]})` |
| `set_hyperlink` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_hyperlink","slide_id":"s2","id":"t","link":"https://example.com"}]})` |
| `set_shape_adjustment` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_shape_adjustment","slide_id":"s2","id":"box","adjustment":{"name":"adj","value":10000}}]})` |
| `add_picture` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_picture","slide_id":"s2","id":"photo","asset_id":"photo:meeting","alt":"A meeting","fit":"cover"}]})` |
| `update_chart` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"update_chart","slide_id":"s2","id":"chart","categories":["Q1","Q2"],"series":[{"name":"Orders","values":[3,5]}]}]})` |
| `remove_elements` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"remove_elements","slide_id":"s2","ids":["old"]}]})` |
| `update_notes` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"update_notes","slide_id":"s2","notes":"What to say"}]})` |
| `set_table_headers` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_table_headers","slide_id":"s2","element_id":"table","policy":"first_row"}]})` |
| `set_accessibility` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_accessibility","slide_id":"s2","element_id":"chart","metadata":{"description":"Orders rose from 3 to 5"}}]})` |
| `add_part` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_part","slide_id":"s2","id":"steps","spec":{"version":1,"preset":"flow/open-steps","title":"Steps","data":{"kind":"open_steps","steps":[{"label":"Ask"},{"label":"Decide"}]}}}]})` |
| `update_part` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"update_part","slide_id":"s2","id":"steps","spec":{"version":1,"preset":"flow/open-steps","title":"Steps","data":{"kind":"open_steps","steps":[{"label":"Ask"},{"label":"Decide"}]}}}]})` |
| `add_graph` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_graph","slide_id":"s2","id":"map","spec":{"version":1,"title":"Request path","nodes":[{"id":"app","label":"App","x":80,"y":200},{"id":"store","label":"Store","x":480,"y":200}],"edges":[{"id":"saves","source":"app","target":"store","label":"saves"}]}}]})` |
| `update_graph` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"update_graph","slide_id":"s2","id":"map","spec":{"version":1,"title":"Request path","nodes":[{"id":"app","label":"App","x":80,"y":200},{"id":"store","label":"Store","x":480,"y":200}],"edges":[{"id":"saves","source":"app","target":"store","label":"saves"}]}}]})` |
| `replace_deck` | `apply_transaction({deck_id, expected_revision, operations:[{"op":"replace","path":"/deck","value":{"version":1,"title":"Synthetic","width":1280,"height":720,"slides":[{"id":"s1","title":"New","background":"@lt1","notes":"","elements":[]}]}}]})`. The value is the whole deck. |
| `list_decks` | `get_deck_summary()` |
| `list_assets` | `get_deck_summary()` |
| `get_deck` | `get_document({deck_id})`. The scene is its field deck; slide_id reads one slide. |
| `get_graph` | `get_document({deck_id, slide_id:"s2", id:"map"})`. The graph is spec.data.graph. |
| `get_session_recovery` | `get_document({deck_id, history:true})` |
| `recover_session` | `recover_presentation({document_json})` |
| `verify_recovery` | `recover_presentation({document_json})`. It makes the same checks and opens a deck; close_deck releases it again. |
| `set_capacity_profile` | `open_presentation({asset_id, capacity_profile:"standard"})`. Choose the limits when a deck is opened or created; an open deck keeps them. The default is the largest. |
| `validate_deck` | `preflight_presentation({deck_id, checks:["layout","measurements"]})`. Every edit and every opening checks the structure by itself. |
| `measure_layout` | `preflight_presentation({deck_id, checks:["measurements"]})` |
| `check_accessibility` | `preflight_presentation({deck_id, checks:["accessibility"]})` |
| `inspect_document` | `preflight_presentation({deck_id, checks:["personal_data"]})` |
| `render_element_preview` | `preview_presentation({deck_id, options:{"page_indices":[0]}})` |
| `compute_chart_presentation` | `preview_presentation({deck_id, options:{"page_indices":[0]}})`. The picture shows trend lines, error bars and axes; the SDK has their numbers (computeChartPresentation). |
| `add_object` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_elements","slide_id":"s2","elements":[{"type":"table","id":"plan","x":72,"y":120,"width":500,"height":80,"rows":[["Step","Owner"],["Draft","Design"]],"font_size":16}]}]})`. Give a new object its content at once; the core fills in the look of tables and charts. |
| `create_object` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_elements","slide_id":"s2","elements":[{"type":"table","id":"plan","x":72,"y":120,"width":500,"height":80,"rows":[["Step","Owner"],["Draft","Design"]],"font_size":16}]}]})`. Give a new object its content at once; the core fills in the look of tables and charts. |
| `add_diagram` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_part","slide_id":"s2","id":"flow","spec":{"version":1,"preset":"flow/open-steps","title":"Steps","data":{"kind":"open_steps","steps":[{"label":"Ask"},{"label":"Decide"}]}}}]})`. It takes 2-5 steps; more make a diagram (diagram/custom of part_catalog). |
| `transform_graph` | `apply_graph({deck_id, expected_revision, slide_id:"s2", id:"map", operations:[{"op":"put_node","node":{"id":"cache","label":"Cache","x":280,"y":360}}]})`. It changes the slide itself, in one Undo. |
| `set_proofing_language` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"set_text_style","slide_id":"s2","ids":["t"],"style":{"language":"ja-JP"}}]})` |
| `format_text_element` | `format_text({deck_id, expected_revision, slide_id:"s2", id:"t", start:0, end:3, style:{"bold":true}})`. It changes the slide itself, in one Undo. |
| `replace_element_text` | `replace_text_content({deck_id, expected_revision, slide_id:"s2", id:"t", text:"New words"})`. It changes the slide itself, in one Undo. |
| `set_table_cell_text` | `edit_table({deck_id, expected_revision, slide_id:"s2", id:"table", operations:[{"op":"set_cell_text","row":1,"column":1,"text":"3"}]})`. It changes the slide itself, in one Undo. |
| `capacity_profiles` | `authoring_capabilities({topic:"limits"})` |
| `design_capabilities` | `authoring_capabilities({topic:"fields"})` |
| `object_catalog` | `authoring_capabilities({topic:"shapes"})` |
| `provider_status` | `authoring_capabilities({topic:"models"})` |
| `segmentation_status` | `authoring_capabilities({topic:"models"})` |
| `sample_report` | `get_tool_schema({name:"compile_report"})`. The resource aislide://report/example holds a whole report. |
| `best_practice_profiles` | `best_practice_guide()` |
| `proposal_guide` | `propose_presentation()` |
| `recipe_catalog` | `recommend_recipes()` |
| `component_styles` | `get_design({deck_id, component_profile:"technical_briefing"})` |
| `design_tokens` | `get_design({deck_id})` |
| `design_presets` | `get_design()`. With preset_id it gives that preset complete. |
| `design_defaults` | `get_design({preset_id:"trust"})`. With deck_id and detail:"full" it gives the design of a deck, which update_design takes back. |
| `graph_catalog` | `part_catalog({preset_id:"diagram/custom"})`. get_tool_schema shows the operations of apply_graph. |
| `import_proofing_dictionary` | `proof_text({text, language:"en-US", dictionary:{"format":"wordlist","content":"slide\nreport"}})` |
| `set_layout_patterns` | `layout_patterns()`. It is always there and needs no switch. |
| `open_pptx` | `open_presentation({asset_id})`. register_assets gives the asset_id, for a path or for bytes; close_asset frees it again. |
| `import_template` | `open_presentation({asset_id, template:{"include_sample_slides":false}})`. The file says that it is a template. register_assets gives the asset_id, for a path or for bytes; a THMX takes no template. |
| `inspect_template` | `inspect_file({asset_id, include:["template"]})`. register_assets gives the asset_id, for a path or for bytes. |
| `inspect_master_source` | `inspect_file({asset_id, include:["masters"]})`. register_assets gives the asset_id, for a path or for bytes. |
| `inspect_font` | `inspect_file({asset_id, include:["fonts"]})`. register_assets gives the asset_id, for a path or for bytes. |
| `inspect_pptx_fonts` | `inspect_file({asset_id, include:["fonts"]})`. register_assets gives the asset_id, for a path or for bytes. |
| `list_fonts` | `get_design({deck_id})`. The fonts are in embedded_fonts. |
| `register_asset` | `register_assets({assets:[{"path":"logo.png"}]})` |
| `create_asset` | `register_assets({assets:[{"base64":"PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0IiBoZWlnaHQ9IjQiPjxyZWN0IHdpZHRoPSI0IiBoZWlnaHQ9IjQiLz48L3N2Zz4=","mime_type":"image/svg+xml"}]})`. An SVG goes in with add_asset, a PNG or JPEG with the operation add_picture. |
| `create_graph_icon` | `register_assets({assets:[{"base64":"PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciIHdpZHRoPSI0IiBoZWlnaHQ9IjQiPjxyZWN0IHdpZHRoPSI0IiBoZWlnaHQ9IjQiLz48L3N2Zz4=","mime_type":"image/svg+xml"}]})`. Give the asset_id in the icon field, {"asset_id":"..."}: an SVG is drawn there; prepare_assets makes a large PNG or JPEG smaller. A field named image takes a PNG or JPEG only. |
| `edit_image` | `prepare_assets({assets})`. Each of assets is {asset_id, params} with the params of edit_image; register_assets takes the image first. |
| `lucide_icons` | `find_icons({query:"security", library:"lucide"})` |
| `lucide_icon_assets` | `apply_operations({deck_id, expected_revision, expected_hash, operations:[{"op":"add_picture","slide_id":"s2","id":"mark","icon":{"name":"ShieldCheck"},"alt":"Protected"}]})`. The icon fields of parts and graphs take the same {"name":"ShieldCheck"}; a field named image takes a PNG or JPEG only. |
| `architecture_icons` | `find_icons({query:"sql database", library:"azure"})` |
| `architecture_icon_assets` | `find_icons({query:"analytics", library:"aws"})`. The name of a hit goes into an icon field, {"name":"aws/category/analytics"}, or into icon of the operation add_picture. |
| `register_review_attachments` | `register_assets({assets})`. Each of assets is {deck_id, review_attachment} with the ID of one image. |
| `get_review_attachments` | `list_review_comments({deck_id, attachment_ids})` |
| `close_source` | `close_asset({source_id})` |
| `export_pptx` | `export_file({deck_id, filename:"deck.pptx"})` |
| `export_template` | `export_file({deck_id, filename:"deck.potx"})`. The ending decides: .potx or .thmx. |
| `export_static` | `export_file({deck_id, filename:"deck.pdf", options:{"page_indices":[0]}})`. The ending decides: .pdf, .png or .jpg; the options are the same without format. |
| `export_powerpoint_interactive` | `export_interactive({deck_id, filename:"lab.pptx", target:"powerpoint", runtime_url:"https://localhost:4198/office.html", catalog:{"kind":"file_system","location":"\\\\localhost\\AddIns"}})` |
| `export_copilot_interactive` | `export_interactive({deck_id, filename:"lab.pptx", target:"copilot", acknowledged_experimental:true})` |
| `compile_interactive` | `export_interactive({deck_id, filename:"lab.pptx", target:"powerpoint", runtime_url:"https://localhost:4198/office.html", catalog:{"kind":"file_system","location":"\\\\localhost\\AddIns"}})`. All states of the interactive parts are written into the file; the SDK returns them as JSON (compileInteractive). |
| `powerpoint_addin_manifest` | `export_interactive({deck_id, filename:"lab.pptx", target:"powerpoint", runtime_url:"https://localhost:4198/office.html", catalog:{"kind":"file_system","location":"\\\\localhost\\AddIns"}})`. The manifest is written beside the file; the SDK returns it alone (powerpointAddinManifest). |

### Icons By Name

An `icon` field of a part, a graph, a card or a metric takes an icon by its name, in one step:

```json
{ "label": "Access control", "icon": { "name": "shield-check" } }
{ "label": "Backup", "icon": { "name": "database-backup", "color": "@accent2" } }
{ "label": "Amazon analytics", "icon": { "name": "aws/category/analytics" } }
```

This holds for graph nodes and boundaries, icon cards, icon rows, icon columns, step cards, the items of `contrast/panels`, and the items of `cards` and the `metric` of a slide composed from a pattern, in every tool that takes a part, a graph, a composition, a batch, a guided presentation or a slide revision. `{base64,mime_type}` and `{asset_id}` stay the two other forms; a field takes one of the three. The operation `add_picture` takes `icon:{name,color?,stroke_width?}` in the place of `asset_id` or `base64`, with its own `alt`; without a color the icon has the accent, or what stands out from the page.

| Field | Meaning |
| --- | --- |
| `name` | Lucide name in kebab-case, snake_case or PascalCase, or the ID of an Azure, AWS or GCP icon, which has a slash. `find_icons` finds both. A cloud icon keeps its own colors, so `color` and `stroke_width` are refused, and it needs the [pack](authoring/cloud-icons.md) that the operator installs |
| `color` | Six-digit RGB or a theme color such as `@accent2`, used as given. Without it the icon takes the accent of its card, row, column, panel or part; in a graph the text or outline color of its node, or the heading or outline color of its boundary, where one is set; otherwise the accent of the deck |
| `stroke_width` | 1 to 3, default 1.8 |
| `alt`, `decorative` | Without either the icon is decorative, because the label beside it says what it means. An `alt` makes it a described picture; `decorative:false` alone describes it by its name |

A color that the icon takes from its surroundings has to reach a contrast of 3:1 against the fill behind it. If none does, the accent is darkened, or lightened on a theme with a dark page, and where that is not enough the icon gets the dark or light text color of the theme.

The server draws the icon 256 pixels large and sends core the picture, about 6 KB; a cloud icon is the PNG of the pack. The document holds that picture and never the name: `get_document` and a reopened PPTX return the picture, and the icon keeps its color when the theme changes later. To draw it again, give the name in `update_part` or `update_graph`. `layout_graph` returns the names it was given, so that `add_graph` draws the icons for its slide. `create_part` and `create_graph` use the colors of their `theme`, guided creation those of `brand_color`. The server keeps the 256 icons it drew last, so a preview and the call that applies it use the same bytes. The 128 KiB of edits in `preview_slide_revision` count the pictures.

An unknown name is refused before anything is drawn or changed. One error lists all unknown names of the call, each with its path and up to five near names:

```text
/operations/0/spec/data/cards/0/icon/name: icon "secure-shield" is not in the installed Lucide library; near names: ShieldCheck, Shield, ShieldCog, ShieldHalf, ShieldKeyhole
```

Fields that take a picture take PNG and JPEG and refuse a name and the handle of an SVG: `image` of a step card or an image column, `screenshot_callouts`, the `image` block, the images of a report and of recipes, and `asset_id` of `add_picture`. An SVG goes in with `add_asset` or in an icon field. Names belong to the MCP server; core, the CLI and the SDK take the picture.

### Preset Photos

AISlide brings 24 photos for the slides that open, divide and close a deck. They are from Wikimedia Commons, under CC0 1.0, which asks for no credit. The program holds them, so nothing is downloaded and nothing has to be set up. A picture takes one by its name:

```json
{ "asset_id": "photo:meeting", "alt": "" }
{ "base64": "photo:meeting", "mime_type": "image/jpeg", "alt": "" }
```

The first form is for MCP, the second one for core, the CLI and the SDK. Business: `meeting`, `team`, `desk`, `office`, `city`, `technology`, `finance`, `logistics`, `factory`, `construction`, `shop`, `cafe`, `energy`, `health`. General: `sky`, `stars`, `sea`, `mountain`, `forest`, `morning`, `road`, `books`, `community`, `food`.

A name stands wherever a request has a picture, an object with `base64` and `mime_type`: `image` of a report section, the `picture` and `image` blocks of `compose_slide`, `add_picture`, `create_picture`, `edit_image` (`prepare_assets` over MCP), recipe images, and the pictures of parts and graphs. It takes none of the 32 places for assets, and `close_asset` refuses it. Fonts, archives and evidence files take no name. Core puts the bytes in before anything else reads the request, so a document, a saved PPTX and an Undo step hold an ordinary JPEG of 1920x1280 px and never the name; a file needs no AISlide to show it. A name inside a stored `document` is not looked up.

- An unknown name is refused with its place and all names: `report.sections[0].image: there is no preset photo "warehouse"; there are meeting, team, ...`.
- `focus` left out is the point that the catalog names for the photo. `alt` stays as given: empty for the mood alone, or what is to be seen, for which `shows` is a start.
- The bytes count against the size of the request. Where they have no room, the first picture that does not fit is named.
- `preset_photos` always returns all photos in the same order, and the caller chooses by the content. Over MCP each entry has `use`, the object to copy, with `group`, `subject`, `shows`, `mood`, `tone`, `calm` (the side with room for words: `left`, `right`, `top` or `none`), `people` and `author`. `origin` and `license` say where they are from, `own` says how an own picture gets into this server, and that without `--asset-dir` only a client that sends the bytes can bring one in. Core and SDK return the whole catalog: also `focus`, `source`, `evidence` of the license and the SHA-256 of the file and of its original.
- A name never gets another picture, `focus` or `shows`, because a report that is sent again would change its slide. A better photo gets a new name, such as `meeting-2`. The SHA-256 finds a photo again in a deck.
- Studio offers the photos under "Add picture" and "Replace picture", with a search over `subject` and `shows` in both languages. The grid shows small copies that are part of Studio (300x200 px, about 220 KB together; `tools/prepare-photos.mjs --small` makes them); only the chosen photo is read from the core.
- `apply_image_edit` with a photo cuts it to the frame around its `focus`.

When `compile_report` makes a deck with a design preset that has a cover, a chapter page, a statement, a quote or a closing slide and a picture on none of them, its answer has one sentence in `hint`: no picture was chosen, and `preset_photos` lists fitting ones. It is no issue, and a changed report does not repeat it. [Which photo to choose](authoring/report-sections.md#choosing-a-picture) is in the guide.

### Local Asset Handles

`register_assets({assets})` is the one way in for files, 1-32 at once, all or none. Each of `assets` is
`{path,root?}`, a file under an approved startup root, or `{base64,mime_type,name?}`, the bytes themselves,
for a client without such a folder. Results preserve input order; duplicate
content/type reuses a handle. Failures and cancellation retain no new batch
assets. A ctime-only filesystem change triggers one bounded content-hash
revalidation with the same path/identity checks; changes to identity, size,
mtime or content reject. No mutation is retried and no root is widened.

`prepare_assets({assets:[{asset_id,params}]})` prepares 1-32 registered PNG/JPEG
images or preset photos using the existing core `ImageEditParams` (explicit resize, format,
color adjustments, a background color made transparent). All prepared results are retained atomically, with
`source_asset_id` and new/reused IDs. Original files/handles and documents are
unchanged. `apply_image_edit` takes such a handle with its width and height.

Registration, preparation, listing and closing return `usage` with
`scope:"process_asset_registry"`, `asset_count`, `asset_limit`,
`remaining_assets`, `raw_byte_length`, `raw_byte_limit`,
`remaining_raw_bytes`, and `document_budgets_included:false`.
Raster metadata additionally reports `raster_cost.encoded_byte_length`
(base64 payload bytes), `rgba_byte_length` (width * height * 4), and
`document_total_included:false`. These help plan insertion, but are not a
document capacity approval: repeated placements count toward encoded payload
limits, unique rasters toward decode budgets, and other document content also
consumes capacity. All previous per-file, registry and document limits remain.

The operator can add up to eight repeatable `--asset-dir path` startup options. No roots are enabled implicitly by `--output-dir`, and requests cannot add or widen them. `{path:"image.png",root:0}` snapshots a relative regular file. The answer has `asset_id`, name, type, size and SHA-256 of each asset, never bytes or absolute source paths. PNG/JPEG also return core-decoded pixel `width`/`height`, and an SVG its shape, the longer side 640; an EMF or WMF is kept as the SVG that the core makes of it, and `source_mime_type` says so. Decoder identity and dimensions are checked before registration and reused by immutable hash. Invalid rasters, metadata or cancellation leave the registry unchanged. Parent traversal, absolute paths, symbolic links/junctions, alternate streams and device names reject. Root, path and handle identity, size and timestamps are checked around bounded reads. Roots must be trusted against hostile concurrent local filesystem modification; this is not an OS sandbox or a protection-removal API.

Limits: PNG/JPEG 1MiB, SVG/EMF/WMF 256KiB, PPTX/POTX/THMX 16MiB, TTF/OTF 12MiB, and CSV/JSON/XLSX/Markdown/text/PDF evidence 2MiB. At most 32 immutable handles and 64MiB of raw bytes are retained, deduplicated by format and SHA-256; base64 storage additionally costs about one third. `get_deck_summary()` recovers IDs without scanning folders or returning content; `close_asset({asset_id})` releases registry bytes without changing documents that already contain the asset, and `close_asset({source_id})` an ingested source. Registration validates pictures: PNG/JPEG decoding, and the bounded content of SVG, EMF and WMF; other formats are validated when used. An error says which entry of the batch it is about, such as `assets[2] (logo.svg): …`. It does not establish rights, a license or Office compatibility.

Existing top-level binary inputs accept exactly one of `base64` or `asset_id`; MIME type can be inferred for a handle. `apply_operations` supports handles in `add_picture`, and managed graph/part inputs support `icon:{asset_id,alt?}`. An icon needs no handle there: give it [by name](#icons-by-name). `open_presentation({asset_id})` and `inspect_file({asset_id})` take registered files only. Expansion is budgeted and passed through strict input validation and the same shared core, retaining type, source protection and font-consent requirements. Existing document-capacity limits can be lower than registry limits. No URL fetch, imported relationship execution or source overwrite is added.

MCP retains up to eight document and source handles. `ingest_source` returns a source handle; `compile_data_report` consumes it. `get_document` includes revision and sources. `apply_transaction` requires a revision. `update_text`, `undo`, `redo`, `open_presentation` and `export_file` use the shared document/session behavior.

One MCP answer carries at most 8 MiB, and no more than the request budget of the capacity profile or, with images, 4 MiB. Clients built on the MCP SDK end the connection when a message is above 10 MiB, which would end the server and lose every open deck. An answer above the limit is replaced by an error that names the tool, the size and the limit and says what to ask for instead, for example `get_document: the answer is 27.3 MiB (28580342 bytes), above the 8.0 MiB (8388608 bytes) that one answer may carry. Nothing was changed and every deck stays open. Call get_document with binary:"omit" …`. A tool that changes the deck has changed it by the time its answer is measured; its error says so and asks to read the current revision before any retry. The error of `ingest_source` names the `source_id` under which the source is kept, so that `close_asset` can release it: a deck made from a source of that size could not be saved as PPTX, whose provenance record holds at most 2 MiB. An error can quote what its request held, such as the name of a field that does not exist; an error above 8 MiB is cut to its beginning and states its size. The id of a request goes back with its answer and is never cut: a request whose id is above 1 MiB as JSON is not carried out, and the error that says so (code -32600) has no id.

`get_document({deck_id,slide_id?,id?,history?,binary?})` returns the document; with `slide_id` `{deck_id,revision,hash,slide,parts}`, the slide and its entries of `parts`; with `slide_id` and `id` `{deck_id,revision,hash,slide_id,element,spec?,stale?}`, one object, also of a group, with its definition when it is a managed part; with `history:true` the session [for recovery](#static-export-and-recovery). By default it returns every value, which `recover_presentation` needs. For a deck with pictures or an opened file, pass `binary:"omit"`: every base64 value (`base64` of pictures, icons and embedded fonts, `svg` of vector pictures, and `origin.base64`, the opened file) is then `""`, and `omitted.binary` lists each as `{path, bytes}`, a JSON Pointer from the root of the answer and the size of the bytes left out. Everything else, including `revision` and `hash`, is the same as in the whole document. Only a report names its pictures by their hash (`aislide-media:sha256:…`) instead, so that `compile_report` with the `deck_id` takes it back after a change. That answer is for reading, not for recovery; `export_file` saves the whole deck to a file.

`get_design({preset_id?,deck_id?,component_profile?,detail?})` is the read-only MCP tool for designs. Without arguments it returns `{presets}`, the seven presets with masters and layouts but not their elements, and `default:true` on the one that a new deck has when none is named; with `preset_id` that preset complete. With `deck_id` it returns `{deck_id,revision,hash}`, the [design tokens](#design-tokens) of the deck with `theme_fonts`, and `embedded_fonts`; `component_profile:"technical_briefing"` adds the [profile](#semantic-recipes) under the same name, and `detail:"full"` adds `design`: the theme, masters and layouts as `update_design` takes them, so that sending them back changes nothing, or `null` for a deck that has none. `update_design`, `apply_design_preset`, `apply_theme`, and `assign_layout` require `deck_id` and `expected_revision`, plus their operation-specific inputs. `update_text` accepts top-level text boxes and preset-shape text. All these mutations are undoable and reject stale revisions.

Only `--output-dir` enables MCP file output. Each export accepts a bounded plain filename normalized to Unicode NFC: the stem must start with a Unicode letter or digit (`\p{L}`, `\p{N}`), use only Unicode letters, digits, combining marks (`\p{M}`), `_` or `-` (Japanese and other non-ASCII names are accepted, e.g. `109_取り込み量の検証結果_性能の説明.pptx`), stay within 1-80 stem scalars (1-60 for `finalize_presentation`'s `name`) and 255 UTF-8 bytes including any derived suffix (such as `.manifest.json` or `-page-NNN.png`), and reject path separators (`/` / `\`), `..`, control/format characters, Windows-forbidden characters (`<>:"|?*`), trailing whitespace or periods, and Windows reserved device names (`CON`, `PRN`, `AUX`, `NUL`, `COM1`-`COM9`, `LPT1`-`LPT9`, including superscript digits). The ending is exact: `export_file` takes `.pptx`, `.potx`, `.thmx`, `.pdf`, `.png` and `.jpg`, clean copies and interactive exports `.pptx`. No export overwrites a file: a name that is taken is refused with an error that names the files in the way and not their directory. Exports are written under a temporary name in the output directory first. When another program, such as a virus scanner, keeps that file open, its removal is tried again for less than half a second; if the file stays, the export is still a success and `cleanup_errors` in its answer names the file (`finalize_presentation` reports it as `published_with_error`). No generic path or shell operation exists. Model tools declare external-world behavior because operator-approved remote inference is possible. Imported relationships remain inaccessible regardless of model permissions.