# A Deck From An Outline

A report is a title and a list of sections. Each section is one slide: its message as the title, a layout, and the content. `compile_report` (MCP), `compile` (core, SDK) and `aislide generate` (command line) make the whole deck from it in one call.

Every section becomes a slide of one design: the `design_preset` that is named, or `trust`. The author says what belongs together and what the slide is about. The core decides how large the text is, where the boxes stand and which form the content takes. Nothing is drawn as a picture: charts, tables, shapes, diagrams and texts stay editable.

```json
{
  "design_preset": "trust",
  "report": {
    "title": "Synthetic rollout plan", "subtitle": "Proposal for the steering group", "period": "January 2027", "source": "Synthetic example",
    "sections": [
      {"title": "Synthetic rollout plan", "layout": "cover", "body": ["IT Operations"]},
      {"title": "What this proposal covers", "layout": "agenda"},
      {"title": "Where we stand", "layout": "section"},
      {"title": "Requests take four days, twice the target", "layout": "chart", "highlight": 3,
        "chart": {"kind": "column", "categories": ["Q1", "Q2", "Q3", "Q4"], "series": [{"name": "Days per request", "values": [2.1, 2.6, 3.3, 4.0]}]},
        "items": [{"label": "Forms come back", "detail": "One request in three lacks an approval."}, {"label": "Nobody sees the queue", "detail": "Teams ask by mail instead."}],
        "source": "Synthetic service desk log, 2026"},
      {"title": "What changes", "layout": "section"},
      {"title": "One portal replaces three ways to ask", "layout": "columns",
        "items": [{"label": "One form", "detail": "It asks only for what the approver needs.", "icon": {"name": "clipboard-list"}}, {"label": "One queue", "detail": "Everybody sees the state of a request.", "icon": {"name": "list-checks"}}, {"label": "One owner", "detail": "The service desk answers for the time it takes.", "icon": {"name": "user-check"}}]},
      {"title": "The trial decides about the rollout", "layout": "timeline", "highlight": 1,
        "items": [{"label": "Set up", "date": "2027-02"}, {"label": "Trial with two teams", "date": "2027-04"}, {"label": "Go live", "date": "2027-09"}]},
      {"title": "What we need from you", "layout": "closing", "items": [{"label": "Approve the trial", "date": "by 31 Jan"}, {"label": "Name two teams", "date": "by 15 Feb"}]}
    ]
  }
}
```

Icons by name (`{"name":"list-checks"}`) and pictures by `asset_id` are for MCP. The core, the command line and the SDK take the drawn icon and the bytes of the picture. A [preset photo](#preset-own-or-none) has a name everywhere.

## What A Section Takes

| Layout | Content | On the slide |
| --- | --- | --- |
| `cover` | `subtitle` and `period` of the report, the first line of `body`, and optionally an `image` | The title slide of the design |
| `agenda` | 2-7 `items`, a `date` as the time of a chapter. Without items it lists the titles of the `section` slides | The chapters |
| `section` | `body` as one or two lines below the title, and optionally an `image` | A divider in the look of the design, numbered when there are several |
| `columns` | 2-6 `items`, or 1-4 strings in `body` | Things side by side, as cards in a row or in rows |
| `process` | 2-6 `items`, or 2-4 strings of at most 80 characters in `body` | Things that are done or decided one after another, such as steps, phases and priorities: numbered, with arrows between them, or a numbered list where the explanations are long |
| `timeline` | 2-8 `items`, each with its `date`. `highlight` names one | Milestones on a line |
| `metrics` | 1-4 `metrics`, each with a `value` and its unit, a `label`, and optionally a `detail` and an icon. One metric needs `body`. With a `chart`, 2-4 metrics stand above it | Large numbers |
| `table` | `rows`, the first of them the header. `highlight` names the column that the slide is about, from 1 on | A table, and `body` as its [conclusion](#conclusions-notes-and-sources) |
| `chart` | `chart`, and 1-4 `items` as findings or up to 4 strings in `body`. `highlight` names a category | The chart with what it shows beside or below it, or a sentence of one line above it. See [the look of new charts](chart-look.md) |
| `image` | `image` with `alt` and optionally a `caption`, and `body` or 1-4 `items` | The picture with its explanation. Its form decides where the words stand |
| `diagram` | `part` (`preset` and `data` of a [part](README.md#choose-a-list-composition)) or `graph` (`nodes`, `edges` and `groups` without coordinates, [arranged along the arrows](../api.md#diagrams-without-coordinates)), and `body` | The diagram, a sentence below it or more text beside it |
| `quote` | Two strings in `body`: the words, and who said them. Optionally an `image` | A quotation |
| `statement` | One short sentence in `body`, and optionally an `image` | The sentence in large type. A longer text, or several strings, would be small there, so without an image they are a page with a title and ordinary text, or with cards where every string has a heading |
| `closing` | 2-4 `items` as next steps with a `date`, and `body` as a line between the title and them. Without items the title and `body` are the closing words: up to two lines below the title, or 3-4 strings as boxes. Optionally an `image` | The title as the last sentence, and the next steps below it |

The `data` of a `part` is what `part_catalog` shows as an example, unchanged. A section has no field for the title of the part: the slide shows the title of the section and no second one above the diagram. `diagram/custom` has a `title` and a `subtitle` in `data.graph`; they name the part and begin its description for readers who do not see it. They are not on the slide, and `SECTION_FIELD_UNUSED` with the severity `info` says so, unless they say the same as the title of the section or `data.graph.show_title` is `false`. The `interactive/*` presets take the title of the section as theirs, and need nearly the whole slide, so they have no room beside `body`.

A string in the `body` of `columns` or `process` may begin with its heading: on a line of its own, or, where every string has one, before a colon (`Access: who may see what`). The slide is then the one that `items` with a `label` and a `detail` make.

`title` has at most 100 characters. An item has a `label` of at most 80 and a `detail` of at most 240 characters; in an agenda 60 and 120, on a timeline 40 and 100. `highlight` counts from 0.

A cover, a section, a statement, a quote and a closing section can have [a picture](#pictures-on-covers-and-chapter-pages). Without one they are large type on the ground of the design.

Every section also takes:

- `source`: at most 180 characters at the foot of the slide, for the evidence of this slide. A long one takes a second line there. `Source:` stands before it, or `出典:` on a Japanese slide, unless the line says so itself. Without it the foot shows the title of the report. A cover, a chapter page and closing words without items have no such line: the notes name the source, and `SECTION_FIELD_UNUSED` says so.
- `notes`: what the speaker says. Without it the notes repeat `body`. The source follows in both cases.
- With `items`, `metrics`, a `table`, a `chart` or a `diagram`, `body` says something about the content.

### Conclusions, Notes And Sources

A string of `body` that says something about the content is its conclusion, one sentence as a rule, and the slide shows it prominently: in a band below the content, as a line above a chart, or beside it. A string that begins with a word for a caveat or a source stands below everything in small print, without a ground: `Note:`, `Caution:`, `Source:`, `注：`, `注意：`, `備考：`, `出典：`, `※`, `*` and the same in Korean and Chinese. The word needs a colon, a dash or a bracket behind it, so `Notebook sales rose` is a conclusion; behind a word that is not English a space does as well, but not behind the Korean `주` and `주의`. Several strings that begin with `* ` are a list and no notes. A string that is nothing but the label of made-up data is a note without such a word: `Synthetic data`, `Sample data`, `Illustrative values`, `合成データ`, `架空のデータ` or `サンプルデータ`, also with `only` or `のみ`. A body can have a conclusion and a note. A source alone belongs into the field `source`, which has the foot of the slide.

Where no arrangement has room for both, as beside a large table or with a chart below metrics in some designs, the note stands together with the conclusion in its place and size. So does a note that is all there is beside a single metric or on a statement.

The strings in `body` of `columns` and `process` are the cards and the steps, and those of a cover, a chapter page, a quote and a closing slide have places of their own, so nothing there becomes small print.

Series take the accents of the design in turn. A theme slot such as `@accent3` in `color` stays. Any other color gives way to the design, and the answer says so (`SERIES_COLOR_REPLACED`); `update_chart` sets it afterwards.

## Pictures On Covers And Chapter Pages

```json
{"title": "One harbor for all requests", "layout": "cover",
  "image": {"asset_id": "...", "alt": "Fishing boats in a small harbor at dawn", "arrangement": "half", "focus": [0.3, 0.5]}}
```

`image` works alike in all seven designs. Each of them has its own frame, corners and colors for it.

| Field | Meaning |
| --- | --- |
| `arrangement` | `half` (the default): beside the words. `full`: over the page, with the words on it. `band`: above the words, from margin to margin. A closing slide with next steps has the picture behind its message (`full`, also for `band`) unless it says `half` |
| `focus` | The point that stays in view where the picture is cut to its frame, as parts of its width and height. Without it the middle |
| `alt` | What the picture shows. Empty where it is there for the mood alone; it is marked as a decoration then |

- With `full` a dark veil in a shade of the design lies between the picture and the words. It is as dense as light words need on a white picture, so their contrast is at least 4.5:1 on every picture, also on one that somebody puts there later in PowerPoint. The price is that a dark picture gets a little darker than it had to. It goes as far as the longest line on the picture and thins out quickly behind it, so the right part of the picture looks as it is: put what matters there. After an edit with AISlide it ends with the words again. Words that somebody has made longer in PowerPoint may reach beyond it; `WORDS_BEYOND_VEIL` in the preflight advice names them.
- A title takes the largest size in which it stands on two lines, which are about equally long. Beside a picture the lines are short: a long title fits better below one (`band`), and a long `subtitle` or `body` below a title fits best with `full`. `LONG_TITLE` names a title of more than two lines.
- `PICTURE_ENLARGED` names a picture that is shown at more than 1.5 times its own size, with the pixels that are shown and the frame. 1920 px on the longest side are enough for a whole page. A picture of more than 8.3 million pixels is refused; `prepare_assets` makes it smaller.
- `caption` is for `image` sections. Name the source of a photo in `source` or in `notes`: the slide does not show it, and the notes keep it.

### Exchanging A Picture

- In the report: send it with another `image` in the same section, over MCP with `compile_report` and the `deck_id`. Only that slide is made anew, and edits by hand on it stay as [below](#changing-the-report-later).
- On the slide: `apply_image_edit`, or "Replace picture" in Studio, which offers the preset photos and a file. The frame, the corners and the veil stay, and a picture of another shape is cut to the frame anew; a preset photo keeps its own `focus` in view. `apply_image_edit` keeps the `alt`, because it serves for an edited copy of the same picture too: say with `set_accessibility` what another one shows. Studio empties it, because the words were about the old picture. When the report gets another `arrangement` later, this picture stays and goes to its new place.
- In PowerPoint: "Change Picture". It is an ordinary picture. PowerPoint decides how the other one is cut, so look at it.
- A slide without a picture: add `image` to its section. "Add picture" in Studio does that with a preset photo; a file becomes an ordinary picture there, and so does a photo on a slide that no such section of the report has made. In PowerPoint choose the layout with the same name and "picture beside", "picture over the page" or "picture above" and click the icon in the empty place. An empty place is not printed and not shown. AISlide puts the veil on a slide that it makes; a picture put into the place of "picture over the page" in PowerPoint has none.

### Decks From Before And Other Templates

A deck that was made when the designs had a pattern on these slides keeps it, also on slides that are added or made anew later. A slide with a picture is drawn without the pattern there. `apply_design_preset` with the same design gives the whole deck the look of today; `update_report` alone does not.

In the template of somebody else the picture stands at the same places as an ordinary picture, and the words have the colors of ordinary text. The picture places of such a template are not used yet: put the picture there in PowerPoint.

### Preset, Own Or None

Decide this before you write the outline.

- **Preset**: one of the 24 photos that come with AISlide, for a general subject. They are from Wikimedia Commons (CC0). Over MCP `"image": {"asset_id": "photo:meeting", "alt": ""}`, elsewhere `{"base64": "photo:meeting", "mime_type": "image/jpeg", "alt": ""}`. `preset_photos` says what each shows, its mood and tone, and where words can stand. No approval is needed; say at the end which photos the deck has and where they are from. The [names and rules](../api.md#preset-photos) are in the API contract.
- **Own**: a file of the user, or one that an assistant makes or gets with the consent of the user. Take one where the user gave it, and ask for one where the deck is about a real place, product, site or person, for which a general photo would be mistaken. Over MCP it needs a server that was started with `--asset-dir` and the folder of the pictures; without that no file has a way in, and only a preset or none is left.
- **None**: the user wants none, or nothing fits. The slides are made for that too.

### Choosing A Picture

1. Take two or three scenes from the title and the subject, and search words for each: a place, a material, light, people at their work. Not a symbol: no handshakes, gears, puzzle pieces, light bulbs or arrows.
2. Look for a quiet area where the words stand: on the left for `full`. For `half` and `band` any picture works whose subject survives the cut; say where it is with `focus`.
3. Keep one tone within a deck, which suits the accent of the design: a strong blue photo beside a red cover fights with it. Use one arrangement for all chapter pages. Do not repeat a photo; leave a chapter page without one instead.
4. A preset photo can be taken without asking. Otherwise take only pictures that the user has or has approved. Before each download name the picture, its source and its license, and ask. Never fetch one silently. Keep the credit in `source` or `notes`; a preset photo needs none.
5. `alt` says what is to be seen, not what it stands for. Leave it empty only for mere mood, as with a preset photo. Never call a preset photo your office, your customer or the site in question: it sets a mood and proves nothing.
6. Prepare an own one as JPEG with 1920 to 2560 px on the longest side and less than 1 MiB.
7. Go without a picture where none fits, where the rights are not clear, or where the title needs the whole page. The slides are made for that.

## How A Section Finds Its Form

The core knows several ways to set most sections and takes the first in which every text fits at the type sizes of the design and no text of a diagram is smaller than 14 px. Six items are cards in two rows. Five with explanations become a list, or three above two where one has none; five names alone stand in one row, or three above two where they need more room. A pie or ring stands beside its findings, where it is as large as the page is high, and other charts with many categories stand above theirs. With a note below, all findings beside a chart can be one text, because a row of cards would leave the chart too low. Steps with long explanations stand below one another, then as rows with the explanation beside the name, and at last on a rail with smaller text. Items with a few words and no explanation become large tiles. The body of a table is a message below it or stands beside it; where the table needs the whole page, it is a small line above it. One line of body stands above a chart, which then has the width of the page; more stands beside it, and beside a pie, a ring or more than eight horizontal bars, which need the height, all of it. [How a content slide is set](../api.md#how-a-content-slide-is-set) describes what happens inside the chosen form.

When the ways with icons leave no room for the texts, the slide shows the items without them, and `SECTION_ICONS_LEFT_OUT` names the section. `SECTION_FIELD_UNUSED` names content that the layout does not show, such as metrics in a `columns` section. Every way to compile a report answers with these codes in `issues`, the command line as well.

Text is never made smaller than the design has it, and nothing is left out in silence. A section that fits in no way is refused with its path, such as `report.sections[4]`, its fields without room, such as `items[2].detail`, and what to do. The answer lists all such sections at once. Correct all of them and send the report again.

A chart and a diagram get a description for readers who do not see them, from the title of the slide, or that which a diagram has of its own, and what they show, in Japanese where the slide has Japanese words and else in English. The first row of a table is declared as its header; its first cell may be empty. Both follow a change of the report and of the slide until somebody sets something else with `set_accessibility` or `set_table_headers` ([the rules](README.md#accessibility-of-managed-parts)).

## Without A Design Preset

When no preset is named, a new deck has `trust`. `theme` and `font_family` take the place of the colors and the fonts of the design in both cases. Only `create_presentation` knows `design_preset:"none"`, an empty page for an exact recreation.

Earlier versions made a report without a preset at fixed places. Such a file opens, looks and can be edited as before, and its slides keep that look: every change of its report without a `design_preset` is refused with `REPORT_WITHOUT_DESIGN`, also where the deck has got a date, a theme or a design since. Change the slide itself: a text, a chart and the notes with `apply_operations`, the cells of a table with `edit_table`. The error has the operations where a changed title, body, label or value stands on the slide as one text, and no other change of the report is among them. With a `design_preset` all slides of the report are made anew in that one, with the words of the report. So put into the report what was corrected on the slides. `SLIDE_EDITS_UNKNOWN` names the slides and the words that stood there by hand and are gone; changed charts and another look are not named. What somebody has drawn on them, slides that were added and links to the cells of source files stay, and one Undo brings all of it back.

The former places do not follow the text, and an export refuses one that has no room there (`TEXT_OVERFLOW`): shorten it on the slide, or name a preset for the report.

## Changing The Report Later

A document that was made from a report keeps it. `update_report` (`compile_report` with `deck_id` over MCP, `session.updateReport(report)`, "Report data" in Studio) takes the whole changed report, also in an opened PPTX that has one, and makes the slides of the changed sections anew. It is one step that can be undone, unless what it replaces takes more than the 4 MiB of an undo history, as several photos that were put on the slides by hand can. The page size, the embedded fonts, the masters for notes and handouts, and a date, a footer or numbers that are switched on for the deck stay. What the new slides leave out or change is named in `issues`, which Studio lists in the same dialog.

Which slides are made anew:

- A slide stays as it is, with every edit, setting and animation on it, as long as its section says the same: this version of AISlide draws the same from the report as it was and as it is now. What the slide itself shows by now does not matter, and neither does the version that made it. What a slide takes from elsewhere counts, such as the title of the report at its foot, the number of its chapter and the entries of an agenda that lists the chapters. So one change can concern all slides: the title of the report stands at the foot of each one whose section has no `source`. Its page number follows its place.
- Another `design_preset`, `theme` or `font_family` makes all of them anew. What the deck has by now, or none, does not, also where somebody has changed its colors or its layouts: such a change comes to the slides that are made anew after it. Where one section has no room in a changed layout, that alone makes no other slide anew.
- The notes change where the section says something else for them. Where only `source` of the report is another one, notes that somebody has written stay, and `SLIDE_NOTES_KEPT` names their slides, because they still name the former source.
- A slide that somebody has added, copied or imported stays, behind the slide that it stands behind, and goes with that. If that one is removed, it comes behind the nearest one before it that is still there, or to the front. Another `design_preset` puts it on the layouts of that one, and another theme or font changes it as `apply_theme` does. So it is with what somebody has drawn on a slide of the report. The issues name each text of these that has no room by then (`PRESET_TEXT_OVERFLOW`), that got smaller (`PRESET_TEXT_REDUCED`), or that PowerPoint gave something that AISlide cannot write anew, so that it keeps its look (`PRESET_TEXT_KEPT`).
- The answer has the ids of all of them in `slides` (`changes` over MCP): `kept`, `remade`, `added`, `removed` and `own`.

A slide that an earlier version of AISlide has made can have its body at another place than this version gives it, such as a note in the band below a table. When it is made anew, it keeps that arrangement as long as the section has the same `layout` and the same `body` and the design stays. With another body or another design it gets the arrangement of this version.

On a slide that is made anew each edit by hand stays where the report says the same as before. Where the report says something else there, the report wins and the edit is named:

| By hand | The report says there | On the slide |
|---|---|---|
| another text of a card, a metric or the body | the same | the text by hand |
| another cell of a table or point of a chart, by the names of its row and its column | the same | the value by hand, also if other rows are new |
| another diagram, picture, or number of rows, columns or points | the same | the one by hand, as a whole |
| another title or subtitle of a diagram, which its slide does not show | the same | the diagram by hand, as a whole |
| something taken off, such as a card | the same about the whole card | it stays away |
| any of these | something else | the one of the report |
| another place, size or color | the same, or other words at the same place and in the same look | the place, the size and the color by hand; a card stays where somebody has moved it only as a whole |
| another place, size or color | something at another place or in another look | as the report has it |
| something drawn, or a copy | does not matter | it stays |

`kept_edits` lists what stays although the report says something else, so whoever wants both to say the same puts it into the report as well. `overwritten` lists what is gone. Each entry has its slide, its element, how it began, and what it is: `text` or `content` (a table, a chart, a picture, a diagram or its title), `added` by hand, `removed` from the slide (and there again, in `overwritten`), `look` (a place, a size or a color, or a diagram that says the same), and `notes`. Each list has the first 50. `SLIDE_EDITS_KEPT` and `SLIDE_EDITS_REPLACED` say the same in a sentence and count all of them, and an undo brings back what is gone. What the new slide says as well is not listed. `SLIDE_EDITS_OVERLAP` names what somebody has drawn or moved and what lies over new content now: look at a preview and move it.

A text counts as a whole: where the report has another line for a card, all lines of that card are those of the report. A text by hand that has no room at its new place gives way as well. A value that somebody has corrected has no link to the cell of a file any more. The look of cells goes without a word where the table is drawn anew, and so does a group that somebody has made of elements of the report. Where somebody has put another design on a slide and that one divides the cards into other texts, only what somebody has drawn stays. Where most of what the report has made on a slide has another place, and not everything has its size any more, or where that is so on most of at least three slides with one layout, this counts as another design or another layout: all of it comes to the places of the report, and `overwritten` does not name them. Where a section had a picture that is nowhere any more, only what somebody has drawn stays there, and `SLIDE_EDITS_UNKNOWN` names the slide and the words by hand that are gone.

In an opened PPTX a slide that is made anew keeps its place in the file, its number, its transition, its comments and the animations of the elements that are still there. What AISlide cannot show and keeps in the file, such as SmartArt or an equation, stays on it and can lie over the new content. The masters and layouts of the file stay as well. If its design is none of the presets, the slides that are made anew have the plain arrangement, and `DESIGN_ARRANGEMENT_PLAIN` says so. `REPORT_SLIDES_HELD` refuses the whole change where the file has something that cannot be kept: an animation on an element that goes or becomes one of another kind, such as a chart that becomes a table, elements of the report that somebody has put into a group in PowerPoint, a link on another slide to one that goes, a chart that was formatted in PowerPoint and gets other data, a chart that becomes a waterfall, a funnel, a histogram, a box plot, a treemap or a sunburst or was one, another number of rows or columns in a table whose cells have a format that AISlide does not know, or sections and custom shows of PowerPoint where slides come, go or move. Give the section back as it was, change the slide in PowerPoint, or send the section without its id, with its former ids in `remove`: that makes a new slide, without the comments of the former one.

Each section, item and metric has an `id`, unique in the whole report: `s<n>` for a section, `i<n>` for an item or a metric, from one counter. The entries of a `part` that draws icon rows, an agenda, open steps, steps on a rail or milestones count as items here and in all that follows. `compile` gives them and answers the report with them, and the document keeps that report. In a new report you may give a name of your own, a small letter and up to 15 small letters, digits and hyphens, such as `costs`; the forms `s<n>`, `i<n>` and `slide-<n>` and the word `to` are refused there. The strings in `body` have none. The slide of a section has the `id` of the section, so it keeps it wherever it stands by now, also in a saved PPTX. The `slide_id` of the editing tools, comments and links is this one.

To change the report, change the outline that you compiled, or get the report back with its ids (`get_document` with `binary:"omit"`, `session.document.report`), and send it whole:

- An entry with an `id` is the one of before, whatever it says and wherever it stands by now. An item can go to another section.
- An entry without `id` gets that of a former one only where nothing else can be meant, and `adopted` lists these ids. An entry of a section is compared with those of the same section and the same list, `items`, `metrics` or the `part`:
  - It says exactly the same, and there are as many of these as before.
  - It has the same title and layout, or the same label, and nothing else there has. This does not hold in a list in which the content of one stands under the title or label of another now, as after putting one more in front of `Phase 1`.
  - In a list without any `id` it stands alone between the same neighbours, and it has the title or label of before, or the time and more than two thirds of the content, for an item all of it, which nothing else there has. An icon, a source and notes do not count, and a time alone is not enough. The only cover is always the same.
- Any other entry without `id` is new and gets the next number.
- What goes is named in `remove`, a list of ids. A section takes its items and metrics along, unless they stand in another section now. In Studio, what you delete in the text of "Report data" is named for you, so an entry without `id` is always new there.

```json
{"deck_id": "...", "expected_revision": 3, "remove": ["i6"],
  "report": {"title": "Synthetic rollout plan", "subtitle": "", "period": "January 2027", "source": "Synthetic example",
    "sections": [{"id": "s1", "title": "Synthetic rollout plan", "layout": "cover"},
      {"id": "s4", "title": "One portal", "layout": "columns", "items": [{"id": "i5", "label": "One form"}, {"label": "One owner"}]}]}}
```

If one rule is broken, nothing changes, and the error names the ids with their titles: `IDS_MISSING` for those that are neither in the report, nor sure, nor in `remove`, `ID_REPEATED` for one that is there twice, `ID_UNKNOWN` for one that the report never had, and `ID_RETIRED` for one that was removed, which only an undo brings back. A presentation that an earlier version made from a report, whose slides do not have the ids of its sections, opens and can be edited, but `update_report` refuses it: compile its report, without the ids, as a new presentation.

Where a slide draws its items as a list, the entries there have the ids of the items, and those of an agenda that takes the titles of the chapters have the ids of the sections. What is said or set on an entry stays with it in other words, at another place and beside other entries; a link to a source file only while its value is still there. `REPORT_ENTRY_IDS_MOVED` names labels that have the id of another entry by now, or in a graph that of another node, edge or group, as after counting all of them anew: what was said about one is on the other then.

Comments and settings go with the section of their slide: to the slide that its id has now, in whatever layout and under whatever title. With a section that is removed they are gone, also when another one says the same.

`SLIDE_REVIEW_MOVED` names the comments on slides that have another title now: see whether they are still about them. It leaves out those where only a number or a date in the title has changed. `SLIDE_REVIEW_REMOVED` names every slide whose comments are gone, and the first three of all else that has no place any more: a description with its words, and a mark with the first words of its item or, if it shows none, with its own.

The elements of a slide are named by what they show, in every design:

| Name | What it is |
| --- | --- |
| `s4-i7.card` | An element that shows an item or a metric. The role is `card`, `head`, `label`, `value`, `detail`, `number`, `icon`, `icon-disc`, `surface`, `separator`, `area`, `rule`, `node` or `text`, by how the design sets the item |
| `s4-w4f0c2a9b.card` | The same for a string of `body` with a card, a step or a column of its own. `w` and eight digits stand for its heading, or for the whole string where it has none or another one has the same |
| `s4-i7.to.i8` | The arrow or the line that leads from one step to the next |
| `s4-primary`, `s4-title`, `s4-message`, `s4-note` | A place that belongs to the slide itself. The table, the chart, the picture or the diagram of a section is always `primary` |
| `s4-primary.i7.text`, `s4-primary.graph-n-client` | What a diagram draws for an item of a list, or for the node `client` of a graph |

So everything that is set on an element goes with its name, whatever it says and wherever it stands by now. Where a design divides an item otherwise, it goes to the text, the ground, the disc or the line of the same item, and the body to where that stands. Where a slide has all items or lines as one text, as beside a tall picture, a link goes to the line with the value of this item, but a description is gone. When the item is gone, or no step follows the other one any more, it is gone as well, and so is what was set on a table in whose place there is a chart now. A string of `body` with another heading is another one. Nothing goes to another item, also if that has the same words. What you have drawn or copied on the slide yourself is not in the report and is gone with it.

A diagram of another kind, such as a matrix or a cycle, has no ids for what it draws. As long as its definition is the same, everything in it stays, also in another design or with a message below it. Where that design draws other grounds or lines, or has more or fewer texts, what is set on these is named as gone. With another definition, even if only one number is corrected, nobody can say what in it is still the same, and all that was set inside is named as gone.

A description and a mark as decoration say something about the content, so they also need this:

- A text of an item keeps them in other words, but the value of a metric does not when it is another one. Any other text, such as the title or a message, has to say the same as before.
- A table, a chart, a picture and a diagram keep them as long as their content is the same, unless the changed report describes that picture in other words. An icon in the color of another design is the same one. A graph is the same with the same nodes, edges and groups, wherever they stand.
- A line, a disc or a box keeps them. A mark as decoration would hide words, so it is gone where a box has got some; only the title, the foot and the numbers keep it whatever they say.

`SLIDE_REVIEW_REMOVED` names what is gone. Marks that the report has made itself are those of the changed report, but one that you have taken away stays away. The header setting stays with its table. A reading order stays with its slide: each element is read in its turn, and a new one beside the rest of its item or behind the whole item that is drawn before it. If the items were read in the order of the report, they still are when that has changed.

A comment in review mode goes by the same names, with [a rule of its own](../api.md#review-mode-experimental): it is on the element with its ID, or else on another one of the same item, on the diagram that the element stood in, or on the slide as a whole.

The deck keeps its design, including colors that were changed since and what was added to the master. Layouts of a preset that you have changed keep the arrangement of the preset: the slides take the title, the footer and the texts of a cover from where the layouts have them now. Where one of these has no place for its text any more, where the report does not fit in the layouts as you have changed them, and with a master that is not from a preset, the slides that are made anew have the plain arrangement, and `DESIGN_ARRANGEMENT_PLAIN` says so and why. `design_preset` with the name of another preset changes to that one with its colors; what was added to the master stays. Naming the design that the deck has already changes nothing.

The slides of a preset are made for a page of 1280 x 720 and come to a page of another size as `resize_canvas` with `scale` brings them there. Their diagrams do not fit their definitions then, `update_part` refuses them, and `PARTS_SCALED` says so: change them in the report.

A report that was made from a file (`data_report`, `compile_data_report` over MCP) keeps the file, and a value stays linked to the cell that it comes from as long as the changed report has it: also when its section, its row or its column stands at another place, and in another design. The links go with their section, those of a metric with its id, and in a long table with their row. A table whose section was removed is looked for in the others: it is the one with more than half of the values of the longer one of the two beside the same names, for one number in common says nothing. Such a table can get many more rows, keep only its best ones, or have another year in one of its columns: there more than half of the rows of the shorter one have to be in both, and more than half of the values that both have beside the same names have to be the same. One or two values in common say nothing there either. A row or a column is known by its name. A long table over several slides is one table when these stand one behind the other and have the same header, titles that differ in nothing but a number, a month or a weekday, and mostly different names in their rows: a row is found on whichever of them it stands by now. A name that stands on several of them, such as "Total", does not tell which row it is, so such a row keeps its links only on what its own slide is by now. The names of the rows of a table may stand in any column, also behind a rank or a region that somebody has put in front of them: they are looked for in the first column of words or dates that tells the rows apart. Where none does so alone, they are the numbers in the first column of the file if these do, such as those of weeks or invoices. Otherwise the first columns that do it together are the name of a row, such as day and shift, quarter and team, or region and month: a link stays with both, whoever has the shift by now. If such a region gets another name, its rows keep their links only where nothing else in the table is new. Where names are new and all values stand as before, as in a translated report, the values stay linked too, so change names and values in two steps. The notes of a slide name the cells as before where a value from them stands, and only once when you give the notes of the slide back with the report; where they have no room for these lines, `SOURCE_NOTE_LEFT_OUT` says so. A value that is another one now is not from the file, so its link is gone, as is that of a value or a section that was taken out. A chart or a table without any value from the file loses the links of its names as well: another subject may have the same names. `SOURCE_BINDINGS_REMOVED` in `issues` says how many there are and names the first cells. A value that you add has no link. The files themselves always stay.

A link that you have put on another text yourself goes with the name of the text as well ([above](#changing-the-report-later)), as long as this still says the value. Where a design divides an item otherwise, the link goes to the line of the item that says it; if several do, the first one stays the first and the second one the second. A link on a value of a metric never goes to its label or its detail. In another section an item or a metric has no link any more, and the labels of the metrics lose theirs when no number of their slide has one. What you have corrected, grouped, ordered or taken off on the slide does not matter, for the changed one has the words of the report again. A copy is not in the report, so its links are gone with it unless the copy is all that is left on the slide. In a diagram without ids the links stay as long as its definition is the same. A value that has a number in front of it now, as the names of long steps have, or stands on two lines loses its link as well, for no text of the slide is this value any more.

The report follows the slides: a removed one takes its section along, and a moved one its place in the order. `update_report` goes on with what is left. A slide that is added is none of the report and stays. A transaction that changes the sections of the report and leaves the slides as they are is refused with `REPORT_SECTIONS_ALONE`, and so is one that takes a section out and leaves its slide, and one after which the slides do not have the ids of the sections in their order any more. Another title that `edit_slides` has given to a slide leaves the report as it is, and stays until the section is another one. References (`set_references`) have marks and pages that the report does not know, so clear them before and set them again afterwards.

A report in a document names its pictures by the hash of their bytes (`aislide-media:sha256:…`) instead of holding them a second time. A picture that is taken from the last slide that shows it goes into the report itself, as long as the document has the room, so that `update_report` accepts the name and brings it back. Where there is no room, the report keeps only the name, and the next `update_report` asks for the picture. Each slide made from the report holds the picture itself, so a report whose names stand for more than the whole document may take (`document_bytes` of its capacity profile) is refused.

A saved PPTX has the report with its ids, and saving says so (`REPORT_IN_FILE`): whoever gets the file can read what the slides were made from, also where they say something else by now. `export_clean_copy` makes a copy without it. An opened PPTX has the report again, without the sections whose slides were deleted elsewhere and in the order of the slides that are left ([details](../api.md#reports-in-the-file)). `update_report` goes on from there.

The diagrams of a report are managed parts: `update_part` changes their data, also after the PPTX is opened again. `compile` returns their definitions in `parts`; give them to `new_document` with the deck.
