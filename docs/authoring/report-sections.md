# A Deck From An Outline

A report is a title and a list of sections. Each section is one slide: its message as the title, a layout, and the content. `compile_report` (MCP), `compile` (core, SDK) and `aislide generate` (command line) make the whole deck from it in one call.

With a design preset every section becomes a slide of that design. The author says what belongs together and what the slide is about. The core decides how large the text is, where the boxes stand and which form the content takes. Nothing is drawn as a picture: charts, tables, shapes, diagrams and texts stay editable.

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

Icons by name (`{"name":"list-checks"}`) and pictures by `asset_id` are for MCP. The core and the SDK take the drawn icon and the bytes of the picture.

## What A Section Takes

| Layout | Content | On the slide |
| --- | --- | --- |
| `cover` | `subtitle` and `period` of the report, the first line of `body` | The title slide of the design |
| `agenda` | 2-7 `items`, a `date` as the time of a chapter. Without items it lists the titles of the `section` slides | The chapters |
| `section` | `body` as one or two lines below the title | A divider in the look of the design, numbered when there are several |
| `columns` | 2-6 `items`, or 1-4 strings in `body` | Cards side by side or in rows |
| `process` | 2-6 `items`, or 2-4 strings of at most 80 characters in `body` | Steps with arrows between them, or a numbered list where the explanations are long |
| `timeline` | 2-8 `items`, each with its `date`. `highlight` names one | Milestones on a line |
| `metrics` | 1-4 `metrics`, each with a `value` and its unit, a `label`, and optionally a `detail` and an icon. One metric needs `body`. With a `chart`, 2-4 metrics stand above it | Large numbers |
| `table` | `rows`, the first of them the header. `highlight` names the column that the slide is about, from 1 on | A table, and `body` as its conclusion |
| `chart` | `chart`, and 1-4 `items` as findings or up to 4 strings in `body`. `highlight` names a category | The chart with what it shows beside or below it. See [the look of new charts](chart-look.md) |
| `image` | `image` with `alt` and optionally a `caption`, and `body` or 1-4 `items` | The picture with its explanation. Its form decides where the words stand |
| `diagram` | `part` (`preset` and `data` of a [part](README.md#choose-a-list-composition)) or `graph` (`nodes`, `edges` and `groups` without coordinates, [arranged along the arrows](../api.md#diagrams-without-coordinates)), and `body` | The diagram, a sentence below it or more text beside it |
| `quote` | Two strings in `body`: the words, and who said them | A quotation |
| `statement` | `body` | One sentence that fills the slide |
| `closing` | 2-4 `items` as next steps with a `date`, and `body` as a line between the title and them. Without items the title and `body` are the closing words: up to two lines below the title, or 3-4 strings as boxes | The title as the last sentence, and the next steps below it |

A string in the `body` of `columns` or `process` may begin with its heading: on a line of its own, or, where every string has one, before a colon (`Access: who may see what`). The slide is then the one that `items` with a `label` and a `detail` make.

`title` has at most 100 characters. An item has a `label` of at most 80 and a `detail` of at most 240 characters; in an agenda 60 and 120, on a timeline 40 and 100. `highlight` counts from 0.

Every section also takes:

- `source`: at most 180 characters at the foot of the slide, for the evidence of this slide. A long one takes a second line there. `Source:` stands before it, or `出典:` on a Japanese slide, unless the line says so itself. Without it the foot shows the title of the report. A cover, a chapter page and closing words without items have no such line: the notes name the source, and `SECTION_FIELD_UNUSED` says so.
- `notes`: what the speaker says. Without it the notes repeat `body`. The source follows in both cases.
- With `items`, a `table` or a `diagram`, `body` is a sentence below the content.

Series take the accents of the design in turn. A theme slot such as `@accent3` in `color` stays. Any other color gives way to the design, and the answer says so (`SERIES_COLOR_REPLACED`); `update_chart` sets it afterwards.

## How A Section Finds Its Form

The core knows several ways to set most sections and takes the first in which every text fits at the type sizes of the design and no text of a diagram is smaller than 14 px. Six items are cards in two rows. Five with explanations become a list, or three above two where one has none; five names alone stand in one row, or three above two where they need more room. A pie or ring stands beside its findings, where it is as large as the page is high, and other charts with many categories stand above theirs. Steps with long explanations stand below one another, then as rows with the explanation beside the name, and at last on a rail with smaller text. Items with a few words and no explanation become large tiles. [How a content slide is set](../api.md#how-a-content-slide-is-set) describes what happens inside the chosen form.

When the ways with icons leave no room for the texts, the slide shows the items without them, and `SECTION_ICONS_LEFT_OUT` names the section. `SECTION_FIELD_UNUSED` names content that the layout does not show, such as metrics in a `columns` section. Every way to compile a report answers with these codes in `issues`, the command line as well.

Text is never made smaller than the design has it, and nothing is left out in silence. A section that fits in no way is refused with its path, such as `report.sections[4].items`, and what to do. Correct that field and send the report again.

## Without A Design

Without a preset the seven layouts `cover`, `metrics`, `table`, `columns`, `statement`, `chart` and `process` are drawn at fixed places, in the look that they had before the design presets, with pale areas where they had boxes with a line. They have no place for `items`, `highlight`, or the details and icons of metrics, and no other layouts; a section with one of these is refused with the advice to set a preset. A date, a footer, numbers or a theme that the deck gets later leave the slides at these places, also when the report changes.

## Changing The Report Later

A document that was made from a report keeps it. `update_report` (`compile_report` with `deck_id` over MCP, `session.updateReport(report)`, "Report data" in Studio) makes the slides anew from the whole changed report. Everything edited on the slides since is replaced, so use it before the fine work, and the usual edits after it. It is one step that can be undone, unless what it replaces takes more than the 4 MiB of an undo history, as several photos that were put on the slides by hand can. The page size, the embedded fonts, the masters for notes and handouts, and a date, a footer or numbers that are switched on for the deck stay. What the new slides leave out or change is named in `issues`, which Studio lists in the same dialog.

Each section, item and metric has an `id`, unique in the whole report: `s<n>` for a section, `i<n>` for an item or a metric, from one counter. The entries of a `part` that draws icon rows, an agenda, open steps, steps on a rail or milestones count as items here and in all that follows. `compile` gives them and answers the report with them, and the document keeps that report. In a new report you may give a name of your own, a small letter and up to 15 small letters, digits and hyphens, such as `costs`; the forms `s<n>`, `i<n>` and `slide-<n>` and the word `to` are refused there, and so is `metric` for a section. The strings in `body` have none. The slide of a section has the `id` of the section, so it keeps it wherever it stands by now, also in a saved PPTX. The `slide_id` of the editing tools, comments and links is this one.

To change the report, get it back (`get_document` with `binary:"omit"`, `session.document.report`), change it, and send it whole with its ids:

- An entry with an `id` is the one of before, whatever it says and wherever it stands by now. An item can go to another section.
- An entry without `id` is new and gets the next number. A copy is new as well.
- What goes is named in `remove`, a list of ids. A section takes its items and metrics along, unless they stand in another section now. In Studio, what you delete in the text of "Report data" is named for you.

```json
{"deck_id": "...", "expected_revision": 3, "remove": ["i6"],
  "report": {"title": "Synthetic rollout plan", "subtitle": "", "period": "January 2027", "source": "Synthetic example",
    "sections": [{"id": "s1", "title": "Synthetic rollout plan", "layout": "cover"},
      {"id": "s4", "title": "One portal", "layout": "columns", "items": [{"id": "i5", "label": "One form"}, {"label": "One owner"}]}]}}
```

If one rule is broken, nothing changes, and the error names the ids with their titles: `IDS_MISSING` for those that are neither in the report nor in `remove`, `ID_REPEATED` for one that is there twice, `ID_UNKNOWN` for one that the report never had, and `ID_RETIRED` for one that was removed, which only an undo brings back. A presentation that an earlier version made from a report, whose slides do not have the ids of its sections, opens and can be edited, but `update_report` refuses it: compile its report, without the ids, as a new presentation.

Where a slide draws its items as a list, the entries there have the ids of the items, and those of an agenda that takes the titles of the chapters have the ids of the sections. What is said or set on an entry stays with it in other words, at another place and beside other entries; a link to a source file only while its value is still there. A step there that comes from a string in `body` is known by its heading: with another heading it is another step, and what is lost with it is named. `REPORT_ENTRY_IDS_MOVED` names labels that have the id of another entry by now, as after counting all of them anew.

Comments and settings go with the section of their slide: to the slide that its id has now, in whatever layout and under whatever title. With a section that is removed they are gone, also when another one says the same.

`SLIDE_REVIEW_MOVED` names the comments on slides that have another title now: see whether they are still about them. It leaves out those where only an amount or a date in the title has changed. A number that is a name is another title, and so is another week or month where a slide of the same kind has kept its own. `SLIDE_REVIEW_REMOVED` names every slide whose comments are gone, and the first three of all else that has no place any more: a description with its words, and a mark with the first words of its card or, if it stands on none, with its own.

The elements of a slide are named by its id and their places on it, such as `s4-column-1`, so an element can have the id of another one when items come, go or change their places. With `successors: true` the answer also tells what each element of a slide is by now, and in review mode a comment on an element goes along that way: with the card, the row or the box that has the same words or the same name, wherever that stands by now and in whatever form; with one in other words if it stands between the same two others; and with the title, the footer or a number of the slide, whatever these say. A box of a graph is known by its words, or else by the name that its author has given it, unless these names only count the boxes. An arrow or a line that leads from one step or box to the next goes with these two, and the comment is gone when they do not follow each other any more; only in a graph can the name of an arrow tell that it leads to another box now. Of several arrows between the same two boxes it is the one with the same words, or else the one with the same name, or else the one at the same place in their order. A line of text that several cards can share, such as a date, does not tell which card it is. An element has no successor where nothing tells what it has become, and neither has one that was drawn by hand. The comment then stays in the list of the review and says that its element is gone.

In any other diagram the names lead, those of its entries, rows, columns and lanes, also if such a name is a year or a single letter:

- Whatever stands beside a name or around it goes with it, such as its bar, its disc, its value, its owner or the band of its lane, also where the same words or numbers stand there several times. An owner or a state that several entries share does not lead to another entry.
- A name that a row and a column have, or both sides of a flow, stands for the one or for the other. Entries of one list with the same name are told apart by what stands beside them and by the entry in front of them, or else by their order. Where that does not tell which one it is, what stands beside them has no successor.
- A number in the same text as a name goes with the name, and so does the one of an entry on a map, in a picture, on a circle or in a field between two axes, wherever it stands there. Any other that stands alone belongs to its place: a comment on "01" stays on the first one, whichever entry that is by now.
- What stands in a cell of a table goes with the names of its row and its column, whatever it shows. So a comment on "yes" or on its mark is still about the same two if the cell says "no" by now. Only a longer text in a cell is known by its words.
- An arrow without words between two entries goes along as long as these two follow each other. The lines of a tree go with the entry that they lead to.
- A name with letters is found in another form as well, also where that has a number in front of it or its value above it. If the name of an entry and its explanation become one text there, only the comment on the name goes along.

An entry that you have added with `update_part`, or given another name there, is found again if the changed report has it, too.

A description or a mark as decoration that you have set goes along if the changed report has the same thing again:

- With a table, a chart, a picture or a diagram as long as its content is the same, unless the changed report describes that picture in other words. A chart of another kind is not the same, because its description may name the kind. The only diagram of a slide is the same as long as its definition is, even if it leaves out some words because a message takes a part of its room.
- With a text, or with an icon that its slide has more than once, as long as the report has the whole card as before and you have not changed the words of that text on the slide. An icon in the color of another design is the same one. The line above a text of a slide without a design is a part of its card.
- With an arrow or a line that leads from one step or box to the next as long as both have the same names and follow each other. A line that only divides the cards of a slide belongs to its place.

All others are gone, and `SLIDE_REVIEW_REMOVED` names them. A mark as decoration stays in some more cases: the title, the footer and the numbers of the pages keep it whatever they say (a closing slide has a message in place of a title), and so does a line or a box as long as it has no words, also in a diagram with other values. Marks that the report has made itself are those of the changed report, but one that you have taken away stays away. The header setting stays with its table, and a reading order with a slide that has the same elements. If the cards were read in the order of the report, they still are when that has changed. Otherwise, also if you have moved only one of them, each card is read where it was read before, wherever it stands by now, and with the number that it has there. A new card takes the turn of the one that it replaces.

The deck keeps its design, including colors that were changed since and what was added to the master. Layouts of a preset that you have changed keep the arrangement of the preset: the slides take the title, the footer and the texts of a cover from where the layouts have them now. Where one of these has no place for its text any more, where the report does not fit in the layouts as you have changed them, with a master that is not from a preset, and where a report without a design gets a section that needs one after the deck has got a date or a theme, the slides have the plain arrangement, and `DESIGN_ARRANGEMENT_PLAIN` says so and why. `design_preset` with the name of another preset changes to that one with its colors; what was added to the master stays. Naming the design that the deck has already changes nothing.

The slides of a preset are made for a page of 1280 x 720 and come to a page of another size as `resize_canvas` with `scale` brings them there. Their diagrams do not fit their definitions then, `update_part` refuses them, and `PARTS_SCALED` says so: change them in the report.

A report that was made from a file (`data_report`, `compile_data_report` over MCP) keeps the file, and a value stays linked to the cell that it comes from as long as the changed report has it: also when its section, its row or its column stands at another place, and in another design. The links go with their section, those of a metric with its id, and in a long table with their row. A table whose section was removed is looked for in the others: it is the one with more than half of the values of the longer one of the two beside the same names, for one number in common says nothing. Such a table can get many more rows, keep only its best ones, or have another year in one of its columns: there more than half of the rows of the shorter one have to be in both, and more than half of the values that both have beside the same names have to be the same. One or two values in common say nothing there either. A row or a column is known by its name. A long table over several slides is one table when these stand one behind the other and have the same header, titles that differ in nothing but a number, a month or a weekday, and mostly different names in their rows: a row is found on whichever of them it stands by now. A name that stands on several of them, such as "Total", does not tell which row it is, so such a row keeps its links only on what its own slide is by now. The names of the rows of a table may stand in any column, also behind a rank or a region that somebody has put in front of them: they are looked for in the first column of words or dates that tells the rows apart. Where none does so alone, they are the numbers in the first column of the file if these do, such as those of weeks or invoices. Otherwise the first columns that do it together are the name of a row, such as day and shift, quarter and team, or region and month: a link stays with both, whoever has the shift by now. If such a region gets another name, its rows keep their links only where nothing else in the table is new. Where names are new and all values stand as before, as in a translated report, the values stay linked too, so change names and values in two steps. The notes of a slide name the cells as before where a value from them stands, and only once when you give the notes of the slide back with the report; where they have no room for these lines, `SOURCE_NOTE_LEFT_OUT` says so. A value that is another one now is not from the file, so its link is gone, as is that of a value or a section that was taken out. A chart or a table without any value from the file loses the links of its names as well: another subject may have the same names. `SOURCE_BINDINGS_REMOVED` in `issues` says how many there are and names the first cells. A value that you add has no link. The files themselves always stay.

A link that you have put on another text yourself goes along too. That of a metric goes with its id, to wherever this stands in its section, in any design; in another section the metric has no link any more. The number loses it when it is another one now, and the labels when no number of their slide has one any more. Any other text keeps its links as long as the report has its whole card as before, wherever that stands on its slide: a number belongs to the name on its card, an author to the quote, and a text in a diagram to the whole diagram. That one is another diagram as soon as a word, an arrow, a bar or an icon of it belongs to something else, also where all words stay in their order; its colors do not matter. Neither does where a design ends a line, nor what you have corrected, grouped, ordered, copied or taken off on the slide, for the changed one has the words of the report again, also when the slides have got another design since. A copy is not in the report, so its links are gone with it unless the copy is all that is left on the slide. Only a diagram that you have changed with `update_part` is another one than that of the report, unless this gets the same change. Five columns with icons, or with one that has no explanation, stand in a list that is a diagram, so all of them lose their links when one of them changes, and so do cards that become such a list or were one. A value that has a number in front of it now, as the names of long steps have, or stands on two lines loses its link as well, for no text of the slide is this value any more.

The report follows the slides: a removed one takes its section along, and a moved one its place in the order. `update_report` goes on with what is left. A slide that is added is none of the report, and `update_report` refuses then, because it replaces all slides. A transaction that changes the sections of the report and leaves the slides as they are is refused with `REPORT_SECTIONS_ALONE`, and so is one after which the slides do not have the ids of the sections in their order any more. Another title that `edit_slides` has given to a slide leaves the report as it is, which replaces it like every other edit. References (`set_references`) have marks and pages that the report does not know, so clear them before and set them again afterwards.

A report in a document names its pictures by the hash of their bytes (`aislide-media:sha256:…`) instead of holding them a second time. A picture that is taken from the last slide that shows it goes into the report itself, as long as the document has the room, so that `update_report` accepts the name and brings it back. Where there is no room, the report keeps only the name, and the next `update_report` asks for the picture. Each slide made from the report holds the picture itself, so a report whose names stand for more than the whole document may take (`document_bytes` of its capacity profile) is refused.

A saved PPTX has the report with its ids, and saving says so (`REPORT_IN_FILE`): whoever gets the file can read what the slides were made from, also where they say something else by now. `export_clean_copy` makes a copy without it. An opened PPTX has the report again, without the sections whose slides were deleted elsewhere and in the order of the slides that are left ([details](../api.md#reports-in-the-file)). `update_report` does not make the slides of an opened file anew (`REPORT_IN_OPENED_FILE`): change them with the usual edits, or compile the report, without its ids and with its pictures themselves, as a new presentation. To go on with `update_report` later, save a project file.

The diagrams of a report are managed parts: `update_part` changes their data, also after the PPTX is opened again. `compile` returns their definitions in `parts`; give them to `new_document` with the deck.
