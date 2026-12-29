---
name: aislide-authoring
description: 'AISlide MCP / SDK で編集可能な PowerPoint / PPTX を作成・編集・検証・書き出しするときに使う。画像、ノート、アクセシビリティ、型付きバッチ、検証・busy・revision エラーの回復を担当する。既存台帳を優先し、台帳のない新規構成だけを slide-planning に任せる。'
---

# AISlide Authoring

## Scope

Use AISlide core via MCP/SDK only. Reuse supplied ledgers without replanning.
For new structure without a ledger, use `slide-planning` once; ask if absent.
Plan with the user: [proposal mode](references/proposal-mode.md).
Wording: [Japanese](../japanese-editing/SKILL.md), [English](../english-editing/SKILL.md).
Bounded edits skip planning. Honor scope/language; separate facts from assumptions.
Skills do not connect MCP. Label synthetic data.

## Short Workflow

1. Confirm audience, purpose, pages, evidence, images and notes.
	Never invent data or redraw source images.
2. IDs: `list_decks` / `get_deck_summary`. Expose any `loaded:false` tool in
	`discover_tools` via `get_tool_schema({name})` right before use (compact mode
	retains 4); schemas name what they leave out: `only:["table"]` shows it.
3. New deck: first choose photos that fit (`preset_photos`), own ones or none, then
	`compile_report` with a `design_preset`; edit after. Else guided
	authoring or `create_presentation`; set
	`setup:{design_preset,font_family,theme?}` before content. Check glyph coverage;
	names do not install/embed fonts.
4. Reuse deck regions/styles. On empty slides, operation `compose_slide` takes 1-3 blocks
	(cards, callout, text, steps, comparison, part, graph; card padding 24px).
	Native/nonempty slides reject; edit those explicitly. Resolve one
	`layout_patterns` per slide unless opted out (`set_layout_patterns`); follow
	`fallback` on `fits:false`. Dense pages only: `component_styles` /
	`component_profile:"technical_briefing"`.
5. Icon-led briefings: `references/technical-panels.md`. Icons by name
	(`{"name":"shield-check"}`): one per concept deck-wide, none for numbers/dates.
	Prefer managed parts/graphs and native charts/tables to hand-drawn ones.
	Composition graphs need no coordinates: core arranges nodes, edges and
	`groups` along the arrows (1-48 nodes, 64 edges); `columns` gives a grid.
6. Register approved local images with `register_asset` / `register_assets` (1-32).
	Use `asset_id` and dimensions; never output base64. `prepare_assets` batches
	edits, keeping originals. Use `fit:"contain"` or `fit:"cover"`; without
	`fit`, legacy stretch. Retain attribution.
7. Batch 1-128 `apply_operations` (`update_chart` / `remove_elements` adjust in
	place); after targets exist include `update_notes`, `set_table_headers`,
	`set_accessibility` (operations). One Undo; atomic rejection. Use planned revision/hash;
	never force a stale plan. `remove_elements` also removes group children and
	attached connectors; check `removedElements[].cascaded`.
8. `set_text_padding` leaves positive space; `null` resets defaults. `set_rich_text`
	takes paragraphs; empty input clears. Use dynamic-field ops.
9. Serialize core-backed AISlide calls per deck, reads too; other calls may
	overlap. Await each batch; no retries or parallel edits per handle.
10. Review all required pages in groups of <=8; recheck affected pages. For
	 customer/PDF delivery use `set_references` (`title:"参考資料"` in Japanese; see
	 [distribution references](references/distribution-references.md)) and check
	 `publication.excluded`. Inspect `page_scope`, `canvas_scale`; read font px
	 from `get_deck_summary`, not previews. Act on the preview's `preflight`;
	 weigh `design_advice`.
	 Never redraw fixed-font parts (`SMALL_TEXT`) or chart previews (`CHART_PREVIEW`)
	 as shapes. Verify images, notes, headers, alt text and glyphs.
	 Structure is not Office visual parity.
11. Interactive exports: [mandatory playback checks](../../../docs/authoring/powerpoint-interactive.md#mandatory-creation-and-delivery-checklist).
	 Test exported HTML after clicks; rebuild/re-export fixes. Export to a new
	 approved filename; verify path, hash, `producer.git_commit`, page count and
	 scope. Report native chart/table/part counts, hand-drawn data slides with
	 reasons, unmet requirements, substitutions and unverified items. Never overwrite,
	 publish, deploy or install without authorization.

## Limits And Recovery

- Asset roots use startup `--asset-dir`; never widen permissions
  or fetch external relationships. Registry: 32 handles / 64MiB raw. PNG/JPEG:
  1MiB; SVG: 256KiB; archives: 16MiB; fonts: 12MiB; evidence: 2MiB. `usage` is
	registry-only; `raster_cost` is not document capacity approval. Closing handles
	retains document images. Registration/preparation is atomic.
- Report: 2-6 `items` or 1-4 `body` strings of 240 (process: 80 Unicode scalars).
  Notes: 8000. Fix field paths; never drop agreed content.
- Fix validation/capacity inputs without bypassing guards or flattening managed
  objects. On busy, stop parallel calls and await the existing operation.
  After timeout/cancellation inspect summaries/manifests. Save before reconnecting:
  handles are process-local.
- `_meta.aislide_timing` is not model latency or pure CPU time; do not claim speedups.

## Select And Review The Expression

Follow [visual defaults](references/visual-selection.md), also for cover/chapter photos.
Explicit user exclusions override this default.
Record question, relation, primary visual, selected/rejected reasons, emphasis and
style roles. `recommend_recipes` accepts goal/dimensions/position need; inspect
rejected/no-fit, then preview. Check relations, source readability, anchors and
role consistency, not just overflow. Never infer facts or edit managed children.

## Further Detail

Source docs: `<repo>/docs/api.md`, `<repo>/docs/authoring/README.md`.
User installs lack them.