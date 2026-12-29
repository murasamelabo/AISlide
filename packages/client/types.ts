export type Bounds = { id: string; x: number; y: number; width: number; height: number }
export type StaticExportFormat = 'png' | 'jpeg' | 'pdf'
export type StaticExportOptions = { format?: StaticExportFormat; page_indices?: number[] | null; scale?: number; transparent?: boolean; jpeg_quality?: number; jpeg_matte?: [number, number, number]; max_output_bytes?: number; deny_warnings?: boolean }
export type PreviewOptions = { page_indices?: number[] | null; max_dimension?: number; layout?: 'pages' | 'contact_sheet'; max_output_bytes?: number; format?: 'png' | 'jpeg'; overflow?: 'shrink' | 'error'; preflight?: boolean }
export type PreviewImage = { base64: string; mime_type: 'image/png' | 'image/jpeg'; width: number; height: number; byte_length: number; sha256: string; canvas_scale?: number; downscaled_from_canvas?: boolean; tile_width?: number; tile_height?: number; tile_scale?: number }
export type PresentationPreview = { revision: number; hash: string; canvas_width: number; canvas_height: number; canvas_scale: number; downscaled_from_canvas: boolean; requested_max_dimension: number; actual_max_dimension: number; quality_reduced: boolean; pages: { page_index: number; slide_id: string; image_index: number; x: number; y: number; width: number; height: number }[]; images: PreviewImage[]; preflight?: PreflightReport | { unavailable: string }; warnings: StaticExport['warnings']; office_visual_parity: false }
export type PreflightOptions = { page_indices?: number[] | null; min_font_size?: number; include_inherited?: boolean; include_preview_notices?: boolean }
export type ReferenceEntry = { id: string; name: string; url: string; slide_ids: string[]; publish?: boolean }
export type ReferencePublication = { supplied: number; published: number; excluded: number }
export type ReferenceOptions = { entries: ReferenceEntry[]; placement?: 'auto' | 'footnotes' | 'appendix' | 'appendix_only'; title?: string; font_size?: number; detach_managed?: boolean }
export type ReferenceState = { options: Required<ReferenceOptions>; elements: { slide_id: string; id: string; sha256: string }[]; slides: string[]; page_sha256: Record<string, string> }
export type PreflightFinding = { code: string; severity: 'info' | 'warning' | 'error'; evidence: 'renderer' | 'geometry' | 'heuristic' | 'document'; page_index: number; slide_id: string; affected_page_indices: number[]; affected_slide_ids: string[]; element_ids: string[]; part_ids?: string[]; scopes: string[]; bounds: { x: number; y: number; width: number; height: number }; message: string; suggestions: string[] }
/** A deck's mix of managed part presets, as `preflight_presentation` (`deck_composition`) and the guided review (`expression`) report it. Information for a review, never a target or a quota; slides without a managed part are counted in `without_parts`. */
export type DeckComposition = { slides: number; parts: { preset: string; slides: number; instances: number }[]; other_presets?: number; longest_runs: { preset: string; slides: number; first_slide_id: string; last_slide_id: string }[]; relationship_diagrams: number; relationship_presets: string[]; without_parts: number; stale_parts?: number; note: string }
/** What might make a deck better to look at and to follow, as `preflight_presentation` lists it beside its findings. It has no severity: nothing is refused for it, and a good deck may leave any of it. `page_indices` and `slide_ids` are empty for a piece about the deck as a whole. */
export type DesignAdvice = { code: string; page_indices: number[]; slide_ids: string[]; element_ids: string[]; message: string; suggestions: string[] }
export type PreflightReport = { revision: number; hash: string; page_indices: number[]; findings: PreflightFinding[]; findings_left_out?: number; checks: string[]; limitations: string[]; deck_composition?: DeckComposition; design_advice?: DesignAdvice[]; office_visual_parity: false; semantic_truth_verified: false }
export type RevisionEdit = { op: 'translate'; ids: string[]; dx: number; dy: number } | { op: 'align'; ids: string[]; alignment: 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom'; relative_to: 'selection' | 'page' } | { op: 'set_text_frame'; id: string; x: number; y: number; width: number; height: number } | { op: 'replace_text'; id: string; text: string } | { op: 'update_part'; id: string; spec: PartSpec } | { op: 'update_graph'; id: string; spec: GraphSpec }
export type RevisionPreview = { slide_id: string; base_revision: number; base_hash: string; candidate_hash: string; affected_ids: string[]; stale_part_ids: string[]; source_bindings_stale: boolean; native_preservation_checked: boolean; office_visual_parity: false; diagnostics?: GraphDiagnostics; render_warnings?: StaticExport['warnings']; dropped_review?: DroppedReview[]; before: PresentationPreview; after: PresentationPreview }
export type RecipeRelationship = 'layers' | 'evidence_reading' | 'activity_outcome' | 'entity_instance' | 'screenshot' | 'comparison' | 'peers' | 'sequence' | 'milestones' | 'architecture'
export type RecipeReaderGoal = 'understand_relationship' | 'trace_flow' | 'locate_controls' | 'compare_options' | 'scan_peers' | 'plan_actions' | 'read_evidence'
export type RecipeIntent = { relationship: RecipeRelationship; item_count: number; has_source_image?: boolean; has_measurement_conditions?: boolean; actual_relationship?: RecipeRelationship | null; reader_goal?: RecipeReaderGoal | null; source_dimensions?: { width: number; height: number } | null; needs_exact_positions?: boolean }
export type ComponentProfile = 'technical_briefing'
export type EmphasisStyle = 'auto' | 'inline' | 'rule' | 'outline' | 'tint' | 'closing' | 'solid'
export type EmphasisSpec = { style?: EmphasisStyle; strength?: 'subtle' | 'normal' | 'strong'; relationship?: 'supporting' | 'standalone' | 'contrast' | 'conditional' }
export type EmphasisLayout = { style: Exclude<EmphasisStyle, 'auto'>; frame: TokenFrame; text_frame: TokenFrame; surface_frame: TokenFrame | null; separator_frame: TokenFrame | null; fill: string | null; stroke: string | null; stroke_width: number; text_size: number | null; text_color: string | null }
export type MessagePlacement = { id: 'lead' | 'bottom' | 'fold_into_body' | 'none'; how: string; use_when: string; avoid_when: string; frame?: TokenFrame; font_size?: number; layout?: EmphasisLayout }
export type ComponentRoleStyle = { frame: TokenFrame; font_size: number; font_family: string; alignment: 'left' | 'right'; vertical: 'top' | 'middle'; fill?: string; accent?: string; padding?: TextPadding; band_frame?: TokenFrame; accent_frame?: TokenFrame; text_frame?: TokenFrame; separator_frame?: TokenFrame | null }
export type ComponentStyles = { version: 1; profile: ComponentProfile; canvas: { width: number; height: number }; roles: Record<'title' | 'body' | 'takeaway' | 'source' | 'page', ComponentRoleStyle>; emphasis_variants?: { style: Exclude<EmphasisStyle, 'auto'>; use_when: string; avoid_when: string; layout: EmphasisLayout }[]; message_placements?: MessagePlacement[]; emphasis_selection?: string; use: string; office_visual_parity: false; visual_quality_verified: false }
export type RecipeInput = { version: 1; title: string; source_caption: string; takeaway: string; notes?: string; component_profile?: ComponentProfile | null; takeaway_emphasis?: EmphasisSpec | null; data:
  | { kind: 'layer_role_map'; layer_heading: string; role_heading: string; layers: { id: string; label: string; role: string }[] }
  | { kind: 'source_reading'; image: { base64: string; mime_type: 'image/png' | 'image/jpeg'; alt: string }; readings: { label: string; detail: string }[] }
  | { kind: 'activity_outcome'; from_label: string; to_label: string; changes: { activity: string; outcome: string; definition: string }[]; measurement_conditions: string }
  | { kind: 'entity_instance_map'; definition: { label: string; detail: string }; instances: { label: string; detail: string }[]; relation_label: string }
  | { kind: 'screenshot_reading'; image: { base64: string; mime_type: 'image/png' | 'image/jpeg'; alt: string }; callouts: { x: number; y: number; label: string; detail: string; target_region?: CalloutRegion | null }[] }
  /** One entry of `cells` per option: `yes`, `partial`, `no`, `na` or a short fact for `check-matrix`, a level from `0` to `4` for `rated-matrix`, which also needs the five words of `scale`. */
  | { kind: 'option_comparison'; criterion_heading?: string; options: { label: string; highlight?: boolean }[]; criteria: CheckRow[]; scale?: string[] }
  /** `tasks` and `today` belong to `dated-schedule`, which takes every date as `YYYY-MM-DD`. */
  | { kind: 'milestone_plan'; events: MilestoneEvent[]; tasks?: ScheduleTask[]; today?: string }
  /** Without `flows` each step passes on to the next one. */
  | { kind: 'process_handoff'; lanes: string[]; steps: SwimlaneStep[]; flows?: SwimlaneFlow[] }
  | { kind: 'peer_concepts'; peers: IconCard[] }
  /** `layers` and `side` belong to `layered-stack`; `system`, `elements` and `relations` to `container-diagram`. */
  | { kind: 'architecture_overview'; layers?: StackLayer[]; side?: StackPillar | null; system?: string; elements?: ArchitectureElement[]; relations?: ArchitectureRelation[] }
}
export type RecipeSelection = { id: string; input: RecipeInput; variant: string }
export type RecipeRecommendation = { recipe_id: string; variant: string; reason: string; missing_inputs: string[]; fallback: string; avoid_when?: string; decision_checks?: string[] }
export type RecipeRecommendationReport = { candidates: RecipeRecommendation[]; status?: 'candidates_ready' | 'missing_inputs' | 'no_suitable_recipe'; rejected?: { recipe_id: string; code: string; reason: string; alternative: string }[]; next_steps?: string[]; semantic_classification_verified?: false; visual_quality_verified?: false }
/** `items_max` and `limits` of a variant are given where it takes less than its recipe, `requires` where it needs more fields than the recipe. */
export type RecipeCatalogEntry = { id: string; relationship?: RecipeRelationship; use_when: string; avoid_when: string; required: string[]; limits: Record<string, unknown>; variants: { id: string; reason: string; fallback: string; pattern?: string; part?: string; items_max?: number; limits?: Record<string, unknown>; requires?: string[] }[] }
export type RecipeCatalog = { version: 1; visual_quality_verified: false; recipes: RecipeCatalogEntry[] }
export type RecipePreview = { recipe_id: string; variant: string; base_revision: number; base_hash: string; candidate_hash: string; layout_checked: true; semantic_truth_verified: false; office_visual_parity_verified: false; preview: PresentationPreview }
export type RecipeApplyOptions = { expectedRevision: number; expectedHash: string; candidateHash: string }
export type DeliveryOptions = { page_indices?: number[] | null; pdf?: boolean; preview?: 'none' | 'pages' | 'contact_sheet'; notes?: boolean; source_report?: boolean; preflight?: boolean; /** `all` inspects the whole deck, whatever is drawn. */ preflight_scope?: 'selected' | 'all'; max_dimension?: number; min_font_size?: number; max_output_bytes?: number }
export type DeliveryFile = { kind: 'pptx' | 'pdf' | 'preview' | 'notes' | 'source_report'; suffix: string; mime_type: string; page_indices: number[]; byte_length: number; sha256: string; base64: string; width?: number; height?: number }
export type DeliveryChecks = { document_verified: true; pptx_exported: true; native_preservation_checked: boolean; source_bindings_current: true; layout_measured: boolean; layout_scope?: 'visible_slide_elements_and_used_design' | 'not_measured_for_native_origin'; layout_issues: { code: string; severity: string; message: string }[]; preflight_page_indices: number[]; static_render_page_indices: number[]; office_visual_parity: false; source_authenticity_verified: false; source_freshness_verified: false; semantic_truth_verified: false; accessibility_checked: false }
export type DeliveryManifest = { format: 'aislide.delivery'; version: 1; producer: { name: string; version: string; git_commit: string; core_version?: string; core_git_commit?: string; transport?: string; engine: 'aislide-core'; contract_version: 1 }; document: { id: string; revision: number; hash: string; title: string; slide_count: number }; options: Required<DeliveryOptions>; files: (Omit<DeliveryFile, 'base64' | 'width' | 'height'> & { width: number | null; height: number | null })[]; preview_pages: PresentationPreview['pages']; multi_file_atomic: false; checks: DeliveryChecks; preflight: PreflightReport | null; render_warnings: StaticExport['warnings']; privacy: { pptx_includes_notes: true; pptx_may_include_sources_and_bindings: true; pptx_includes_guided_record?: true; separate_notes_requested: boolean; separate_source_report_requested: boolean }; limitations: string[] }
export type PreparedDelivery = { revision: number; hash: string; files: DeliveryFile[]; manifest: DeliveryManifest }
export type StaticExportFile = { filename: string; base64: string; byte_length: number; mime_type: 'image/png' | 'image/jpeg' | 'application/pdf'; page_indices: number[]; width: number; height: number }
export type StaticExport = { files: StaticExportFile[]; warnings: { code: string; page_index: number; element_id: string; element_ids?: string[]; scope?: string; message: string }[]; office_parity_verified: false; pdf_rasterized: false; pdf_text_outlined: boolean; pdf_editable_text: false; pdf_tagged: boolean; pdf_searchable_text: boolean; pdf_selectable_text: boolean; pdf_semantic_overlay: boolean; pdf_ua_certified: false }
export type ImmutableValue<Value> = Value extends object ? { readonly [Key in keyof Value]: ImmutableValue<Value[Key]> } : Value
export type VerifiedRecoveryDocument = ImmutableValue<AislideDocument>
export type ChartKind = 'column' | 'bar' | 'line' | 'pie' | 'doughnut' | 'area' | 'scatter' | 'stacked_column' | 'stacked_bar' | 'percent_stacked_column' | 'percent_stacked_bar' | 'combo' | 'bubble' | 'radar' | 'radar_filled' | 'column3d' | 'bar3d' | 'pie3d' | 'funnel' | 'waterfall' | 'histogram' | 'box_whisker' | 'treemap' | 'sunburst'
export type ChartAxis = 'primary' | 'secondary'
/** Without `reverse` new horizontal bars begin at the top, and with `false` at the bottom. Those of a document always say which of the two they do. */
export type AxisOptions = { min?: number | null; max?: number | null; major_unit?: number | null; minor_unit?: number | null; log_base?: number | null; reverse?: boolean; number_format?: string | null; label_position?: 'next_to' | 'low' | 'high' | 'hidden' | null }
export type ChartDataLabels = { show_value?: boolean; show_category_name?: boolean; show_series_name?: boolean; show_percent?: boolean; position?: 'center' | 'inside_end' | 'outside_end' | 'best_fit' | null; number_format?: string | null }
export type HistogramOptions = { samples: number[]; binning: { rule: 'count'; count: number } | { rule: 'width'; width: number }; interval_closed: 'left' | 'right'; underflow?: number | null; overflow?: number | null }
export type BoxWhiskerOptions = { samples: number[][]; quartile_method: 'inclusive' | 'exclusive'; mean_line: boolean; mean_marker: boolean; nonoutliers: boolean; outliers: boolean }
export type HierarchyOptions = { paths: string[][]; parent_labels?: 'none' | 'banner' | 'overlapping' | null }
/** The designed look of a chart. The core fills it in for every new chart; a chart without it keeps the plain look. `text_size` is in pixels, 8-40; `highlight` names zero-based categories of one series that keep the series color while the others step back; the chartEx kinds have no highlight and no `series_title`; `fall_color` is for the steps of a waterfall that go down; `label_colors` is the core's own. */
export type ChartStyle = { text_size?: number; text_color?: string | null; gridlines?: boolean | null; highlight?: number[] | null; series_title?: boolean | null; label_colors?: string[] | null; fall_color?: string | null }
export type ChartOptions = { primary_axis?: AxisOptions; secondary_axis?: AxisOptions; category_axis?: AxisOptions; legend?: 'bottom' | 'top' | 'left' | 'right' | 'top_right' | 'hidden' | null; data_labels?: ChartDataLabels | null; waterfall_totals?: number[] | null; histogram?: HistogramOptions | null; box_whisker?: BoxWhiskerOptions | null; hierarchy?: HierarchyOptions | null; style?: ChartStyle | null }
export type ChartTrendline = { kind: 'linear' | 'exponential' | 'logarithmic' | 'polynomial' | 'power' | 'moving_average'; order?: number | null; period?: number | null; intercept?: number | null; forward?: number | null; backward?: number | null; display_equation?: boolean; display_r_squared?: boolean }
export type ChartErrorBars = { kind: 'fixed_value' | 'percentage' | 'standard_deviation' | 'standard_error' | 'custom'; direction?: 'x' | 'y'; bar_type?: 'both' | 'plus' | 'minus'; value?: number | null; plus?: number[] | null; minus?: number[] | null }
/** Without `color` a series of a new chart takes the next theme accent that no other series uses; the document always holds a color. */
export type ChartSeries = { name: string; values: number[]; color?: string; kind?: ChartKind | null; axis?: ChartAxis | null; bubble_sizes?: number[] | null; trendline?: ChartTrendline | null; error_bars?: ChartErrorBars | null }
export type ChartData = { kind: ChartKind; categories: string[]; series: ChartSeries[]; options?: ChartOptions }
export type PresentationAxis = { domain: [number, number]; log_base: number | null; reverse: boolean; ticks: { value: number; position: number; label: string }[]; minor_ticks: { value: number; position: number; label: string }[] }
export type ChartPresentation = { category_axis: PresentationAxis; primary_axis: PresentationAxis; secondary_axis: PresentationAxis | null; series: { axis: ChartAxis; points: { x: number; y: number }[]; labels: string[]; errors: { index: number; direction: 'x' | 'y'; lower: { x: number; y: number }; upper: { x: number; y: number } }[]; trend: { points: { x: number; y: number }[]; coefficients: number[]; center: number; scale: number; equation: string | null; r_squared: number | null } | null }[]; warnings: string[]; office_parity_verified: false }
export type ElementPreview = { svg: string; warnings: { code: string; message: string; element_id: string; page_index: number; scope?: string }[]; office_parity_verified: false }
export type HistogramData = { kind: 'column'; sample_count: number; bins: { lower: number; upper: number; upper_inclusive: boolean; count: number }[]; categories: string[]; series: ChartSeries[] }
export type ChartCapability = { id: ChartKind | 'histogram' | 'box_whisker' | 'treemap' | 'sunburst' | 'waterfall' | 'funnel' | 'line3d' | 'area3d' | 'surface3d'; native: boolean; create: boolean; read: boolean; edit: boolean; axis_options: boolean; secondary_axis: boolean; data_labels: boolean; trendlines: boolean; error_bars: boolean; bubble_sizes: boolean; derived: boolean; office_validated: boolean; limits?: { categories: number; series: number; samples?: number; path_depth?: number }; limitations: string[] }
export type Placeholder = { kind: 'title' | 'body' | 'subtitle' | 'footer' | 'date' | 'slide_number' | /** On layouts only: the empty place of a picture. */ 'picture'; index: number }
export type RunStyle = { bold?: boolean | null; italic?: boolean | null; underline?: boolean | null; font_size?: number | null; color?: string | null; font_family?: string | null; baseline?: number | null; highlight?: string | null; language?: string | null; alternative_language?: string | null }
export type KnownFieldKind = 'slidenum' | 'aislide_slidetotal' | `datetime${1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13}`
export type RichField = { id: string; kind: string }
export type RichRun = { text: string; style?: RunStyle; field?: RichField | null }
/** OOXML spacing: points use 1/100 pt (1200 = 12 pt); percent uses 1/1000 % (100000 = 100%). */
export type RichSpacing = { kind: 'percent' | 'points'; value: number }
export type RichTab = {
  /** OOXML EMU: 9525 = 1 px, 12700 = 1 pt, 228600 = 0.25 inch. */
  position: number
  alignment?: 'left' | 'center' | 'right' | 'decimal'
}
export type RichParagraph = {
  runs: RichRun[]; alignment?: 'left' | 'center' | 'right' | 'justify' | null; bullet?: 'none' | 'bullet' | 'numbered' | null; bullet_character?: string | null; bullet_color?: string | null; numbering?: 'arabicPeriod' | 'arabicParenR' | 'arabicParenBoth' | 'arabicPlain' | 'alphaLcPeriod' | 'alphaUcPeriod' | 'alphaLcParenR' | 'alphaUcParenR' | 'romanLcPeriod' | 'romanUcPeriod' | null; number_start?: number | null; level?: number | null
  /** Left margin in OOXML EMU: 9525 = 1 px, 12700 = 1 pt. */
  margin_left?: number | null
  /** First-line offset in OOXML EMU; negative values create hanging indentation. */
  indent?: number | null
  line_spacing?: RichSpacing | null; space_before?: RichSpacing | null; space_after?: RichSpacing | null; tabs?: RichTab[]
  /** This line goes on with the paragraph before it, behind a line break. It has its runs alone: every other value is that of the paragraph, and it has no bullet. */
  continued?: boolean
}
export type TextPadding = { left?: number; right?: number; top?: number; bottom?: number }
/** The scale with which PowerPoint shrank a text to fit its frame, in thousandths of a percent. The sizes of the text are those without it; previews and checks apply it. */
export type TextAutofit = { font_scale: number; line_reduction?: number }
export type TextFormat = { italic?: boolean; underline?: boolean; alignment?: 'left' | 'center' | 'right' | 'justify'; vertical?: 'top' | 'middle' | 'bottom'; bullet?: 'none' | 'bullet' | 'numbered'; font_family?: string | null; hyperlink?: string | null; placeholder?: Placeholder | null; inherit_layout?: boolean; paragraphs?: RichParagraph[]; padding?: TextPadding | null; autofit?: TextAutofit | null }
/** How a typeface slot stands: `empty` is typeface="" and `absent` a missing element in the template; `written` means an edit named a font for such a slot, which is saved even when it equals the one shown. */
export type UnsetFontState = 'empty' | 'absent' | 'written'
/** The unspecified slots of one font collection. `script_fonts` maps script tags (`Jpan`, `Hans`, ...) to the collection's script-specific fonts, which PowerPoint uses for that script while the slot is unspecified; read-only. */
export type UnsetFonts = { latin?: UnsetFontState; east_asian?: UnsetFontState; complex_script?: UnsetFontState; script_fonts?: Record<string, string> }
/**
 * `major`, `minor`, `east_asian` and `complex_script` are the fonts AISlide draws with. `unset` (omitted when the file specifies all six slots)
 * lists the slots the template leaves empty or omits, where PowerPoint chooses a font by language and installation instead, and the ones an edit
 * has named since (`written`). Send it back unchanged to keep a slot unspecified; changing the slot's font name, or leaving the entry out,
 * specifies it, and the name is saved even when it equals the one shown.
 */
export type ThemeFonts = { major: string; minor: string; east_asian: string; complex_script: string; unset?: { major?: UnsetFonts; minor?: UnsetFonts } }
export type Theme = { name: string; colors: Record<string, string>; fonts: ThemeFonts }
/** One typeface slot as `inspect_template`, `import_template` and `design_tokens` report it: `font` is what AISlide draws with, the file's own when `state` is `specified`; `installed` is null when it cannot be determined. */
export type ThemeFontSlot = { state: 'specified' | 'empty' | 'absent'; font: string; installed: boolean | null }
export type ThemeFontCollection = { latin: ThemeFontSlot; east_asian: ThemeFontSlot; complex_script: ThemeFontSlot; script_fonts?: Record<string, string> }
export type ThemeFontReport = { name: string; major: ThemeFontCollection; minor: ThemeFontCollection; notes: string[]; scope?: string; master_id?: string; theme_part?: string }
export type DesignPresetId = 'public' | 'minimal' | 'stylish' | 'pop' | 'dynamic' | 'trust' | 'luxury'
/** What a new presentation begins with: a design, then a theme in the place of its own one, then a font in the place of all fonts of the theme. */
export type Setup = { design_preset?: DesignPresetId; theme?: Theme; font_family?: string }
export type CompositionStyle = { title_size?: number; body_size?: number; footer_size?: number; padding?: number; card_fill?: string; accent?: string }
export type CompositionBlock =
  /** `icon` needs a pattern. */
  | { kind: 'cards'; items: { label: string; detail?: string; icon?: GraphIcon | null }[]; columns?: number }
  | { kind: 'callout'; text: string }
  | { kind: 'text'; paragraphs: RichParagraph[] }
  | { kind: 'steps'; items: PartItem[] }
  | { kind: 'comparison'; rows: string[]; columns: string[]; cells: string[][]; corner_label?: string }
  | { kind: 'graph'; input: GraphLayoutInput }
  | { kind: 'part'; spec: Omit<PartSpec, 'layout'>; show_title?: boolean }
/** Pattern-mode blocks; legacy `blocks` stacking rejects them. */
export type PatternBlock =
  | CompositionBlock
  | { kind: 'emphasis'; paragraphs: RichParagraph[]; emphasis?: EmphasisSpec }
  | { kind: 'statement'; text: string }
  | { kind: 'quote'; text: string; attribution?: string }
  | { kind: 'metric'; value: string; label: string; detail?: string; icon?: GraphIcon | null }
  | { kind: 'label'; text: string }
  | { kind: 'image'; base64: string; mime_type: 'image/png' | 'image/jpeg'; alt: string; fit?: 'auto' | 'contain' | 'cover'; caption?: string }
  | { /** Only in the slot `picture` of a cover, a section, a statement, a quotation or a closing slide. An empty `alt` marks a picture that is there for the mood alone. */ kind: 'picture'; base64: string; mime_type: 'image/png' | 'image/jpeg'; alt?: string; arrangement?: PicturePlace | null; focus?: [number, number] | null }
  | { kind: 'table'; rows: string[][]; /** The column the table is about, counted from 0; the others step back. The first names the rows, so it is one of those behind it. */ highlight?: number | null }
  | { kind: 'chart'; chart: ChartData }
/** Where the picture of a cover, a section, a statement or a closing slide stands: beside the words, over the page with the words on it, or above them. */
export type PicturePlace = 'half' | 'full' | 'band'
export type PatternChoice = { id: string; count?: number; mirror?: boolean; message_band?: boolean; lead?: boolean }
/** Either stack 1-3 `blocks`, or fill the slots of a layout `pattern` sized by the deck's design tokens. */
export type CompositionSpec =
  | { title: string; subtitle?: string; footer?: string; style?: CompositionStyle; blocks: CompositionBlock[]; pattern?: never; slots?: never }
  | { title: string; footer?: string; component_profile?: ComponentProfile | null; pattern: PatternChoice; slots: Record<string, PatternBlock>; page_number?: boolean | null; blocks?: never; subtitle?: never; style?: never }
export type TokenFrame = { x: number; y: number; width: number; height: number }
export type ScriptTokens = { language: 'en-US' | 'ja-JP'; advance_em: number; reading_measure: number; title_line: number; title_lines: number }
/** Derived from the deck design on demand; never persisted. `source` is `preset:<id>` or `default`; `template_version` tells which version of the preset templates the deck carries, and `apply_design_preset` brings it to 2. */
export type DesignTokens = {
  version: 1; source: string; template_version?: 1 | 2; canvas: { width: number; height: number }; grid: number; margin: number; gutter: number
  gaps: { tight: number; peer: number; support: number; contrast: number }
  frames: { title: TokenFrame; body: TokenFrame; footer: TokenFrame; full_page: TokenFrame }
  /** `steps` are the larger text sizes that `compose_slide` may take instead of `body` on a slide with little on it. */
  type_scale: { display: number; title: number; statement: number; metric: number; body: number; steps: [number, number]; caption: number; minimum: number; line_spacing: number }
  scripts: { latin: ScriptTokens; east_asian: ScriptTokens }
  colors: { ink: string; muted: string; background: string; surface: string; accent: string; accent_alt: string; on_accent: string }
  /** How cards, number tiles and messages look: a pale area, a thin even frame, no area at all, or a name on a head in the accent color. `radius` is that of the corners. */
  card: { surface: 'tint' | 'outline' | 'open' | 'header'; radius: number; fill: string; padding: number; band_padding: number }
  layout_id: string | null; master_graphics: boolean
  /** The design theme (`scope: 'default'`) and each master's own theme, with the typeface slots a template leaves empty. */
  theme_fonts: ThemeFontReport[]
}
export type Master = { id: string; name: string; background: string; elements: Element[]; theme?: Theme | null }
export type AuxiliaryMaster = { name: string; background: string; theme: Theme; elements: Element[] }
export type AuxiliaryDesign = { width: number; height: number; notes_master?: AuxiliaryMaster | null; handout_master?: AuxiliaryMaster | null }
export type DesignField = { master_id: string; layout_id?: string | null; kind: 'slide_number' | 'date' | 'footer'; reference_date: string; text?: string }
export type DesignCapabilities = { master_theme_override: true; default_theme_preserves_explicit_masters: true; native_theme_copy_on_write: true; field_kinds: KnownFieldKind[]; placeholder_kinds: DesignField['kind'][]; scopes: ('master' | 'layout')[]; reference_date: string; page_number_projection: true; native_fields: true; native_field_cache_refresh: true; unknown_fields: string; notes_master: true; handout_master: true; rich_notes: true; table_fields: false; office_recalculation_verified: false; studio: { master_theme: true; master_layout_fields: true; review_field_scope: true }; limitations: string[] }
/** `hide_master_graphics` leaves the shapes of the master out on every slide of this layout. */
export type SlideLayout = { id: string; name: string; master_id: string; source_id?: string; background: string | null; hide_master_graphics?: boolean | null; elements: Element[] }
export type Design = { theme: Theme; masters: Master[]; layouts: SlideLayout[] }
export type MasterSourceInput = { kind: 'pptx' | 'potx'; base64: string }
export type MasterSourceInspection = { kind: MasterSourceInput['kind']; source_sha256: string; width: number; height: number; masters: { id: string; name: string; layout_count: number; importable: boolean; reason: string | null }[]; slides: { id: string; name: string; importable: boolean; reason: string | null }[]; warnings: string[]; office_visual_parity: false }
export type MasterImportInput = MasterSourceInput & { source_sha256: string; mode: 'masters' | 'slides'; ids: string[]; prefix: string; name: string }
export type MasterImportPreview = { base_revision: number; base_hash: string; source_sha256: string; candidate_hash: string; design: Design; master_ids: string[]; layout_ids: string[]; preview_slides: Slide[]; warnings: string[]; office_visual_parity: false }
export type DesignRegion = { layout_id: string; name: string; x: number; y: number; width: number; height: number }
export type DesignPreset = { id: string; name: string; /** On the one that a new presentation gets for which none is named, if there is one. */ default?: true; design: Design; rules: { margin: number; gutter: number; heading_size: number; body_size: number; regions: DesignRegion[] } }
export type ObjectKind = 'text' | 'shape' | 'table' | 'chart' | 'line' | 'arrow'
export type ObjectCatalog = { shapes: { id: string; name: string; adjustments?: Partial<Record<ShapeAdjustment['name'], number>> }[]; charts: ChartKind[]; chart_capabilities: ChartCapability[]; table: { max_rows: number; max_columns: number } }
export type TableDimensions = { unit: 'relative' | 'absolute'; values: number[] }
export type TableMerge = { row: number; column: number; row_span: number; col_span: number }
export type TableCellStyle = { fill?: string | null; outline?: { color: string; width: number } | null; padding?: { left: number; right: number; top: number; bottom: number } | null; vertical?: 'top' | 'middle' | 'bottom' | null; text_style?: RunStyle | null; text_format?: TextFormat | null }
export type TableFormat = { column_widths?: TableDimensions | null; row_heights?: TableDimensions | null; merges?: TableMerge[]; cells?: { row: number; column: number; style: TableCellStyle }[] }
export type GradientStop = { offset: number; color: string; opacity: number }
export type Gradient = { kind: 'linear'; angle: number; stops: GradientStop[] } | { kind: 'radial'; center: [number, number]; stops: GradientStop[] }
export type Shadow = { color: string; opacity: number; blur: number; distance: number; angle: number }
export type Glow = { color: string; opacity: number; radius: number }
export type Reflection = { blur: number; distance: number; start_opacity: number; end_opacity: number; end_position: number }
export type TextWarp = 'arch_up' | 'arch_down' | 'wave1' | 'wave2' | 'inflate' | 'deflate' | 'slant_up' | 'slant_down'
export type PictureMask = 'ellipse' | 'round_rect' | 'diamond' | 'hexagon'
/** `objectCatalog` names those of each preset with their standard values. */
export type ShapeAdjustment = { name: 'adj' | 'adj1' | 'adj2' | 'adj3' | 'hf' | 'vf'; value: number }
export type PathCommand = { op: 'move' | 'line'; point: [number, number] } | { op: 'quadratic'; control: [number, number]; point: [number, number] } | { op: 'cubic'; control1: [number, number]; control2: [number, number]; point: [number, number] } | { op: 'close' }
export type VectorPath = { commands: PathCommand[] }
export type ConnectionSite = { x: number; y: number; angle: number }
export type BooleanOperation = 'union' | 'intersect' | 'subtract' | 'xor' | 'fragment'
export type CombineShapesInput = { ids: string[]; operation: BooleanOperation; result_id: string }
export type GeometryCapabilities = { operations: BooleanOperation[]; max_shapes: number; max_vertices: number; max_path_commands: number; max_edge_pairs: number; max_fragments: number; native_coordinate_units: number; fill_rule: 'nonzero_opposite_winding'; clipping_fill_rule: 'even_odd'; curve_flattening: true; flatten_tolerance_px: number; flatten_max_depth: number; curve_output: 'polygon'; empty_result: 'reject_without_changes'; touching_contours: 'reject'; style_reference: 'first_supplied_id'; backend: 'geo/i_overlay'; office_visual_parity: false }
/** Degrees and scene pixels; alpha/offsets 0..1. Shape.rotation and connector routing own their legacy transforms. Opacity is shape fill or picture pixels only. Polygon.points must equal the path's complete control-point list. */
export type VisualStyle = { rotation?: number | null; flip_h?: boolean; flip_v?: boolean; hidden?: boolean; locked?: boolean; opacity?: number | null; gradient?: Gradient | null; shadow?: Shadow | null; glow?: Glow | null; soft_edge?: number | null; reflection?: Reflection | null; text_warp?: TextWarp | null; adjustments?: ShapeAdjustment[]; picture_mask?: PictureMask | null; path?: VectorPath | null; connection_sites?: ConnectionSite[] }
export type Element = Bounds & (
  | { type: 'text'; text: string; font_size: number; color: string; bold: boolean; format?: TextFormat; visual?: VisualStyle | null }
  | { type: 'rect'; fill: string; visual?: VisualStyle | null }
  | { type: 'polygon'; points: [number, number][]; fill: string; stroke: string; stroke_width: number; visual?: VisualStyle | null }
  | { type: 'shape'; preset: string; fill: string; stroke: string; stroke_width: number; rotation: number; text: string; font_size: number; color: string; bold: boolean; format?: TextFormat; visual?: VisualStyle | null }
  /** A table that is added without `format.cells` gets the look of composed tables: columns by their content, amounts at the right, names in bold. */
  | { type: 'table'; rows: string[][]; font_size: number; format?: TableFormat }
  | ({ type: 'chart' } & ChartData)
  | { type: 'picture'; base64: string; mime_type: 'image/png' | 'image/jpeg'; alt: string; crop: { left: number; top: number; right: number; bottom: number }; visual?: VisualStyle | null; svg?: string | null }
  | { type: 'connector'; color: string; stroke_width: number; arrow: boolean; flip_v?: boolean; start?: Connection | null; end?: Connection | null; routing?: ConnectorRouting | null; visual?: VisualStyle | null }
  | { type: 'group'; view_width: number; view_height: number; children: Element[]; visual?: VisualStyle | null }
)
export type Comment = { id: string; author: string; initials: string; timestamp: string; text: string; x?: number; y?: number; parent_id?: string | null; resolved?: boolean; native_author_id?: number | null; native_index?: number | null }
export type CommentInput = Omit<Comment, 'parent_id' | 'native_author_id' | 'native_index'>
export type ModernCommentStatus = 'active' | 'resolved' | 'closed'
export type ModernCommentAuthor = { id: string; name: string; user_id: string; provider_id: string; initials?: string | null }
export type ModernCommentAnchor = { kind: 'unknown' | 'preserved' } | { kind: 'slide'; slide_id: number; slide_creation_id: number } | { kind: 'shape'; slide_id: number; slide_creation_id: number; shape_id: number; shape_creation_id: string } | { kind: 'text_range'; slide_id: number; shape_id: number; start: number; end: number }
export type ModernReply = { id: string; author: ModernCommentAuthor; created: string; status: ModernCommentStatus; body: RichParagraph[] }
export type ModernThread = ModernReply & { anchor: ModernCommentAnchor; replies: ModernReply[] }
export type ModernCommentDraft = { author_name: string; initials?: string | null; created: string; body: RichParagraph[] }
export type ModernCommentOperation =
  | { type: 'create'; draft: ModernCommentDraft; anchor: { kind: 'unknown' } }
  | { type: 'reply'; thread_id: string; draft: ModernCommentDraft }
  | { type: 'set_status'; comment_id: string; status: ModernCommentStatus }
  | { type: 'update_body'; comment_id: string; body: RichParagraph[] }
  | { type: 'remove'; comment_id: string }
export type TableHeaders = 'unknown' | 'none' | 'first_row' | 'first_column' | 'both'
export type ElementAccessibility = { title?: string | null; description?: string | null; decorative?: boolean | null }
/** A description as a document stores it. `generated` marks one that the core wrote (guided creation, `updatePart`). The core keeps the mark only on a description that a write leaves as it was, so a description that a client writes or changes is the user's. */
export type StoredElementAccessibility = ElementAccessibility & { generated?: boolean }
export type SlideReview = { comments?: Comment[]; modern_threads?: ModernThread[] | null; table_headers?: Record<string, TableHeaders>; accessibility?: Record<string, StoredElementAccessibility>; reading_order?: string[] }
export type AccessibilityIssue = { code: string; slide_id: string; element_id: string | null; status: string; contrast_ratio: number | null; required_ratio: number | null; repair_target: 'alternative_text' | 'table_headers' | null; reason?: 'background_not_solid' | 'partial_cover' | 'unsupported_backdrop' | 'transformed_text' | 'text_highlight_or_baseline' }
/** `contrast_checked` / `contrast_unsupported` count text elements (not runs); low contrast counts as checked. `checked_features` lists what the checker can evaluate, not what it did in this deck. */
export type AccessibilityReport = { issues: AccessibilityIssue[]; checked_features: string[]; contrast_checked: number; contrast_unsupported: number; limitations: string[]; wcag_certified: false }
/** `definition` is what AISlide records about how the slides were made: the report or the input of a guided creation, the sources, the part definitions, the references and the IDs of removed slides. `custom_xml`, what other programs keep in the file, takes it along. */
export type InspectionCategory = 'definition' | 'custom_xml' | 'comments' | 'notes' | 'unused_media' | 'off_slide' | 'invisible'
export type InspectionFinding = { category: InspectionCategory; count: number; paths: string[]; /** Whether a clean copy is without this category when none is named. */ preselected?: boolean; aislide_provenance?: boolean; managed_parts?: number; stale_parts?: number; report_sections?: number }
export type PersonalDataCandidate = { rule: 'email_candidate' | 'phone_candidate' | 'personal_property_candidate'; scope: 'current_deck' | 'embedded_origin'; surface: string; count: number; locations: number[][]; masked_value: '[REDACTED]' }
/** What the file, exported now, says about the slides beside them. A clean copy has no `thumbnail` (the picture of the first slide) and the other two as the slides and comments are in it, whatever its categories. */
export type FileDetail = 'thumbnail' | 'slide_titles' | 'comment_authors'
export type DocumentInspection = { findings: InspectionFinding[]; file_details?: FileDetail[]; candidates: PersonalDataCandidate[]; candidate_scan_truncated: boolean; limitations: string[]; complete_personal_data_detection: false }
export type CleanCopyOptions = { new_document_id: string; /** `['definition']` when left out. */ categories?: InspectionCategory[]; confirmed: boolean }
export type CleanCopyExport = Exported & { document: AislideDocument; inspection: DocumentInspection }
export type ReadingOrderResult = { document: AislideDocument; warnings: string[] }
/** `hide_master_graphics` leaves the shapes of the layout and of the master out. */
export type Slide = { id: string; title: string; background: string; elements: Element[]; notes: string; notes_paragraphs?: RichParagraph[]; layout_id?: string | null; inherit_background?: boolean; hide_master_graphics?: boolean; native_source_id?: string | null; review?: SlideReview | null }
/** A slide that is inserted or copied without an `id` gets one that no slide of the presentation has or had. The ID of a removed slide is refused. */
export type SlideOperation =
  | { op: 'insert'; id?: string; after?: string | null; title: string; layout_id?: string | null }
  | { op: 'duplicate'; slide_id: string; id?: string }
  | { op: 'remove'; slide_id: string }
  | { op: 'move'; slide_id: string; index: number }
  | { op: 'rename'; slide_id: string; title: string }
export type AssetInput = { id: string; base64: string; mime_type: 'image/svg+xml' | 'image/png' | 'image/jpeg' | 'image/emf' | 'image/wmf'; alt: string; size: number; /** The size of the page that the picture is for, 1280 x 720 px by default. A session makes its pictures for its own page. */ page?: { width: number; height: number } }
export type ElementOperation = { op: 'duplicate'; id: string; new_id: string } | { op: 'remove'; id: string } | { op: 'order'; id: string; index: number }
export type FontStyle = 'regular' | 'bold' | 'italic' | 'bold_italic'
export type FontPermission = 'installable' | 'editable' | 'preview_print' | 'restricted' | 'bitmap_only' | 'unknown'
export type EmbeddedFont = { family: string; style: FontStyle; base64: string; license_acknowledged: boolean }
export type FontInfo = { family: string; style: FontStyle; fs_type: number | null; permission: FontPermission; no_subsetting: boolean; byte_length: number; sha256: string; format: 'ttf' | 'otf'; usable: boolean; license_verified: false; copyright: string | null; license_description: string | null; license_url: string | null }
export type FontInspection = { fonts: FontInfo[]; office_verified: false }
export type NativeFontInspection = { fonts: { family: string; style: FontStyle; sha256: string | null; byte_length: number; info: FontInfo | null; status: string }[]; office_verified: false }
export type EmbedFontInput = { base64: string; license_acknowledged: boolean }
export type Deck = { version: 1; title: string; width: number; height: number; slides: Slide[]; design?: Design | null; auxiliary_design?: AuxiliaryDesign | null; embedded_fonts?: EmbeddedFont[] }
export type ReportItem = { /** `i<n>`, or a name of its own; without one the item is new. */ id?: string; label: string; detail?: string; /** Timeline (2027-04, 2027-04-01 or a short text), agenda and closing only. */ date?: string; icon?: GraphIcon | null }
export type ReportMetric = { /** As that of an item. */ id?: string; label: string; value: string; detail?: string; icon?: GraphIcon | null }
/** Boxes and arrows without coordinates, arranged along the arrows for the room on the slide. */
export type ReportGraph = Pick<GraphLayoutInput, 'nodes' | 'edges' | 'groups' | 'direction' | 'columns'>
export type ReportImage = {
  /** The bytes of the picture, or a preset photo by name, such as `photo:meeting` with `image/jpeg` (see `PresetPhoto`). */
  base64: string; mime_type: 'image/png' | 'image/jpeg'
  /** May be empty where the picture is there for the mood alone, which an image section never is. */
  alt: string
  /** Image sections only. */
  caption?: string
  /** Cover, section, statement, quote and closing only; `half` without it, and `full` on a closing slide with next steps. */
  arrangement?: PicturePlace | null
  /** The point that stays in view where the picture is cut to its frame, as parts of its width and height. */
  focus?: [number, number] | null
}
/** The layouts that a report has without a design preset. */
export type FixedLayout = 'cover' | 'metrics' | 'table' | 'columns' | 'statement' | 'chart' | 'process'
/**
 * One slide of a report; `layout` says which of the other fields it shows. The layouts beyond `FixedLayout`, `items`, `highlight`, `part`, `graph`,
 * `image` and the detail and icon of a metric need a design preset.
 */
export type Section = {
  /** `s<n>`, or a name of its own, by which a changed report has the section again; without one it is new. */
  id?: string
  title: string; layout: FixedLayout | 'section' | 'agenda' | 'quote' | 'timeline' | 'image' | 'diagram' | 'closing'
  body?: string[]; metrics?: ReportMetric[]; rows?: string[][]; chart?: ChartData
  /** Cards, steps, dated events, chapters, findings or next steps; `body` is then the message below them. */
  items?: ReportItem[]
  /** What the slide is about, counted from 0: a column of the table, a category of the chart or an event of the timeline. */
  highlight?: number | null
  part?: Pick<PartSpec, 'preset' | 'data'> | null
  graph?: ReportGraph | null
  image?: ReportImage | null
  /** Shown at the foot of the slide in place of the title of the report. */
  source?: string
  /** Speaker notes; without them the notes repeat `body`. */
  notes?: string
}
export type Report = { title: string; subtitle: string; period: string; source: string; sections: Section[] }
export type Issue = { code: string; severity: string; message: string }
export type Compiled = { deck: Deck; issues: Issue[]; /** The definitions of the diagrams, for `createDocument`. */ parts?: PartInstance[]; /** What `compile` answers with: the report with the IDs of its sections, items, metrics and entries of parts, for `createDocument`. */ report?: Report }
export type Exported = { base64: string; filename: string; /** What there is to say about the file, such as `REPORT_IN_FILE`: it has the report that its slides were made from. */ warnings?: string[] }
export type ProviderStatus = { configured: boolean; endpoint: string | null; model: string | null; remote: boolean; timeout_seconds: number; message: string }
export type GenerationInput = Setup & { prompt: string; source_text?: string; slide_count: number; allow_remote?: boolean; max_repairs?: 0 | 1; outline?: { title: string; layout: FixedLayout }[]; /** Without it the text is in the language of the brief. */ language?: 'ja' | 'en' }
export type GenerationProvenance = { mode: 'model'; model: string; remote: boolean; source_sha256: string; elapsed_ms: number; verified: false; attempts: number }
export type Inspection = { slides: { part: string; texts: { shape_id: string; run_index: number; text: string }[] }[]; warnings: string[] }
export type SourceFormat = 'csv' | 'json' | 'xlsx' | 'markdown' | 'text' | 'pdf' | 'png' | 'jpeg'
export type Scalar = string | number | boolean | null
export type Attribution = { citation: string; url: string; license: string; derived_from_sha256?: string; transformation?: string }
export type SourceInput = { name: string; format: SourceFormat; base64: string; ocr?: boolean; ocr_language?: string; attribution?: Attribution }
export type SourceTable = { name: string; columns: string[]; rows: Scalar[][]; locators: string[][] }
export type SourceDocument = { version: 1; id: string; name: string; format: SourceFormat; sha256: string; byte_length: number; content_sha256: string; tables: SourceTable[]; text: string; warnings: string[]; pages: { page: number; locator: string; text: string; method: string; regions: { text: string; x: number; y: number; width: number; height: number }[] }[]; raster?: { width: number; height: number; mime_type: string; sha256: string; byte_length: number }; attribution?: Attribution }
export type SourceBinding = { slide_id: string; element_id: string; field: string; source_id: string; source_sha256: string; locator: string; value: Scalar; raw_value: Scalar; transform: 'strict_numeric' | 'display_scalar'; stale: boolean }
export type DataMapping = { title: string; period: string; table_index: number; category_column: number; value_columns: number[]; row_start: number; row_count: number; chart_kind: ChartData['kind'] }
export type DataReport = { report: Report; compiled: Compiled; bindings: SourceBinding[] }
export type AislideDocument = { version: 1; id: string; revision: number; hash: string; /** The IDs of removed slides, sections, items, metrics and entries of parts, which no other one gets: `s1` to `s<last>`, `i1` to `i<last>` and those in `retired`. */ ids?: { last: number; retired?: string[] }; deck: Deck; sources: SourceDocument[]; bindings: SourceBinding[]; references?: ReferenceState; parts?: PartInstance[]; report?: Report | null; guided_record?: GuidedRecord | null; /** `reading` tells how the original file was read. `2`: texts, shapes and backgrounds have what they take from the theme and the master. It is absent for a document of an earlier version, and for a file that both ways read the same. */ origin?: { base64: string; sha256: string; native: true; reading?: number } }
export type LayoutReport = { engine: string; office_parity_verified: false; measurements: { slide_id: string; element_id: string; measured_height: number; height: number; overflow: boolean; missing_glyphs: number; fonts: string[] }[]; fonts: string[]; issues: Issue[] }
export type PresentationExport = Exported & { layout: LayoutReport | null }
export type PatchOperation = { op: 'add' | 'remove' | 'replace' | 'move' | 'copy' | 'test'; path: string; value?: unknown; from?: string }
export type UndoReceipt = { document_id: string; after_hash: string; inverse: PatchOperation[] }
/** What a changed report did to the slides, by their IDs: `kept` as they were, `remade` for a changed section, `added` for a new one, `removed` with its section. `own` are those that somebody has added. */
export type SlideChanges = { kept: string[]; remade: string[]; added: string[]; removed: string[]; own: string[] }
/** An edit by hand on a slide that a changed report has made anew: one that the report has replaced (`overwritten`), or one that stays although the report has something else (`keptEdits`). An answer lists the first 50 of each, and its issues `SLIDE_EDITS_REPLACED` and `SLIDE_EDITS_KEPT` count all of them. `text` and `content` say something else than the report, `added` is not of the report, `removed` was taken off the slide, and is there again if it is replaced, and `look` is another place, size or color, or a diagram that says the same. `was` is how it begins, or what it is. */
export type ReportEdit = { slide_id: string; element_id?: string; what: 'text' | 'content' | 'added' | 'removed' | 'look' | 'notes'; was: string }

export type Frame = Omit<Bounds, 'id'>
export type Crop = { left?: number; top?: number; right?: number; bottom?: number }
export type Connection = { element_id: string; site: number }
export type ConnectorRouting = { points: [number, number][]; start_arrow?: boolean; dashed?: boolean; custom?: boolean }
export type ConnectorSettings = { color: string; stroke_width: number; arrow: boolean; flip_v?: boolean; start?: Connection | null; end?: Connection | null; routing?: ConnectorRouting | null }
export type PictureFit = 'contain' | 'cover' | 'stretch'
export type PictureInput = { id: string; base64: string; mime_type: 'image/png' | 'image/jpeg'; alt: string; frame?: Frame | null; crop?: Crop; fit?: PictureFit }
export type AuthoringOperation =
  | { op: 'add_elements'; slide_id: string; elements: Element[] }
  | { op: 'set_frame'; slide_id: string; id: string; frame: Frame }
  | { op: 'set_text_style'; slide_id: string; ids: string[]; style: RunStyle }
  | { op: 'set_surface'; slide_id: string; ids: string[]; surface: SurfacePatch }
  | { op: 'set_effects'; slide_id: string; ids: string[]; effects: EffectsPatch }
  | { op: 'set_text_padding'; slide_id: string; ids: string[]; padding: TextPadding | null }
  | { op: 'set_rich_text'; slide_id: string; id: string; paragraphs: RichParagraph[] }
  | { op: 'compose_slide'; slide_id: string; id: string; spec: CompositionSpec }
  | { op: 'set_slide_background'; slide_id: string; color: string }
  | { op: 'update_notes'; slide_id: string; notes: string }
  | { op: 'set_table_headers'; slide_id: string; element_id: string; policy: TableHeaders }
  | { op: 'set_accessibility'; slide_id: string; element_id: string; metadata: ElementAccessibility | null }
  | { op: 'set_connector'; slide_id: string; id: string; connector: ConnectorSettings; frame?: Frame | null }
  | { op: 'set_picture_crop'; slide_id: string; id: string; crop: Crop }
  | { op: 'set_hyperlink'; slide_id: string; id: string; link: string | null }
  | { op: 'set_shape_adjustment'; slide_id: string; id: string; adjustment: ShapeAdjustment }
  | ({ op: 'add_picture'; slide_id: string } & PictureInput)
  | { op: 'add_part'; slide_id: string; id: string; spec: PartSpec }
  | { op: 'update_part'; slide_id: string; id: string; spec: PartSpec }
  | { op: 'add_graph'; slide_id: string; id: string; spec: GraphSpec; layout?: PartLayout | null }
  | { op: 'update_graph'; slide_id: string; id: string; spec: GraphSpec }
  | { op: 'update_chart'; slide_id: string; id: string; kind?: ChartKind | null; categories?: string[] | null; series?: ChartSeries[] | null; options?: ChartOptions | null; replace_options?: boolean | null; frame?: Frame | null }
  | { op: 'remove_elements'; slide_id: string; ids: string[] }
export type SlideImportInput = { source_slide_ids: string[]; prefix: string; after?: string | null }

export type PartItem = { label: string; detail?: string; value?: number | null }
export type ComparisonPanelItem = { text: string; icon?: GraphIcon | null }
export type ComparisonPanel = { label: string; items: ComparisonPanelItem[]; fill?: string | null; heading_fill?: string | null; heading_color?: string | null; accent?: string | null; icon_fill?: string | null; body_size?: number | null }
export type PartMessage = { text: string; detail?: string; fill?: string | null; color?: string | null }
export type IconCard = { label: string; caption?: string; detail?: string; points?: string[]; tag?: string; icon?: GraphIcon | null; accent?: string | null }
/** `id` is the name of the entry for later changes. Give it back with the entry, and leave it out for a new one. */
export type IconRow = { id?: string; label: string; detail?: string; detail_emphasis?: string[]; icon?: GraphIcon | null; accent?: string | null }
export type IconColumn = Omit<IconRow, 'id' | 'detail_emphasis'>
export type ShiftRow = { from: string; to: string; caption?: string; detail?: string }
export type StepCard = { label: string; detail?: string; points?: string[]; outcome?: string; image?: GraphIcon | null; icon?: GraphIcon | null }
/** `id` as in `IconRow`. */
export type EditorialStep = { id?: string; label: string; detail?: string }
export type RoadmapPhase = { period: string; label: string; detail?: string; points?: string[]; outcome?: string }
export type FactColumn = { value: string; label: string; unit?: string; detail?: string; qualifier?: string }
export type ImageColumn = { image: GraphIcon; label: string; detail?: string; caption?: string }
/** `id` as in `IconRow`. */
export type AgendaItem = { id?: string; label: string; detail?: string; meta?: string }
export type CalloutRegion = { x: number; y: number; width: number; height: number }
export type Callout = { x: number; y: number; label: string; detail?: string; target_region?: CalloutRegion | null }
export type KpiCard = { label: string; value: string; unit?: string; delta?: string; status?: 'neutral' | 'good' | 'bad'; accent?: string | null; comparison?: string }
/** `ranges` are ascending qualitative limits; the last one is the axis maximum. */
export type BulletRow = { label: string; actual: number; target: number; ranges: number[]; unit?: string; note?: string; lower_is_better?: boolean }
export type VarianceRow = { label: string; plan: number; actual: number }
export type HarveyRow = { label: string; levels: number[] }
export type HeatmapRow = { label: string; values: number[] }
export type RaciCode = '' | 'R' | 'A' | 'C' | 'I' | 'A/R'
export type RaciTask = { label: string; assignments: RaciCode[] }
export type Risk = { id: string; label: string; likelihood: number; impact: number; action?: string }
export type ParetoItem = { label: string; value: number }
export type FishboneCategory = { label: string; causes: { text: string; focus?: boolean }[] }
export type SwimlaneStep = { id: string; label: string; lane: number; shape?: 'task' | 'decision' | 'event'; column?: number | null }
export type SwimlaneFlow = { from: string; to: string; label?: string; exception?: boolean }
/** A participant of `flow/sequence`: `id` is what the messages name, `label` the name in its box. */
export type SequenceParticipant = { id: string; label: string }
/** A message of `flow/sequence`. `from` and `to` are participant ids; the same id in both draws a loop beside that lifeline. `reply` draws a dashed return arrow. */
export type SequenceMessage = { from: string; to: string; label: string; reply?: boolean }
export type SankeyNode = { id: string; label: string; color?: string | null }
export type SankeyLink = { from: string; to: string; value: number }
export type JourneyRow = { label: string; cells: string[]; boxed?: boolean }
export type ArchitectureElement = { id: string; label: string; kind: 'person' | 'container' | 'database' | 'external'; detail?: string }
export type ArchitectureRelation = { from: string; to: string; label?: string }
/** A task of `gantt-chart/schedule` from its first to its last day (`YYYY-MM-DD`). `progress` (0-1) belongs to an `active` or a `late` task. */
export type ScheduleTask = { label: string; start: string; end: string; group?: string; status?: 'planned' | 'active' | 'done' | 'late'; progress?: number | null; owner?: string }
/** A date on a schedule. `task` is the label of the task in whose row it stands; without one it stands above all tasks. */
export type ScheduleMilestone = { label: string; date: string; task?: string }
/** An event of `flow/milestones`. `date` is a day, a month (`YYYY-MM`) or, with equal spacing, any short text. `id` as in `IconRow`. */
export type MilestoneEvent = { id?: string; date: string; label: string; detail?: string; emphasis?: boolean }
/** A criterion of `matrix/checks` with one cell per column: `yes`, `partial`, `no` or `na` draws a mark, any other text of up to 12 characters is shown. */
export type CheckRow = { label: string; cells: string[] }
export type QuadrantAxis = { label: string; low?: string; high?: string }
/** An item of `matrix/quadrant`; `x` and `y` run from 0 (low) to 1 (high). */
export type QuadrantItem = { label: string; x: number; y: number; detail?: string; emphasis?: boolean }
/** One of four panels of `matrix/swot`: strengths, weaknesses, opportunities and threats where no panel has a `heading` or where the headings are these four. */
export type SwotPanel = { heading?: string; points: string[]; emphasis?: boolean }
export type ChecklistItem = { label: string; detail?: string; status?: 'open' | 'done' | 'blocked' | 'na'; owner?: string; due?: string }
export type StackItem = { label: string; emphasis?: boolean }
export type StackLayer = { label: string; detail?: string; items?: StackItem[]; emphasis?: boolean; icon?: GraphIcon | null }
/** What cuts across all layers of `layer/stack`, as a pillar beside them. */
export type StackPillar = { label: string; items?: StackItem[]; position?: 'right' | 'left'; emphasis?: boolean }
/** A box of `tree/org-chart`. One box has no `parent`; an `assistant` stands beside it. */
export type OrgNode = { id: string; parent?: string | null; name: string; role?: string; emphasis?: boolean; assistant?: boolean }
export type InteractiveTemplate = 'summary' | 'dashboard' | 'timeline' | 'comparison' | 'map'
export type InteractiveState = { selected_id: string; group_id?: string | null; dimension?: number; scale?: 'linear' | 'logarithmic' }
export type InteractiveSpec = { version: 1; template: InteractiveTemplate; appearance?: 'plain' | 'showcase'; source: string; groups?: { id: string; label: string }[]; dimensions?: string[]; items: {
  id: string; label: string; detail: string; action?: string; group_id?: string | null; value?: number | null; unit?: string;
  values?: string[]; metrics?: { label: string; value: string; qualifier: string }[]
}[]; initial_state: InteractiveState }
export type InteractivePreview = { element: Element; state: InteractiveState; visible_ids: string[]; powerpoint_interactive: false; executes_imported_html: false; transient: true; limitations: string[] }
export type OfficeInteractivePayload = { version: 1; title: string; template: InteractiveTemplate; source: string; groups: { id: string; label: string }[]; dimensions: string[]; items: { id: string; label: string; group_id?: string | null }[]; initial_state: InteractiveState; colors: Record<string, string>; font_family: string; views: { state: InteractiveState; element: Element; hotspots?: { item_id: string; x: number; y: number; width: number; height: number }[]; controls_frame?: Frame }[] }
export type PowerpointInteractiveOptions = { runtime_url: string; catalog: { kind: 'file_system'; location: string } }
export type PowerpointInteractiveExport = { base64: string; filename: string; manifest: string; addin_id: string; components: number; powerpoint_playback_verified: false; requires_addin_installation: true; requires_https_runtime: true; warnings: { slide_id: string; element_id: string; warning: { code: string; message: string } }[]; limitations: string[] }
export type JavascriptLabKind = 'simulator' | 'network' | 'priority' | 'playback' | 'comparison' | 'quiz' | 'explorer' | 'canvas'
export type JavascriptLabSelection = { slide_id: string; element_id: string; kind: JavascriptLabKind }
export type CopilotInteractiveExport = { base64: string; filename: string; catalog_id: 'fa000000210'; store_type: 'sdxcatalog'; components: number; javascript_lab_components: number; experimental: true; public_authoring_api_verified: false; powerpoint_playback_verified: false; warnings: PowerpointInteractiveExport['warnings']; limitations: string[] }
export type PartData =
  | { kind: 'interactive'; spec: InteractiveSpec }
  | { kind: 'comparison_panels'; panels: ComparisonPanel[]; transition?: boolean }
  | { kind: 'icon_cards'; cards: IconCard[]; columns?: number | null; numbered?: boolean; body_size?: number | null; message?: PartMessage | null }
  | { kind: 'icon_rows'; rows: IconRow[]; boxed?: boolean; body_size?: number | null; message?: PartMessage | null }
  | { kind: 'shift_rows'; from_label?: string; to_label?: string; rows: ShiftRow[]; accent?: string | null; body_size?: number | null; message?: PartMessage | null }
  | { kind: 'step_cards'; steps: StepCard[]; step_label?: string; accent?: string | null; body_size?: number | null; message?: PartMessage | null }
  | { kind: 'open_steps'; steps: EditorialStep[]; accent?: string | null }
  | { kind: 'rail_steps'; steps: EditorialStep[]; accent?: string | null; body_size?: number | null }
  | { kind: 'roadmap'; phases: RoadmapPhase[]; accent?: string | null }
  | { kind: 'icon_columns'; items: IconColumn[] }
  | { kind: 'fact_columns'; items: FactColumn[]; columns?: number | null; accent?: string | null; body_size?: number | null }
  | { kind: 'image_columns'; items: ImageColumn[] }
  | { kind: 'agenda'; items: AgendaItem[]; accent?: string | null; body_size?: number | null }
  | { kind: 'screenshot_callouts'; image: GraphIcon; callouts: Callout[]; detail_views?: boolean; accent?: string | null; body_size?: number | null; message?: PartMessage | null }
  | { kind: 'kpi_cards'; cards: KpiCard[]; columns?: number | null; message?: PartMessage | null }
  | { kind: 'bullet_graphs'; rows: BulletRow[]; message?: PartMessage | null }
  | { kind: 'variance'; rows: VarianceRow[]; unit?: string; plan_label?: string; actual_label?: string; variance_label?: string; total_label?: string; lower_is_better?: boolean; message?: PartMessage | null }
  | { kind: 'harvey_matrix'; columns: string[]; rows: HarveyRow[]; legend?: string[]; message?: PartMessage | null }
  | { kind: 'heatmap'; columns: string[]; rows: HeatmapRow[]; unit?: string; midpoint?: number | null; lower_is_better?: boolean; message?: PartMessage | null }
  | { kind: 'raci'; roles: string[]; tasks: RaciTask[]; legend?: string[]; message?: PartMessage | null }
  | { kind: 'risk_matrix'; risks: Risk[]; likelihood_label?: string; impact_label?: string; zone_labels?: string[]; message?: PartMessage | null }
  | { kind: 'pareto'; items: ParetoItem[]; value_label?: string; cumulative_label?: string; threshold?: number | null; message?: PartMessage | null }
  | { kind: 'control_chart'; labels: string[]; values: number[]; series_label?: string; center?: number | null; upper?: number | null; lower?: number | null; message?: PartMessage | null }
  | { kind: 'fishbone'; effect: string; categories: FishboneCategory[]; message?: PartMessage | null }
  | { kind: 'swimlane'; lanes: string[]; steps: SwimlaneStep[]; flows: SwimlaneFlow[] }
  | { kind: 'sequence'; participants: SequenceParticipant[]; messages: SequenceMessage[] }
  | { kind: 'schedule'; start?: string; end?: string; scale?: 'week' | 'month' | 'quarter' | null; today?: string; tasks: ScheduleTask[]; milestones?: ScheduleMilestone[]; legend?: boolean | null; words?: { planned?: string; active?: string; done?: string; late?: string; today?: string; milestones?: string } | null }
  | { kind: 'milestones'; events: MilestoneEvent[]; spacing?: 'equal' | 'proportional' }
  | { kind: 'checks'; columns: { label: string; highlight?: boolean }[]; rows: CheckRow[]; corner_label?: string; legend?: boolean | null; note?: string; words?: { yes?: string; partial?: string; no?: string; na?: string } | null }
  | { kind: 'quadrant'; x_axis: QuadrantAxis; y_axis: QuadrantAxis; quadrants?: string[]; highlight?: 'top_left' | 'top_right' | 'bottom_left' | 'bottom_right' | null; items: QuadrantItem[] }
  | { kind: 'swot'; panels: SwotPanel[]; columns?: string[]; rows?: string[] }
  | { kind: 'pros_cons'; pros: string[]; cons: string[]; pros_label?: string; cons_label?: string; verdict?: string }
  | { kind: 'checklist'; items: ChecklistItem[]; legend?: boolean | null; words?: { done?: string; open?: string; blocked?: string; na?: string; owner?: string; due?: string } | null }
  | { kind: 'stack'; layers: StackLayer[]; side?: StackPillar | null }
  | { kind: 'org_chart'; nodes: OrgNode[] }
  | { kind: 'code'; code: string; language?: string; caption?: string; style?: 'code' | 'terminal'; line_numbers?: boolean; highlight?: { from: number; to: number }[]; callouts?: { line: number; text: string }[] }
  | { kind: 'sankey'; nodes: SankeyNode[]; links: SankeyLink[]; unit?: string; message?: PartMessage | null }
  | { kind: 'journey'; stages: string[]; rows: JourneyRow[]; emotions?: number[]; emotion_label?: string; emotion_notes?: string[]; highlight?: number | null; message?: PartMessage | null }
  | { kind: 'architecture'; system: string; elements: ArchitectureElement[]; relations: ArchitectureRelation[] }
  | { kind: 'chart'; categories: string[]; series: { name: string; values: number[] }[]; x_axis?: string; y_axis?: string }
  | { kind: 'items'; items: PartItem[]; center?: string }
  | { kind: 'tree'; nodes: { id: string; label: string; parent?: string | null }[] }
  | { kind: 'network'; nodes: PartItem[]; edges: { from: number; to: number; label?: string }[] }
  | { kind: 'matrix'; corner_label?: string; rows: string[]; columns: string[]; cells: string[][] }
  | { kind: 'groups'; groups: { label: string; items: string[] }[] }
  | { kind: 'timeline'; periods: string[]; tasks: { label: string; start: number; end: number; progress?: number }[] }
  | { kind: 'waterfall'; steps: { label: string; value: number; total?: boolean }[]; unit?: string }
  | { kind: 'map'; points: { label: string; longitude: number; latitude: number; value?: number | null }[] }
  | { kind: 'diagram'; graph: GraphSpec }
export type PartLayout = Frame & { show_title?: boolean; fit?: 'stretch' | 'contain' }
export type PartSpec = { version: 1; preset: string; title: string; subtitle?: string; data: PartData; layout?: PartLayout | null }
/** `boxes` marks a preset whose boxes look like the cards of the deck's design (`PartLook`), `signals` one that says by a color which values are good and which are bad, and `centered` one whose words stand in the middle of their boxes. */
export type PartPreset = { id: string; category: string; category_name: string; name: string; family: 'Charts' | 'Diagrams'; example: PartSpec; recommended?: boolean; specialized?: boolean; boxes?: boolean; signals?: boolean; centered?: boolean; use_when?: string; avoid_when?: string; keywords?: string[] }
/** A part the catalog lists outside its presets: `diagram/custom`, the managed graph, found by what it shows (`keywords`) rather than by a fixed layout. `part_catalog` with a `query` or `preset_id` returns it first. */
export type RelatedPart = PartPreset & { keywords: string[]; see: string[] }
export type PartCatalog = { version: 1; presets: PartPreset[]; related?: RelatedPart[]; schema: unknown; style: string; default_bounds: Omit<Bounds, 'id'> }
export type LayoutSlotKind = 'visual' | 'thumbnail' | 'panel' | 'card' | 'text' | 'statement' | 'band' | 'tile' | 'label' | 'marker'
export type LayoutPattern = { id: string; family: string; name: string; ratio: string; relationships: string[]; use_when: string; avoid_when: string; parts: string[]; fallback: string | null; full_page: boolean; message_band: boolean; count: { min: number; max: number; default: number } | null }
export type LayoutPatternCatalog = { version: 1; canvas_default: { width: number; height: number }; tokens: Record<string, unknown>; guidance: string[]; patterns: (LayoutPattern & { slots: { id: string; kind: LayoutSlotKind; optional?: true }[] })[] }
/** `design` is the design of the deck that the slide belongs to. With it, `capacity` says what `compose_slide` accepts on a cover, section, statement, quotation or closing slide of that deck; without it, what it accepts in every design of AISlide. */
export type LayoutPatternRequest = { pattern_id: string; canvas?: { width: number; height: number }; body?: Frame; design?: Design; options?: { mirror?: boolean; message_band?: boolean; lead?: boolean; reference_band?: boolean; count?: number; body_size?: number; part?: string; part_title?: boolean } }
export type PartAspectProfile = { layout: 'canvas' | 'native'; canvas: [number, number]; sensitivity: 'free' | 'tolerant' | 'strict'; encoding: 'none' | 'area' | 'count' | 'geography'; markers: number; tolerance: number | null; reasons: string[] }
export type PartFitAdvice = { distortion: number; fit: 'stretch' | 'contain' | 'native'; area_used: number; tolerance: number | null }
export type LayoutPatternRanking = { version: 1; part: PartAspectProfile; canvas: { width: number; height: number }; patterns: { pattern_id: string; name: string; slot: string; frame: Frame; fit: PartFitAdvice['fit']; distortion: number; area_used: number; slot_share: number }[] }
export type LayoutSlot = { id: string; kind: LayoutSlotKind; optional?: true; frame: Frame; accepts: string[]; min: { width: number; height: number }; fits: boolean; capacity: { font_size: number; padding: number; cjk_chars_per_line: number; lines: number } | null; part_fit: PartFitAdvice | null }
export type LayoutPatternResolution = { version: 1; pattern: LayoutPattern; canvas: { width: number; height: number }; body: Frame; options: { mirror: boolean; message_band: boolean; lead: boolean; reference_band: boolean; count: number | null; body_size: number }; gaps: Record<'tight' | 'peer' | 'support' | 'contrast', number>; slots: LayoutSlot[]; fits: boolean; issues: string[]; fallback: string | null; part: PartAspectProfile | null }
/** How guided creation finished the text of a part, so that `update_part` draws a changed specification with the text sizes of the deck. */
export type PartTextFinish = { kind: 'preset' } | { kind: 'event_talk' } | { kind: 'authored'; body_floor: number; line_spacing: number; paragraph_spacing: number; font_family?: string }
/** How the boxes of a part look: like the cards of a design (`card.surface` and `card.radius` of `design_tokens`). */
export type PartLook = { surface: DesignTokens['card']['surface']; radius?: number }
/** `look` is missing where the preset has none of the marks `boxes`, `signals` and `centered` (`PartPreset`): such a part looks alike in every design. */
export type PartInstance = { slide_id: string; element_id: string; spec: PartSpec; render_sha256: string; native_sha256?: string | null; stale: boolean; text_finish?: PartTextFinish; text_up_to?: number; look?: PartLook; scaled?: PartScale }
/** How many times as large as its definition draws it a part is on a page of another size, and the hash of what it looks like there. */
export type PartScale = { across: number; down: number; render_sha256: string }

export type AuthoringProfile = 'consulting-decision' | 'technical-explainer' | 'event-talk' | 'status-report'
export type GuidedEvidence = { id: string; kind: 'source' | 'assumption' | 'unknown'; reference: string; statement: string; /** What the source line at the foot of a slide that cites this evidence shows instead of `reference`: one line of 1-60 Unicode scalars. */ label?: string | null }
export type ClauseSupport = { clause: string; body_paths: string[]; evidence_ids: string[] }
export type NumberEvidence = { path: string; value: Scalar; evidence_id: string }
export type DecisionIssue = { id: string; question: string; requested_decision: string; criterion: string; owner: string; due: string; evidence_ids: string[]; analysis_slide_ids: string[] }
export type GuidedAuthoring = { context?: 'reading' | 'projection' | null; density?: 'comfortable' | 'compact' | null; spacing?: 'standard' | 'relaxed' | null; body_font_min?: number | null; headline_font_size?: number | null; font_family?: string | null; headline_style?: 'sentence' | 'keyword' | null; slide_limit?: number | null; ledger_notes?: 'full' | 'summary' | 'none' | null }
export type GuidedSlide = { id: string; section: string; headline: string; sentence_form: 'causal' | 'conditional' | 'contrast' | 'causal-focus' | 'evaluation' | 'proposal' | 'explanation' | 'comparison' | 'outcome'; pattern_id: string; question: string; parent_message: string; transition: string; parallel_basis: string; part?: PartSpec | null; support: ClauseSupport[]; numbers?: NumberEvidence[]; speaker_notes?: string | null }
export type GuidedInput = { version: 1; profile_id: AuthoringProfile; title: string; audience: string; purpose: string; governing_message: string; language: 'en' | 'ja'; brand_color?: string | null; authoring?: GuidedAuthoring | null; evidence: GuidedEvidence[]; issues?: DecisionIssue[]; slides: GuidedSlide[] }
export type GuidedRecord = { version: 1; input: Omit<GuidedInput, 'slides'> & { slides: Omit<GuidedSlide, 'speaker_notes'>[] } }
/**
 * One problem (or, among `warnings`, one notice) found while compiling a slide of the input. `PART_TEXT_OVERFLOW` and `PART_MISSING_GLYPHS` come from the part
 * alone at its fixed size; `LAYOUT_TEXT_OVERFLOW` and `LAYOUT_MISSING_GLYPHS` from the layout check of the finished slide; `PART_INVALID` means the part could not be
 * drawn (a diagram node or group outside the canvas, a line rule, comparison panels with unequal item counts); `SLIDE_INVALID` another problem of the slide.
 * Warnings are `SOURCE_LINE_SHORTENED` and `SMALL_TEXT`, and for a `diagram/custom` part the graph findings about the finished slide: `GRAPH_LABEL_OVERLAP`,
 * `GRAPH_LABEL_BORDER_OVERLAP`, `GRAPH_EDGE_LABEL_WRAPPED`, `GRAPH_NODE_LABEL_SHRINK_LIMIT`, `GRAPH_NODE_LABEL_SHRUNK` and `GRAPH_NODE_DETAIL_SHRUNK` (a text
 * drawn smaller than it asks for) and `GRAPH_NODE_PADDING`, with `path` at the edge label, the node or its font size.
 */
export type GuidedDiagnostic = { code: 'PART_TEXT_OVERFLOW' | 'PART_MISSING_GLYPHS' | 'LAYOUT_TEXT_OVERFLOW' | 'LAYOUT_MISSING_GLYPHS' | 'PART_INVALID' | 'SLIDE_INVALID' | 'SOURCE_LINE_SHORTENED' | 'SMALL_TEXT' | 'GRAPH_LABEL_OVERLAP' | 'GRAPH_LABEL_BORDER_OVERLAP' | 'GRAPH_EDGE_LABEL_WRAPPED' | 'GRAPH_NODE_LABEL_SHRINK_LIMIT' | 'GRAPH_NODE_LABEL_SHRUNK' | 'GRAPH_NODE_DETAIL_SHRUNK' | 'GRAPH_NODE_PADDING'; slide_id: string; preset?: string; /** JSON Pointer into the slide's part, as in support.body_paths. */ path?: string; /** The text the slide draws itself, when that is the text: `section`, `headline`, `source` (the source line) or `page` (the page number). */ field?: 'section' | 'headline' | 'source' | 'page'; /** For the source line, the evidence it lists: the references to shorten, or to give a `label`. */ evidence_ids?: string[]; message: string; measured_px?: number; available_px?: number }
/** `diagnostics` is the structured form of the slide problems among `issues`; it is absent when there are none. `warnings` lists what does not stop creation; it is absent when there is nothing to say, and lists at most 200, with `warnings_omitted` counting the rest. `expression` is the mix of part presets across the input's slides, for review. */
export type GuidedReview = { ready: boolean; issues: string[]; diagnostics?: GuidedDiagnostic[]; warnings?: GuidedDiagnostic[]; warnings_omitted?: number; expression?: DeckComposition; review_required: string[]; semantic_truth_verified: false; office_visual_parity: false }
export type BestPracticeGuide = { version: 1; profile_id: AuthoringProfile; title: string; language: 'en'; markdown: string; patterns: { id: string; name: string; purpose: string; capability: 'native-template' | 'composition-required' | 'guidance-only'; rule: string }[]; input_schema: unknown; automatic_patterns: string[]; semantic_truth_verified: false; limits: { slides: number; maximum_slides: number; evidence: number; issues: number; speaker_notes_scalars: number; slide_notes_scalars: number; guided_record_bytes: number }; creation: string }
export type BestPracticeProfiles = { version: 1; profiles: { id: AuthoringProfile; title: string; language: 'en'; default_primary: string }[] }
export type ProposalLanguage = 'ja' | 'en'
export type ProposalGoal = 'decision' | 'explanation' | 'training' | 'status' | 'talk'
export type ProposalDelivery = 'live' | 'read_alone' | 'hands_on' | 'recorded'
export type ProposalRelation = 'peers' | 'sequence' | 'handoff' | 'comparison' | 'change' | 'hierarchy' | 'layers' | 'architecture' | 'concept' | 'cycle' | 'cause' | 'timeline' | 'magnitude' | 'trend' | 'composition' | 'facts' | 'risks' | 'roles' | 'image' | 'statement'
export type ProposalPoint = { id: string; label: string; relation?: ProposalRelation; items?: number; evidence?: 'source' | 'assumption' | 'unknown'; quantities?: boolean; image?: boolean }
export type ProposalExclusions = { visuals?: boolean; diagrams?: boolean; charts?: boolean; icons?: boolean; images?: boolean }
export type ProposalBrief = { version: 1; instruction: string; language: ProposalLanguage; goal?: ProposalGoal; audience?: string; purpose?: string; delivery?: ProposalDelivery; minutes?: number; slide_count?: number; points?: ProposalPoint[]; keep_order?: boolean; exclusions?: ProposalExclusions }
export type ProposalSelection = { outline_id: string; visuals?: Record<string, string>; omit?: string[]; confirmed_by_user: boolean }
export type ProposalNeedStatus = 'provided' | 'to_supply' | 'to_confirm' | 'assumption' | 'unknown' | 'missing'
export type ProposalNeed = { item: string; status: ProposalNeedStatus; note?: string }
export type ProposalCandidate = { kind: 'part' | 'template' | 'text'; preset?: string; name: string; reason: string; holds?: [number, number]; needs: string }
/** `withheld` lists candidates the brief rules out, each with the reason. `split` is set when no candidate holds the items of the point on one slide: it is the number of slides the primary one needs, and `acceptProposal` refuses the point undivided. */
export type ProposalVisual = { primary: ProposalCandidate; alternatives?: Omit<ProposalCandidate, 'holds' | 'needs'>[]; withheld?: { preset?: string; name: string; reason: string }[]; split?: number; note?: string }
export type ProposalPointProposal = { id: string; label: string; relation?: ProposalRelation; role: string; question: string; visual?: ProposalVisual; information: ProposalNeed[] }
export type ProposalSuggestedSlide = { slot: string; role: string; section: string; question: string; relation?: ProposalRelation; visual: ProposalVisual; information: ProposalNeed[] }
/** `overlaps_point` is set on a suggested slide when `keep_order` holds a point with the relation of this slot elsewhere: the two may cover the same ground. */
export type ProposalOutlineSlide = { id: string; origin: 'point' | 'suggested' | 'placeholder'; optional: boolean; slot?: string; point_id?: string; section: string; role?: string; information?: ProposalNeed[]; overlaps_point?: string }
export type ProposalOutline = { id: string; name: string; summary: string; use_when: string; recommended: boolean; recommended_because?: string; slides: ProposalOutlineSlide[]; left_out_for_length?: { slot: string; section: string }[]; over_length_by?: number; under_length_by?: number }
export type ProposalQuestion = { id: string; for: 'user' | 'author'; blocking: boolean; question: string; why: string; point_ids?: string[]; options?: { value: string; label: string }[] }
export type ProposalProfile = { id: AuthoringProfile; reason: string; exact: boolean }
export type ProposalBudget = { basis: 'slide_count' | 'minutes_rule_of_thumb' | 'content'; target?: number; range?: [number, number]; guided_slide_limit: number; note: string }
export type PresentationProposal = { version: 1; status: 'needs_input' | 'ready_for_choice'; brief_hash: string; language: ProposalLanguage; goal?: ProposalGoal; profile?: ProposalProfile; budget: ProposalBudget; points: ProposalPointProposal[]; suggested: ProposalSuggestedSlide[]; outlines: ProposalOutline[]; information: ProposalNeed[]; questions: ProposalQuestion[]; next_steps: string[]; note: string; model_inference: false; classification_verified: false; facts_verified: false }
export type PlannedVisual = { kind: 'part' | 'template' | 'text'; preset?: string; name: string; choice: 'recommended' | 'alternative' | 'other'; reason?: string; needs?: string }
export type PlannedSlide = { id: string; origin: 'point' | 'suggested'; slot?: string; role: string; section: string; question: string; point_id?: string; label?: string; visual: PlannedVisual; information: ProposalNeed[] }
export type PresentationPlan = { version: 1; plan_hash: string; brief_hash: string; instruction: string; language: ProposalLanguage; goal: ProposalGoal; profile: ProposalProfile; outline_id: string; outline_name: string; slides: PlannedSlide[]; omitted?: string[]; inputs: Record<string, PartSpec>; information: ProposalNeed[]; open_items: { scope: string; item: string; status: ProposalNeedStatus; handling: string }[]; authoring: { context: 'reading' | 'projection' }; build: string[]; confirmed_by_user: true; note: string; model_inference: false; classification_verified: false; facts_verified: false }
/** `planned_slides` counts every slide of the plan. `missing` lists planned slides with a part or a decision table that the input lacks; planned text-led pages that it lacks are expected and listed in `added_after_creation`. */
export type ProposalAlignment = { plan_hash: string; aligned: boolean; planned_slides: number; supplied_slides: number; missing?: string[]; unplanned?: string[]; duplicated?: string[]; added_after_creation?: string[]; order_changed: boolean; differences?: { scope: string; field: 'visual' | 'profile' | 'language'; planned: string; supplied: string }[]; note: string; model_inference: false; classification_verified: false; facts_verified: false }
type ProposalText = { ja: string; en: string }
export type ProposalGuide = { version: 1; summary: string; workflow: string[]; goals: { id: ProposalGoal; description: ProposalText; profile_id: AuthoringProfile; outlines: { id: string; name: ProposalText; use_when: ProposalText }[] }[]; deliveries: { id: ProposalDelivery; description: ProposalText }[]; relations: { id: ProposalRelation; description: ProposalText; visuals: string[] }[]; exclusions: (keyof ProposalExclusions)[]; limits: { points: number; instruction_characters: number; guided_slides: number }; brief_schema: unknown; selection_schema: unknown; note: string; model_inference: false; classification_verified: false; facts_verified: false }

export type GraphNodeKind = 'rectangle' | 'rounded_rectangle' | 'ellipse' | 'diamond' | 'cylinder' | 'cloud'
export type GraphPresentation = 'card' | 'icon'
export type GraphPort = 'auto' | 'top' | 'left' | 'bottom' | 'right'
export type GraphRoute = 'straight' | 'elbow' | 'manual'
/** The picture of an icon. Icons by name and asset handles are forms of the MCP server, which puts this picture in their place. */
export type GraphIcon = { base64: string; mime_type: 'image/png' | 'image/jpeg'; alt?: string; /** Marks the picture decorative (alt must be empty); parts record it each time they are drawn. */ decorative?: boolean }
export type GraphTextAlign = 'left' | 'center' | 'right'
export type GraphLabelFit = 'wrap' | 'shrink'
export type GraphDetailFit = 'wrap' | 'shrink'
export type GraphNode = { id: string; label: string; label_fit?: GraphLabelFit; detail?: string | null; detail_font_size?: number | null; detail_fit?: GraphDetailFit; text_align?: GraphTextAlign | null; heading_bold?: boolean; kind?: GraphNodeKind; presentation?: GraphPresentation; x: number; y: number; width?: number; height?: number; fill?: string; stroke?: string; color?: string; font_size?: number; group?: string | null; icon?: GraphIcon | null }
export type GraphLabelPlacement = { position: number; side?: 'above' | 'below'; offset?: number; /** The label wraps in this width (16-1152). */ width?: number; on_overlap?: 'warn' | 'error' }
export type GraphBadge = { number: number; position?: number; size?: number; font_size?: number; fill?: string; color?: string }
export type GraphEdge = { id: string; source: string; target: string; source_port?: GraphPort; target_port?: GraphPort; label?: string; route?: GraphRoute; /** Where an elbow between two opposite sides bends, as a share of its way (0-1); the middle by default. */ bend?: number | null; color?: string; arrow?: boolean; start_arrow?: boolean; dashed?: boolean; stroke_width?: number | null; label_color?: string | null; label_font_size?: number | null; source_offset?: number | null; target_offset?: number | null; waypoints?: [number, number][]; label_placement?: GraphLabelPlacement | null; badge?: GraphBadge | null }
export type GraphGroup = { id: string; label: string; x: number; y: number; width: number; height: number; fill?: string; stroke?: string; parent?: string | null; icon?: GraphIcon | null; padding?: number | null; header_height?: number | null; header_font_size?: number | null; header_color?: string | null }
export type GraphSpec = { version: 1; title: string; subtitle?: string; show_title?: boolean; nodes: GraphNode[]; edges?: GraphEdge[]; groups?: GraphGroup[]; /** Set by `layout_graph` and by the operation `arrange`. */ arranged?: boolean }
export type GraphDirection = 'right' | 'down'
/** What is left out of `width`, `height` and `font_size` is chosen by the arrangement; a grid takes 176, 80 and 18. */
export type GraphLayoutNode = Omit<GraphNode, 'x' | 'y' | 'group'> & { group?: string }
/** The frame follows from the nodes that name the group, and from the groups inside it (at most four deep). */
export type GraphLayoutGroup = Omit<GraphGroup, 'x' | 'y' | 'width' | 'height'>
/** Arranged along the edges: to the right or down (`direction`), whichever leaves the larger text. `columns` gives a plain grid in input order instead. */
export type GraphLayoutInput = Omit<GraphSpec, 'nodes' | 'groups' | 'arranged'> & { nodes: GraphLayoutNode[]; groups?: GraphLayoutGroup[]; direction?: GraphDirection; columns?: number }
export type GraphFinding = { code: string; severity: 'warning' | 'info'; graph_id: string; entity_id: string; element_ids: string[]; bounds: [number, number, number, number]; message: string; slide_id?: string; lines?: number; font_size?: number }
export type GraphDiagnostics = { status: 'complete' | 'partial' | 'unavailable'; findings: GraphFinding[] }
export type GraphDiagnosticsSnapshot = GraphDiagnostics & { revision: number; hash: string }
/** At most 256 warnings. `partial` means that there were more: `omitted` counts those after the first 256. */
export type RenderWarningsSnapshot = { revision: number; hash: string; status: 'complete' | 'partial' | 'unavailable'; warnings: StaticExport['warnings']; omitted?: number }
/** One remove_elements operation: the IDs it named, plus the group children and attached connectors removed with them (document order). */
export type RemovedElements = { slide_id: string; requested: string[]; cascaded: string[] }
export type RemovedElementsSnapshot = { revision: number; hash: string; status: 'complete' | 'unavailable'; removed: RemovedElements[] }
export type DroppedReview = { slide_id: string; part_id: string; element_id: string; kind: 'table_headers' | 'accessibility'; reason: string }
export type DroppedReviewSnapshot = { revision: number; hash: string; status: 'complete' | 'unavailable'; dropped: DroppedReview[] }
export type GraphCreation = { element: Element; diagnostics: GraphDiagnostics }
export type GraphAlignment = 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom'
export type GraphOperation =
  | { op: 'put_node'; node: GraphNode }
  | { op: 'put_edge'; edge: GraphEdge }
  | { op: 'put_group'; group: GraphGroup }
  | { op: 'move'; ids: string[]; dx: number; dy: number }
  | { op: 'remove'; ids: string[] }
  | { op: 'align'; ids: string[]; alignment: GraphAlignment }
  | { op: 'layout'; columns: number }
  /** Places the whole graph anew along its edges. Nodes keep their sizes, words and colors. */
  | { op: 'arrange'; direction?: GraphDirection }
export type GraphCatalog = { version: 1; shapes: GraphNodeKind[]; ports: GraphPort[]; routes: GraphRoute[]; limits: { nodes: number; edges: number; groups: number; group_depth?: number; rendered_elements: number; waypoints_per_edge?: number }; canvas: { width: number; height: number; content_top: number; content_top_without_title?: number }; node_text?: { detail_max_length: number; detail_font_size_min: number; detail_font_size_max: number; heading_bold_default: boolean; text_align: string[]; [name: string]: unknown }; edge_layout?: { position: string; label_side: string; offset: string; offset_shapes: GraphNodeKind[]; manual: string; move: string; [name: string]: unknown }; schema: unknown; operation_schema: unknown; examples: { id: string; name: string; spec: GraphSpec }[] }

export type SearchOptions = { query: string; case_sensitive?: boolean; whole_word?: boolean; include_notes?: boolean; include_masters?: boolean; max_matches?: number }
/**
 * A photo that comes with AISlide. `photo:<name>` stands for it as the `base64` of a picture, with `mime_type: 'image/jpeg'`, wherever a request takes one;
 * the deck then holds the picture itself. A name never gets another picture, `focus` or `shows`.
 */
export type PresetPhoto = {
  name: string; group: 'business' | 'general'
  subject: { en: string; ja: string }
  /** What is to be seen. */
  shows: { en: string; ja: string }
  mood: 'calm' | 'warm' | 'serious' | 'lively'
  /** How light it is and how warm its colors are, such as `light neutral`. */
  tone: string
  /** The point that stays in view on a cover, section, statement, quote or closing slide where the caller names none. */
  focus: [number, number]
  /** The side with room for words. */
  calm: 'left' | 'right' | 'top' | 'none'
  people: boolean
  author: string; source: string
  /** Where the license can be looked up: a snapshot of the page, a review of it, or that the author gave the file to this project. */
  evidence: string
  original_sha256: string; sha256: string
}
export type PresetPhotoCatalog = { version: 1; origin: string; license: string; license_url: string; photos: PresetPhoto[] }
export type ArchitectureIconProviderId = 'azure' | 'aws' | 'gcp'
export type ArchitectureIconArchive = { id: string; url: string; sha256: string; bytes: number }
export type ArchitectureIconProvider = { id: ArchitectureIconProviderId; name: string; terms_url: string; notice: string; archives: ArchitectureIconArchive[] }
export type ArchitectureIconSource = { archive_id: string; entry: string; sha256: string }
export type ArchitectureIconEntry = { id: string; provider: ArchitectureIconProviderId; name: string; kind: string; categories: string[]; aliases: string[]; source: ArchitectureIconSource; png_sha256: string; png_bytes: number; width: number; height: number }
export type ArchitectureIconCatalog = { version: 1; release: string; configured: boolean; message: string; providers: ArchitectureIconProvider[]; icons: ArchitectureIconEntry[] }
export type ArchitectureIconAsset = { id: string; base64: string; mime_type: 'image/png'; alt: string; width: number; height: number }
export type ArchitectureIconAssets = { icons: ArchitectureIconAsset[] }
export type TextMatch = { path: string; start: number; end: number; expected: string; snippet: string }
/** `matches` lists at most `max_matches` matches in document order; `truncated` is true when more exist (raise `max_matches` up to 1024 or narrow the query). */
export type TextSearchResult = { matches: TextMatch[]; truncated: boolean }
export type TextReplaceOptions = { search: SearchOptions; replacement: string; replace_all?: boolean; selected?: TextMatch[] | null }
export type FormatTextInput = { id: string; start: number; end: number; style: RunStyle }
export type ProofingDictionary = { language: string; words: string[]; synonyms?: Record<string, string[]>; translations?: Record<string, Record<string, string>> }
export type DictionaryImport = { language: string; format: 'wordlist' | 'json'; content: string }
export type ProofTextInput = { text: string; language: string; dictionary?: ProofingDictionary | null; term?: string; target_language?: string }
export type TextAssistInput = { task: 'proofread' | 'translate'; text: string; language: string; target_language?: string | null }
export type TextAssistCandidate = { text: string; source_sha256: string }
export type TextAssistance = { candidate: TextAssistCandidate; provenance: { mode: 'model'; model: string; remote: false; source_sha256: string; elapsed_ms: number; verified: false; attempts: 1 } }
export type ApplyTextAssistInput = { id: string; expected_text: string; candidate: TextAssistCandidate }
export type SegmentationStatus = { configured: boolean; model: 'u2netp'; sha256: string; runtime: string; remote: false; tensor_budget_bytes: number; message: string }
export type SegmentedImage = { image: EditedImage; provenance: { mode: 'model'; model: 'u2netp'; model_sha256: string; source_sha256: string; runtime: string; remote: false; elapsed_ms: number; planned_tensor_bytes: number; verified: false } }
export type ProofIssue = { word: string; start: number; end: number; suggestions: string[] }
export type ProofResult = { language: string; sample_dictionary: boolean; complete_dictionary: false; issues: ProofIssue[]; synonyms: string[]; translation: string | null }
export type PaintEffects = Pick<VisualStyle, 'shadow' | 'glow' | 'soft_edge' | 'reflection'>
export type SurfaceStyle = { fill: string; stroke: string | null; stroke_width: number | null; opacity: number | null; gradient: Gradient | null }
export type SurfacePatch = { fill?: string; stroke?: string; stroke_width?: number; opacity?: number | null; gradient?: Gradient | null }
export type EffectsPatch = PaintEffects
export type TextFormatSnapshot = { run: Omit<RunStyle, 'highlight' | 'language' | 'alternative_language'>; paragraph: RichParagraph & { runs: [] }; vertical: 'top' | 'middle' | 'bottom'; surface?: SurfaceStyle | null; effects?: PaintEffects | null; text_warp?: TextWarp | null }
export type FormatSnapshot = TextFormatSnapshot
  | { kind: 'filled'; surface: SurfaceStyle; effects: PaintEffects }
  | { kind: 'picture'; opacity: number | null; effects: PaintEffects }
  | { kind: 'table'; font_size: number; rows: number; columns: number; cells: NonNullable<TableFormat['cells']> }
  | { kind: 'chart'; colors: string[]; legend: ChartOptions['legend']; data_labels: ChartOptions['data_labels']; axis_formats: [string | null, string | null, string | null]; style?: ChartOptions['style'] }
export type SlidePixelSample = { x: number; y: number; color: string; rgba: [number, number, number, number]; warnings: StaticExport['warnings']; office_parity_verified: false }
export type CopyFormatInput = { id: string; paragraph_index?: number; run_index?: number }
export type ApplyFormatInput = { ids: string[]; style: FormatSnapshot }
export type FormatTextElementInput = { element: Element; start: number; end: number; style: RunStyle }
export type ReplaceElementTextInput = { element: Element; text: string }
export type SetTableCellTextInput = { element: Element; row: number; column: number; text: string }
export type EditVectorInput = { element: Element; path: VectorPath }
export type ReplaceTextContentInput = { id: string; text: string }
export type UpdateParagraphsInput = { id: string; paragraphs: RichParagraph[] }
export type CanvasResizeInput = { width: number; height: number; mode: 'scale' | 'keep' }
export type TemplateKind = 'potx' | 'thmx'
export type TemplateImportOptions = { include_sample_slides?: boolean; layout_ids?: string[]; layout_names?: string[]; master_ids?: string[]; master_names?: string[]; strip_sections?: boolean; strip_transitions?: boolean; strip_animations?: boolean; source_sha256?: string | null }
export type TemplateInput = { kind: TemplateKind; base64: string; options?: TemplateImportOptions }
/** A part's own `p:transition`: `kind` is the effect element's local name (`fade`, `push`, `vortex`, ...) or `none`; `extended` marks PowerPoint 2010+ effects; `sound` is present when the transition starts or stops a sound. */
export type TemplateTransition = { kind: string; extended: boolean; speed?: string; duration_ms?: number; advance_after_ms?: number; sound?: 'start' | 'stop' }
/** Image parts a part references: distinct internal parts and their uncompressed bytes (external references make template inspection reject the file, so none are counted). */
export type TemplateImages = { count: number; bytes: number }
export type TemplateMasterInfo = { id: string; name: string; transition: TemplateTransition | null; animations: boolean; images: TemplateImages }
/** `transition` is the layout's own; `effective_transition` is what a slide on it inherits (the layout's, else its master's), `null` when neither sets one. `images.with_master` counts shared parts once. */
export type TemplateLayoutInfo = { id: string; name: string; master_id: string; transition: TemplateTransition | null; animations: boolean; effective_transition: { transition: TemplateTransition; source: { scope: 'layout' | 'master'; id: string } } | null; images: TemplateImages & { with_master: TemplateImages } }
export type TemplateSampleSlides = { count: number; with_transition: number; with_animations: number }
/** What `import_template` with the same options retains and removes, from a dry run on the same bytes. */
export type TemplateImportPreview = { masters: TemplateMasterInfo[]; layouts: TemplateLayoutInfo[]; template_images: TemplateImages; sample_slides: TemplateSampleSlides; removed: { transitions: number; animations: number } }
export type TemplateInspection = { source_sha256: string; masters: TemplateMasterInfo[]; layouts: TemplateLayoutInfo[]; sample_slide_count: number; sample_slides: TemplateSampleSlides; template_images: TemplateImages; has_sections: boolean; has_custom_shows: boolean; theme_fonts: ThemeFontReport[]; import?: TemplateImportPreview; limits: { masters: number; layouts: number; sample_slides: number; selected_masters: number; selected_layouts: number }; warnings: string[]; office_visual_parity: false }
export type TemplateExport = { base64: string; filename: 'template.potx' | 'template.thmx' }
export type ImageOutputFormat = { kind: 'png' } | { kind: 'jpeg'; quality: number; matte?: [number, number, number] | null }
export type ImageEditParams = { brightness?: number; contrast?: number; saturation?: number; grayscale?: boolean; background_key?: { color: [number, number, number]; tolerance: number } | null; resize_longest_side?: number | null; format?: ImageOutputFormat }
export type ImageEditInput = { base64: string; mime_type: 'image/png' | 'image/jpeg'; params: ImageEditParams }
export type EditedImage = { base64: string; mime_type: 'image/png' | 'image/jpeg'; width: number; height: number }
export type ApplyImageEditInput = { id: string; image: EditedImage }
export type TableOperation =
  | { op: 'update_format'; format: TableFormat }
  | { op: 'replace_format'; format: TableFormat }
  | { op: 'set_cell_style'; row: number; column: number; style: TableCellStyle }
  | { op: 'replace_cell_style'; row: number; column: number; style: TableCellStyle }
  | { op: 'set_cell_text'; row: number; column: number; text: string }
  | { op: 'merge'; region: TableMerge }
  | { op: 'split'; row: number; column: number }
  | { op: 'insert_row' | 'insert_column'; index: number; values: string[] }
  | { op: 'remove_row' | 'remove_column'; index: number }
export type EditTableInput = { id: string; operations: TableOperation[] }
export type SelectionOperation =
  | { op: 'translate'; ids: string[]; dx: number; dy: number }
  | { op: 'resize'; ids: string[]; x: number; y: number; width: number; height: number }
  | { op: 'align'; ids: string[]; alignment: 'left' | 'center' | 'right' | 'top' | 'middle' | 'bottom'; relative_to: 'selection' | 'page' }
  | { op: 'distribute'; ids: string[]; axis: 'horizontal' | 'vertical'; relative_to: 'selection' | 'page' }
  | { op: 'group'; ids: string[]; group_id: string }
  | { op: 'ungroup'; ids: string[] }
  | { op: 'copy' | 'cut'; ids: string[]; format: 'keep_source_formatting' }
  | { op: 'paste'; id_prefix: string; dx: number; dy: number }
export type ClipboardSource = { id: string; hash: string; origin_sha256?: string | null }
export type ElementBundle = { version: 1; format: 'keep_source_formatting'; source_slide_id: string; source_theme: Theme; elements: Element[]; source_document?: ClipboardSource | null }
export type SelectionEffects = { affected_ids: string[]; added_ids: string[]; removed_ids: string[]; reparented_ids: string[]; id_map: Record<string, string>; metadata_review_required: boolean; native_validation_required: boolean; raw_native_preserved: boolean; warnings: string[] }
export type SelectionEditResult = { document: AislideDocument; clipboard: ElementBundle | null; effects: SelectionEffects; changes: string[] }
export type ReviewCapabilities = { field_kinds: KnownFieldKind[]; field_reference_date: string; native_field_refresh: boolean; comments: string; authenticated_authors: false; modern_powerpoint_threads: boolean; reading_order_changes_z_order: true; complete_personal_data_detection: false; wcag_certified: false; clean_copy: string; limitations: string[] }
export type VisualAuthoringCapabilities = { preview_pages: number; preview_max_dimension: number; preview_encoded_bytes: number; preview_wire_bytes: number; preflight_findings: number; preflight_objects_per_page: number; revision_edits: number; revision_targets_per_edit: number; revision_edit_bytes: number; preview_schema: unknown; preflight_schema: unknown; revision_edit_schema: unknown; office_visual_parity: false; semantic_truth_verified: false }
export type DeliveryCapabilities = { visual_pages: number; output_bytes: number; mcp_response_bytes: number; mcp_max_files_including_manifest: number; options_schema: unknown; notes_opt_in: true; source_report_opt_in: true; multi_file_atomic: false }
export type MasterImportCapabilities = { formats: MasterSourceInput['kind'][]; modes: MasterImportInput['mode'][]; selection_limit: number; masters_limit: number; layouts_limit: number; same_canvas_required: true; append_only: true; automatic_assignment: false; source_fonts_imported: false; unsupported_content: string; office_visual_parity: false }
export type TypedAuthoringCapabilities = { batch_limit: number; element_roots_per_add: number; managed_parts_limit: number; managed_metadata_persisted: true; operations: AuthoringOperation['op'][]; scale_fonts: false; scale_strokes: false; one_undo: true }
export type SlideImportCapabilities = { source: 'authored_document_only'; selected_slides: number; same_canvas: true; design_deduplication: true; office_visual_parity: false }
export type AuthoringCapabilities = { version: 1; operations: string[]; limits: { request_bytes: number; document_bytes: number; operations: number; canvas_min: number; canvas_max: number; search_matches: number; selection_ids: number; table_rows: number; table_columns: number; image_bytes: number; image_dimension: number }; selection_schema: unknown; search_schema: unknown; replace_schema: unknown; charts: ChartCapability[]; templates: TemplateKind[]; office_visual_parity: false; raw_clipboard_xml: false; limitations: string[]; review: ReviewCapabilities; geometry: GeometryCapabilities; visual_authoring: VisualAuthoringCapabilities; delivery: DeliveryCapabilities; master_import: MasterImportCapabilities; typed_authoring: TypedAuthoringCapabilities; slide_import: SlideImportCapabilities; capacity_profiles?: { default: string } & Record<'legacy' | 'standard' | 'large', Record<string, number>>; font_limits?: { faces: number; face_bytes: number; total_bytes: number; collections: boolean; variable_fonts: boolean; subsetting: boolean }; local_ai?: { [name: string]: unknown }; visual_default?: { [name: string]: unknown } }