# The Look Of New Charts

Every chart that AISlide creates has a designed look: one text size and theme colors for all its labels, quiet axes, and no legend for a single series. The look is ordinary, editable chart formatting. It is stored in `options.style`, so it can be read and changed like any other chart option.

A chart without `options.style` is unchanged. Its XML, preview and static export are the same as before the look existed. This covers charts in documents made by earlier versions and charts imported from PowerPoint.

## Who Sets The Style

| Route | Style | Labels in place of the value axis |
|---|---|---|
| `compose_slide`, chart parts, guided charts, `compile_report`, `compile_data_report` | Filled for every chart | Yes, see [Direct Labels](#direct-labels) |
| `add_elements` and other typed operations, core `create_object` | Filled for a new chart that has none | No |
| `update_chart` | Kept. A chart without a style gets one only when the call sends `options.style`; `{}` is enough | Follow the new kind and data |
| Imported presentations, raw transactions (`apply_transaction`, SDK `replaceDeck`) | Never added | No |

`apply_operations` answers `add_elements` and `update_chart` with `charts:[{slide_id,id,colors,style?}]`, so a caller sees the values that were filled in.

## Fields

All fields of `options.style` are optional on input.

| Field | Meaning |
|---|---|
| `text_size` | Size of all text in the chart in pixels, 8 to 40. Left out, it is the deck's caption size (`type_scale` of `get_design`). It is smaller only in a small frame, at most 1/14 of the height and 1/28 of the width, and never below 11. On a composed slide and in a report a chart in a small frame keeps the caption size as well, as long as the names of its categories and its values have room beside one another. In a guided deck it is never below the text floor of the reading context |
| `text_color` | Axis and legend text. Default `@dk2`. On a dark page or card the core picks the first of `@dk1`, `@lt2` and `@lt1` that reads well. It picks again when the page, the card, the layout or the theme changes, when the chart moves onto a card or off it, and for a copy on another page. A color that is not the core's own pick stays. Data labels use the matching ink, `@dk1` or `@lt1` |
| `gridlines` | Lines behind the values. By default they are drawn when the value axis shows its labels |
| `series_title` | Writes the name of the only series at the top left, so that a chart without a legend says what it measures. Put the unit into the series name, such as `Sales (JPY million)`. `false` leaves it out |
| `highlight` | Zero-based categories that carry the message. They keep their color and the others step back to a tint. Needs one series of columns, bars, a line, a pie or a doughnut, 3D forms included, and is refused for other charts. `update_chart` clears it with `[]`. An edit that does not mention it never fails because of it: a second series, another kind or fewer categories take away what no longer fits, and `CHART_HIGHLIGHT_DROPPED` in the warnings of the answer names it |
| `label_colors` | Filled by the core: the ink of labels on slices and stacked parts, light or dark, whichever reads better. Do not send it |
| `fall_color` | Waterfall only: the color of the steps that go down. Left out, it is the theme accent that stands apart from the first one most clearly. A theme whose accents have one hue gives another of its shades, and one with a single color a blue or a red that is not part of it. No choice is as light or as dark as the page. The core picks again when the theme or the page changes. A color that is not the core's own pick stays. A chart without such steps has none, and neither has a waterfall whose series has a color of its own |

```json
{"op":"update_chart","slide_id":"slide-3","id":"chart-1","options":{"style":{"highlight":[2]}}}
```

## Series Colors

`color` of a series is optional. Without it, a series takes the first of `@accent1` to `@accent6` that does not look like the color of another series of the chart. On `update_chart` it keeps the color of the series that stood at its place. Leave colors out unless a color has a meaning. Theme accents follow a later change of theme.

## Direct Labels

Where AISlide makes the chart and the author gives neither `data_labels` nor settings for the value axis:

- One series of up to eight columns or bars shows its values on the marks and hides the value axis. Columns that stand closer than their numbers are wide keep the axis, for example eight months with seven digits each in half of a slide.
- A pie or doughnut with up to eight parts shows percentages.
- A 100 % stack shows percentages when the values of every category add up to 100 or to 1 and its bars are wide enough for the numbers. Otherwise it keeps its axis.

These settings are stored in `data_labels` and `primary_axis.label_position`, and an author can change them. After a change of kind or data with `update_chart` the look chooses again, but only what it had chosen itself. A labelled column chart can therefore become a pie, and a stack loses its percentage labels when its values are no longer shares. Columns that become more than eight, or whose numbers no longer have room beside one another, get their axis back, and the names of a pie go below it when they no longer all have room beside it. Settings that differ from the look's own choice stay as they are where the new kind can have them. `CHART_SETTINGS_LEFT_OUT` in the warnings of the answer names the others.

An edit that takes the values from the marks of a chart with a hidden value axis brings the axis back, because nothing else would say how large the marks are. This holds for `update_chart`, the format painter and raw transactions. For a chart with neither, send both settings in one `update_chart`: `data_labels:{show_value:false}` and `primary_axis:{label_position:"hidden"}`. In Studio or with a raw transaction, hide the axis in a second step.

## What The Look Does

- **Legend:** none for one series. Several series have it at the top. A pie or doughnut has it at the right, or at the bottom where the frame is narrow or too low for all the names, and none when its labels already name the parts. `options.legend` overrides this.
- **Axes:** no line for the value axis, a thin line for the category axis, thin gridlines, no tick marks. Category names stay at the edge of the plot when values lie below zero.
- **Bars:** the gap depends on the number of bars. Stacked parts have a thin gap in the page color.
- **Horizontal bars:** a new chart sets `category_axis.reverse`, so the first category stands at the top. For the other order, say `category_axis:{reverse:false}`, also in `update_chart` with `replace_options:true`. Horizontal bars in a document always say which order they have, so a chart that was read and is added again keeps it. The setting goes when bars become another kind and comes when another kind becomes bars, unless somebody has set it differently.
- **Lines and areas:** round markers up to 12 points, with a highlight only on the named ones. Beside other series, a line that stays at one level is drawn without markers, like a target or a limit. Areas have a light fill under a full line.
- **Numbers:** thousands separators and one common number of decimals, as many as the smallest value needs to show at least one digit. From ten million on, numbers have a unit: `M`, `B` and `T`, or `百万` and `兆` with Japanese or Chinese names. A number format can only drop three digits at a time, so there is no `億`. Where the smallest value would need more than two decimals in the unit of the largest, all of them take a smaller unit or none. Zero goes without a unit. Numbers that would need more than six decimals, or more digits than Office keeps, are written as powers of ten. The numbers of an axis follow the same rules and all differ from each other. The workbook keeps the exact values. `number_format` overrides this.
- **Small parts:** below 6 % of the whole, a pie label stands beside its slice. A doughnut or stacked part goes without a label. Percentages have the decimals that the smallest labelled slice needs. An empty slice has no label, and neither has one below 0.01 % that would show only its percentage. Beside a value, a percentage is always a whole number, because a label has only one number format.

## Waterfall, Funnel, Histogram, Box Plot, Treemap And Sunburst

These kinds (`chartEx` in the file) take `text_size`, `text_color` and `gridlines`, a waterfall also `fall_color`. `highlight` and `series_title` are refused, and a change to one of these kinds drops them.

- **Waterfall:** totals have the ink of the page, rises the first accent and falls the accent that stands apart from it most clearly, as in the waterfall parts. An opening value counts as a rise unless `waterfall_totals` names it too, for example `[0, 3]`. Every step has its own fill in the file, and an edit of the values or the totals gives the steps their colors again. There is no legend, because the direction and the number of a step say what it is. For a legend that `options.legend` asks for, Office may use the first three accents. A color given to the series is the color of all steps. Up to 12 bars show their values and need no value axis. `gridlines:true` brings the axis back.
- **Funnel:** the names of the steps stand at the left and the values on the bars. When a bar is narrower than its number, all bars are lighter, so that the numbers read on the bars and on the page.
- **Histogram and box plot:** a value axis with thin gridlines. Boxes have a light fill under a full outline.
- **Treemap and sunburst:** the names stand on the parts, in a treemap with the values. Without a color of its own, the series lets Office give each branch an accent. A treemap whose `parent_labels` is left out has a banner over each branch.
- **Unit:** a waterfall, a treemap and a sunburst do not show the name of the series. Put the unit into the title of the slide.

The file holds only elements that Office writes for such charts itself. PowerPoint has not opened this form yet; see [the qualification notes](chart-ex.md).

## Preview

The preview, the static export and Studio draw a styled chart with one renderer in the core. It follows the geometry that the file sets: fonts, legend place, gaps, hole size and Office-like axis steps. It measures labels, wraps category names before it leaves any out, and never draws one text over another. A label that does not fit is reported as `CHART_LABEL_LAYOUT`. PowerPoint may still draw such a label, and may then overlap it. `CHART_PREVIEW` says that the picture is not PowerPoint's own. A 3D chart is drawn flat and reported as `CHART_3D_PROJECTED`.

Preflight reports the text of a styled chart as `SMALL_TEXT` when it is below `options.min_font_size`, like any other text.

## Limits

- After a reopen, an option that equals the look's own choice reads back as not given. The banners of a treemap are the exception: they read back as `parent_labels:"banner"`.
- When PowerPoint has rewritten the chart part, the chart keeps its file and its label colors. A change of its data or options is refused, as for any custom chart.
- A chart that was changed in PowerPoint opens as a chart even if its look no longer fits it. A text size beyond 8 to 40 pixels reads as the nearest size in that range. A highlight on a category that is gone, or in a chart of another kind, is left out, and a warning says so. A legend, a title or gridlines that were taken away stay away. The file itself does not change.
- A `chartEx` chart has no mark of its look in the file. It is recognised by the text format of the whole chart: a size, and a font for each kind of script, whichever font that is. If another program has removed this format, the chart stays in the file as an object that AISlide does not read, like any `chartEx` chart with labels that AISlide did not write.
- When somebody has given single bars or parts of a `chartEx` chart other colors, the preview does not show them, and a warning on opening says so. The file keeps them, and a change of the data or options of such a chart is refused. One new color for all falling steps of a waterfall is read as `fall_color`.
- The format painter copies the look without `highlight`. Resizing a selection, and `resize_canvas` with `scale`, scale the text size with it and keep it between 8 and 40 pixels; `set_frame` does not.
- A chart of another application is drawn in its own colors with the layout of AISlide. The preview leaves out its title, the labels of single series and points, the colors of single points and the turn of a pie or doughnut. A warning on opening names what is missing in a chart, and the PPTX keeps it.
- The design was checked with the core's own renderer and the Open XML schema validator, not in PowerPoint.
