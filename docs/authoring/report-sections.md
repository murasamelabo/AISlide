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

- `source`: one line of at most 180 characters at the foot of the slide, for the evidence of this slide. `Source:` stands before it, or `出典:` on a Japanese slide, unless the line says so itself. Without it the foot shows the title of the report. A cover, a chapter page and closing words without items have no such line: the notes name the source, and `SECTION_FIELD_UNUSED` says so.
- `notes`: what the speaker says. Without it the notes repeat `body`. The source follows in both cases.
- With `items`, a `table` or a `diagram`, `body` is a sentence below the content.

Series take the accents of the design in turn. A theme slot such as `@accent3` in `color` stays. Any other color gives way to the design, and the answer says so (`SERIES_COLOR_REPLACED`); `update_chart` sets it afterwards.

## How A Section Finds Its Form

The core knows several ways to set most sections and takes the first in which every text fits at the type sizes of the design and no text of a diagram is smaller than 14 px. Six items are cards in two rows. Five with explanations become a list, or three above two where one has none; five names alone stand in one row, or three above two where they need more room. A pie or ring stands beside its findings, where it is as large as the page is high, and other charts with many categories stand above theirs. Steps with long explanations stand below one another, then as rows with the explanation beside the name, and at last on a rail with smaller text. Items with a few words and no explanation become large tiles. [How a content slide is set](../api.md#how-a-content-slide-is-set) describes what happens inside the chosen form.

When the ways with icons leave no room for the texts, the slide shows the items without them, and `SECTION_ICONS_LEFT_OUT` names the section. `SECTION_FIELD_UNUSED` names content that the layout does not show, such as metrics in a `columns` section. Every way to compile a report answers with these codes in `issues`, the command line as well.

Text is never made smaller than the design has it, and nothing is left out in silence. A section that fits in no way is refused with its path, such as `report.sections[4].items`, and what to do. Correct that field and send the report again.

## Without A Design

Without a preset the seven layouts `cover`, `metrics`, `table`, `columns`, `statement`, `chart` and `process` are drawn at fixed places, in the look that they had before the design presets, with pale areas where they had boxes with a line. They have no place for `items`, `highlight`, or the details and icons of metrics, and no other layouts; a section with one of these is refused with the advice to set a preset.

## Changing The Report Later

A document that was made from a report keeps it. `update_report` (`compile_report` with `deck_id` over MCP, `session.updateReport(report)`, "Report data" in Studio) makes the slides anew from the whole changed report. Everything edited on the slides since is replaced, so use it before the fine work, and the usual edits after it. It is one step that can be undone, unless what it replaces takes more than the 4 MiB of an undo history, as several photos that were put on the slides by hand can. The page size, the embedded fonts and the masters for notes and handouts stay. What the new slides leave out or change is named in `issues`, which Studio lists in the same dialog.

Comments go with the subject of their slide: to the one that has its title or its content by now, or at least half of both, wherever it stands and in whatever layout. In a report with as many sections as before they also go to the slide of the same layout at the same place when it is about the same: when it still says most of what it said about each thing (the number of a month in a series, the cell of a row and a column, the detail of a step), or has at least half of its words, all its numbers (three or more, without dates and without numbers in a row such as 1, 2, 3) or its picture. When the whole report is in other letters than before, as in Japanese in place of English but not in French, they stay at the place of each slide whose letters have changed. A cover stays the cover. A slide that only looks alike gets none of them, and neither does another chart or table of the same regions, months or products. A description or a mark as decoration that you have set stays with a table, a chart, a picture or a diagram whose content is the same, unless the changed report describes that picture in other words, and with a text, or with an icon that its slide has more than once, as long as the report has the whole card as before and you have not changed the words of that text on the slide. The title, the footer and the numbers of the pages keep a mark as decoration whatever they say (a closing slide has a message in place of a title), and so does a line or a box as long as it has no words, also in a diagram with other values. The header setting stays with its table, and a reading order with a slide that has the same elements. `SLIDE_REVIEW_REMOVED` names what has no place any more.

The deck keeps its design, including colors that were changed since and what was added to the master. Layouts of a preset that you have changed keep the arrangement of the preset: the slides take the title, the footer and the texts of a cover from where the layouts have them now. Where one of these has no place for its text any more, where the report does not fit in the layouts as you have changed them, and with a master that is not from a preset, the slides have the plain arrangement, and `DESIGN_ARRANGEMENT_PLAIN` says so and why. `design_preset` with the name of another preset changes to that one with its colors; what was added to the master stays. Naming the design that the deck has already changes nothing.

The slides of a preset are made for a page of 1280 x 720 and come to a page of another size as `resize_canvas` with `scale` brings them there. Their diagrams do not fit their definitions then, `update_part` refuses them, and `PARTS_SCALED` says so: change them in the report.

A report that was made from a file (`data_report`, `compile_data_report` over MCP) keeps the file, and a value stays linked to the cell that it comes from as long as the changed report has it: also when its section, its row or its column stands at another place, and in another design. A row or a column is known by its name. The names of the rows of a table may stand in any column, also behind a rank that somebody has put in front of them. Where names are new and all values stand as before, as in a translated report, the values stay linked too, so change names and values in two steps. The notes of the slide name the cells as before. A value that is another one now is not from the file, so its link is gone, as is that of a value or a section that was taken out. A chart or a table without any value from the file loses the links of its names as well: another subject may have the same names. `SOURCE_BINDINGS_REMOVED` in `issues` says how many there are and names the first cells. A value that you add has no link. The files themselves always stay.

A link that you have put on another text yourself goes along too. That of a metric goes with its label, to wherever this stands in any design; the number loses it when it is another one now, and the labels when no number of their slide has one any more. Any other text keeps its links as long as the report has its whole card as before, wherever that stands on its slide: a number belongs to the name on its card, an author to the quote, and a text in a diagram to the whole diagram. That one is another diagram as soon as a word, an arrow, a bar or an icon of it belongs to something else, also where all words stay in their order; its colors do not matter. Neither does where a design ends a line, nor what you have corrected, grouped, ordered, copied or taken off on the slide, for the changed one has the words of the report again, also when the slides have got another design since. A copy is not in the report, so its links are gone with it unless the copy is all that is left on the slide. Only a diagram that you have changed with `update_part` is another one than that of the report, unless this gets the same change. Five columns with icons, or with one that has no explanation, stand in a list that is a diagram, so all of them lose their links when one of them changes, and so do cards that become such a list or were one. A value that has a number in front of it now, as the names of long steps have, or stands on two lines loses its link as well, for no text of the slide is this value any more.

Slides that are added, moved or removed end the link to the report, as do sections that a transaction adds to the report or takes out of it alone. `update_report` refuses then, because it replaces all slides. This also holds for a project file of an earlier version, which may still have its report. References (`set_references`) name slides, so clear them before and set them again afterwards.

A report in a document names its pictures by the hash of their bytes (`aislide-media:sha256:…`) instead of holding them a second time. A picture that is taken from the last slide that shows it goes into the report itself, as long as the document has the room, so that `update_report` accepts the name and brings it back. Where there is no room, the report keeps only the name, and the next `update_report` asks for the picture. Each slide made from the report holds the picture itself, so a report whose names stand for more than the whole document may take (`document_bytes` of its capacity profile) is refused. A saved PPTX does not hold the report; a project file does.

The diagrams of a report are managed parts: `update_part` changes their data, also after the PPTX is opened again. `compile` returns their definitions in `parts`; give them to `new_document` with the deck.
