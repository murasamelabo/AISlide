import type { AislideDocument, DataMapping, DataReport, Deck, Design, Element, ObjectCatalog, ObjectKind, PatchOperation, PresentationExport, Report, SourceBinding, SourceDocument, SourceInput, Theme } from './types'
import type { Master, Slide, SlideLayout } from './types'
import type { PartCatalog, PartSpec, GraphCatalog, GraphIcon, GraphSpec, GraphOperation, GraphCreation, GraphDiagnosticsSnapshot, SlideOperation, ElementOperation, AssetInput, DesignPreset } from './types'
import type { AuthoringProfile, BestPracticeGuide, BestPracticeProfiles, GuidedInput, GuidedReview } from './types'
import type { ProposalGuide, ProposalBrief, ProposalSelection, PresentationProposal, PresentationPlan, ProposalAlignment } from './types'
import type { RecipeCatalog, RecipeIntent, RecipeSelection, RecipeRecommendationReport, RecipePreview, RecipeApplyOptions, ComponentProfile, ComponentStyles } from './types'
import type { DesignPresetId, GenerationInput, GenerationProvenance, Issue, PartInstance, Setup } from './types'
import type { ArchitectureIconCatalog, ArchitectureIconAssets } from './types'
import type { MasterSourceInput, MasterSourceInspection, MasterImportInput, MasterImportPreview } from './types'
import type { AuthoringOperation, Frame, Crop, ConnectorSettings, PictureInput, RunStyle, ShapeAdjustment, SlideImportInput } from './types'
import type { AuthoringCapabilities, SearchOptions, TextSearchResult, TextReplaceOptions, FormatTextInput, ReplaceTextContentInput, UpdateParagraphsInput, CanvasResizeInput, TemplateKind, TemplateInput, TemplateExport, ImageEditInput, EditedImage, ApplyImageEditInput, EditTableInput, SelectionOperation, ElementBundle, SelectionEditResult } from './types'
export * from './types'
import type { FormatTextElementInput, ReplaceElementTextInput, CommentInput, ModernCommentOperation, ModernCommentStatus, TableHeaders, ElementAccessibility, ReadingOrderResult, AccessibilityReport, DocumentInspection, CleanCopyOptions, CleanCopyExport } from './types'
import type { SetTableCellTextInput, EditVectorInput, CombineShapesInput } from './types'
import type { EmbedFontInput, FontInfo, FontInspection, NativeFontInspection } from './types'
import type { DictionaryImport, ProofingDictionary, ProofTextInput, ProofResult, FormatSnapshot, CopyFormatInput, ApplyFormatInput } from './types'
import type { TextAssistInput, TextAssistance, ApplyTextAssistInput, SegmentedImage, SegmentationStatus, ProviderStatus } from './types'
export type RequestOptions = { signal?: AbortSignal; capacityProfile?: CapacityProfile }
export type CapacityProfile = 'legacy' | 'standard' | 'large'
export type SessionRecovery = { format: 'aislide.session'; version: 4; capacity_profile: CapacityProfile; document: AislideDocument; past: import('./types').UndoReceipt[]; future: import('./types').UndoReceipt[]; history_boundary: 'history_limit' | null }
export type CapacityLimits = Readonly<{ slides: number; elements_per_slide: number; elements_total: number; group_depth: number; document_bytes: number; request_bytes: number; archive_bytes: number; image_encoded_bytes: number; unique_images: number; raster_work_bytes: number; json_nodes: number; json_depth: number }>
export const CAPACITY_PROFILES: Readonly<Record<CapacityProfile, CapacityLimits>>
export const FONT_LIMITS: Readonly<{ face_bytes: number; total_bytes: number; faces: number }>
export function encodeCoreRequest(request: unknown): string
/** The encoded request with its UTF-8 length, which the encoder has counted for the capacity limit. */
export function encodeSizedCoreRequest(request: unknown): { payload: string; bytes: number }
/** The colors of the default theme of the core, for a deck without a design and for a color that a theme lacks. */
export const defaultThemeColors: Readonly<Record<string, string>>
/** The WCAG contrast of two colors, each of six hexadecimal digits: from 1 to 21. */
export function contrastRatio(first: string, second: string): number
/** What a slide is drawn with. Colors stay as the document has them, so `background` may name one of the theme. */
export type SlideDesign = { layout?: SlideLayout; master?: Master; theme?: Theme; background?: string }
/** The layout, master and theme that the core draws a slide with, and the background that the slide shows. A slide that names no layout of the design, and no slide, has the first one. */
export function slideDesign(design: Design | null | undefined, slide: Pick<Slide, 'layout_id' | 'background' | 'inherit_background'>): SlideDesign & { background: string }
export function slideDesign(design: Design | null | undefined, slide: Pick<Slide, 'layout_id'> | null | undefined): SlideDesign
/** A value that is read and never changed, to any depth. */
export type DeepReadonly<T> = T extends (infer Item)[] ? readonly DeepReadonly<Item>[] : T extends object ? { readonly [Key in keyof T]: DeepReadonly<T[Key]> } : T
/** copyResults: false makes a method that changes the document resolve to the session's own document (DocumentSession.view) instead of a copy; the caller must not change it. */
export type SessionOptions = Pick<RequestOptions, 'capacityProfile'> & { copyResults?: boolean }
import type { StaticExportOptions, StaticExport, VerifiedRecoveryDocument, PreviewOptions, PresentationPreview, PreflightOptions, PreflightReport, RevisionEdit, RevisionPreview, DeliveryOptions, PreparedDelivery } from './types'
export type TransactionOptions = RequestOptions & { expectedRevision?: number }
export type AuthoringOptions = TransactionOptions & { expectedHash?: string }
export type RecipePreviewOptions = RequestOptions & { maxDimension?: number }
export type SessionSummary = {
  document_id: string; revision: number; hash: string; title: string; width: number; height: number; slide_count: number
  capacity_profile: CapacityProfile; can_undo: boolean; can_redo: boolean; busy: boolean; next_offset: number | null
  /** `open_comments` counts the threads that are active, without their replies. */
  slides: { id: string; title: string; element_count: number; has_notes: boolean; open_comments: number }[]
  masters: { id: string; name: string }[]
  layouts: { id: string; name: string; master_id: string; source_id?: string }[]
  slide_id?: string; element_count?: number
  elements?: { id: string; type: Element['type']; parent_id: string | null; frame: Frame; text_preview?: string; text_truncated?: boolean; child_count?: number }[]
  /** The comments of the slide `slideId`, each thread before its replies; `offset` and `limit` page them as they page the elements. */
  comment_count?: number
  comments?: { id: string; format: 'modern' | 'legacy'; parent_id: string | null; author: string; status: ModernCommentStatus; text_preview?: string; text_truncated?: boolean }[]
}
/** A new report as a session, and what the compiler has to say about it. */
export type CreatedReport = { session: DocumentSession; issues: Issue[] }
export type AssignLayoutOptions = TransactionOptions & { preserveFreeform?: boolean }
export type ReplaceOptions = TransactionOptions & { sources?: SourceDocument[]; bindings?: SourceBinding[]; report?: Report | null; parts?: PartInstance[] }
export type CoreTransport = <T>(request: unknown, options?: RequestOptions) => Promise<T>
/** `page` is the size of the page that the object is for, 1280 x 720 px by default. A session makes its objects for its own page. */
export type ObjectInput = { id: string; kind: ObjectKind; preset?: string; rows?: number; columns?: number; page?: { width: number; height: number } }
export class AislideClient {
  constructor(transport: CoreTransport, options?: SessionOptions)
  request<T>(request: unknown, options?: RequestOptions): Promise<T>
  /** Current core schemas and limits; does not certify Office rendering. */
  authoringCapabilities(options?: RequestOptions): Promise<AuthoringCapabilities>
  previewInteractive(input: { id: string; spec: PartSpec; state?: import('./types').InteractiveState; theme?: Theme }, options?: RequestOptions): Promise<import('./types').InteractivePreview>
  compileInteractive(input: { id: string; spec: PartSpec; theme?: Theme }, options?: RequestOptions): Promise<import('./types').OfficeInteractivePayload>
  powerpointAddinManifest(runtimeUrl: string, options?: RequestOptions): Promise<{ manifest: string; addin_id: string }>
  computeChartPresentation(input: import('./types').ChartData, options?: RequestOptions): Promise<import('./types').ChartPresentation>
  renderElementPreview(element: Extract<Element, { type: 'chart' | 'text' | 'shape' }>, theme?: Theme, options?: RequestOptions): Promise<import('./types').ElementPreview>
  textAssist(input: TextAssistInput, options?: RequestOptions): Promise<TextAssistance>
  segmentationStatus(options?: RequestOptions): Promise<SegmentationStatus>
  segmentImage(input: Pick<ImageEditInput, 'base64' | 'mime_type'>, options?: RequestOptions): Promise<SegmentedImage>
  importProofingDictionary(input: DictionaryImport, options?: RequestOptions): Promise<ProofingDictionary>
  proofText(input: ProofTextInput, options?: RequestOptions): Promise<ProofResult>
  inspectFont(base64: string, options?: RequestOptions): Promise<FontInfo>
  inspectPptxFonts(base64: string, options?: RequestOptions): Promise<NativeFontInspection>
  inspectMasterSource(input: MasterSourceInput, options?: RequestOptions): Promise<MasterSourceInspection>
  capacityProfiles(options?: RequestOptions): Promise<{ default: CapacityProfile; legacy: CapacityLimits; standard: CapacityLimits; large: CapacityLimits }>
  verifySessionRecovery(envelope: SessionRecovery, options?: RequestOptions): Promise<SessionRecovery>
  recoverSession(envelope: SessionRecovery, options?: RequestOptions): Promise<DocumentSession>
  verifyRecovery(document: AislideDocument, options?: RequestOptions): Promise<VerifiedRecoveryDocument>
  recoverPresentation(document: AislideDocument, options?: RequestOptions): Promise<DocumentSession>
  formatTextElement(input: FormatTextElementInput, options?: RequestOptions): Promise<Element>
  replaceElementText(input: ReplaceElementTextInput, options?: RequestOptions): Promise<Element>
  setTableCellText(input: SetTableCellTextInput, options?: RequestOptions): Promise<Element>
  editVector(input: EditVectorInput, options?: RequestOptions): Promise<Element>
  /** Literal search. Paths are relative to Deck; offsets are Unicode scalars, end exclusive. */
  searchText(deck: Deck, input: SearchOptions, options?: RequestOptions): Promise<TextSearchResult>
  /** Pure local image preparation. Use session.applyImageEdit separately to mutate a picture. */
  editImage(input: ImageEditInput, options?: RequestOptions): Promise<EditedImage>
  /** Reads the package's transitions, animations, images and theme fonts; with `options` it also reports (as `import`) what `importTemplate` with the same options would retain and remove. */
  inspectTemplate(input: { kind: 'potx'; base64: string; options?: import('./types').TemplateImportOptions }, options?: RequestOptions): Promise<import('./types').TemplateInspection>
  /** Explicit POTX/THMX factory returning a new revision-zero document, never modifying another session. Its `importWarnings` name what the document shows otherwise than the file. */
  importTemplate(id: string, input: TemplateInput, options?: RequestOptions): Promise<DocumentSession>
  ingest(input: SourceInput, options?: RequestOptions): Promise<SourceDocument>
  dataReport(source: SourceDocument, mapping: DataMapping, options?: RequestOptions): Promise<DataReport>
  designDefaults(options?: RequestOptions): Promise<Design>
  designCapabilities(options?: RequestOptions): Promise<import('./types').DesignCapabilities>
  designPresets(options?: RequestOptions): Promise<DesignPreset[]>
  /** The photos that come with AISlide. `photo:<name>` as the `base64` of a picture stands for one. */
  presetPhotos(options?: RequestOptions): Promise<import('./types').PresetPhotoCatalog>
  /** Frames, spacing, type scale and color roles derived from the deck design; not persisted. */
  designTokens(deck: Deck, options?: RequestOptions): Promise<import('./types').DesignTokens>
  componentStyles(deck: Deck, profile: ComponentProfile, options?: RequestOptions): Promise<ComponentStyles>
  objectCatalog(options?: RequestOptions): Promise<ObjectCatalog>
  partCatalog(options?: RequestOptions): Promise<PartCatalog>
  recipeCatalog(options?: RequestOptions): Promise<RecipeCatalog>
  recommendRecipes(intent: RecipeIntent, options?: RequestOptions): Promise<RecipeRecommendationReport>
  layoutPatterns(options?: RequestOptions): Promise<import('./types').LayoutPatternCatalog>
  resolveLayoutPattern(input: import('./types').LayoutPatternRequest, options?: RequestOptions): Promise<import('./types').LayoutPatternResolution>
  rankLayoutPatterns(input: { part: string; canvas?: { width: number; height: number }; part_title?: boolean }, options?: RequestOptions): Promise<import('./types').LayoutPatternRanking>
  partAspect(spec: PartSpec, options?: RequestOptions): Promise<import('./types').PartAspectProfile>
  bestPracticeProfiles(options?: RequestOptions): Promise<BestPracticeProfiles>
  bestPracticeGuide(profileId: AuthoringProfile, options?: RequestOptions): Promise<BestPracticeGuide>
  validateGuidedPresentation(input: GuidedInput, options?: RequestOptions): Promise<GuidedReview>
  createGuidedPresentation(id: string, input: GuidedInput, options?: RequestOptions): Promise<{ session: DocumentSession; validation: GuidedReview; profile_id: AuthoringProfile; model_inference: false }>
  proposalGuide(options?: RequestOptions): Promise<ProposalGuide>
  proposePresentation(brief: ProposalBrief, options?: RequestOptions): Promise<PresentationProposal>
  acceptProposal(brief: ProposalBrief, selection: ProposalSelection, options?: RequestOptions): Promise<PresentationPlan>
  proposalAlignment(brief: ProposalBrief, selection: ProposalSelection, input: GuidedInput, options?: RequestOptions): Promise<ProposalAlignment>
  graphCatalog(options?: RequestOptions): Promise<GraphCatalog>
  architectureIcons(options?: RequestOptions): Promise<ArchitectureIconCatalog>
  architectureIconAssets(ids: string[], options?: RequestOptions): Promise<ArchitectureIconAssets>
  createGraphIcon(input: Pick<AssetInput, 'base64' | 'mime_type'> & { alt?: string }, options?: RequestOptions): Promise<GraphIcon>
  createGraph(input: { id: string; spec: GraphSpec; theme?: Theme; include_diagnostics: true }, options?: RequestOptions): Promise<GraphCreation>
  createGraph(input: { id: string; spec: GraphSpec; theme?: Theme; include_diagnostics?: false }, options?: RequestOptions): Promise<Element>
  createGraph(input: { id: string; spec: GraphSpec; theme?: Theme; include_diagnostics?: boolean }, options?: RequestOptions): Promise<Element | GraphCreation>
  /** `arrange` places the nodes for a deck with this `theme` and for the frame `layout` of the diagram. Without them it leaves room for the text of every design. */
  transformGraph(spec: GraphSpec, operations: GraphOperation[], options?: RequestOptions & { theme?: Theme; layout?: import('./types').PartLayout }): Promise<GraphSpec>
  /** With the `theme` of the deck the text is measured in its font. Without it there is room for the text of every design. */
  layoutGraph(input: import('./types').GraphLayoutInput, options?: RequestOptions & { theme?: Theme }): Promise<GraphSpec>
  /** Without `look`, boxes look as in a deck without a design preset. */
  createPart(input: { id: string; spec: PartSpec; theme?: Theme; look?: import('./types').PartLook }, options?: RequestOptions): Promise<Element>
  createObject(input: ObjectInput, options?: RequestOptions): Promise<Element>
  createAsset(input: AssetInput, options?: RequestOptions): Promise<Element>
  createPresentation(id: string, title?: string, options?: RequestOptions & { /** The preset `none` is the plain design, for a page that is recreated exactly. */ setup?: Omit<Setup, 'design_preset'> & { design_preset?: DesignPresetId | 'none' } }): Promise<DocumentSession>
  /** A new presentation from an outline. The texts are measured in the theme and the font of `setup`. */
  createReport(id: string, report: Report, options?: RequestOptions & { setup?: Setup }): Promise<CreatedReport>
  /** The same from cells of an ingested source, to which its values stay linked. */
  createDataReport(id: string, source: SourceDocument, mapping: DataMapping, options?: RequestOptions & { setup?: Setup }): Promise<CreatedReport>
  /** The same from the configured model. Its content is unverified. */
  generateReport(id: string, input: GenerationInput, options?: RequestOptions): Promise<CreatedReport & { provenance: GenerationProvenance }>
  openPresentation(id: string, base64: string, options?: RequestOptions): Promise<{ session: DocumentSession; warnings: string[]; format: 'open_xml_pptx' }>
  /** `parts` are the diagram definitions of a compiled report, so that its diagrams can be changed as a whole. */
  createDocument(input: { id: string; deck: Deck; sources?: SourceDocument[]; bindings?: SourceBinding[]; report?: Report | null; parts?: import('./types').PartInstance[] }, options?: RequestOptions): Promise<DocumentSession>
}
export class DocumentSession {
  constructor(transport: CoreTransport, document: AislideDocument, options?: SessionOptions)
  static recover(transport: CoreTransport, envelope: SessionRecovery, options?: RequestOptions & { copyResults?: boolean }): Promise<DocumentSession>
  readonly capacityProfile: CapacityProfile
  readonly recoveryEnvelope: SessionRecovery
  readonly historyBoundary: 'history_limit' | null
  setCapacityProfile(profile: CapacityProfile, options?: RequestOptions): Promise<AislideDocument>
  /** A copy of the document, which the caller may change. */
  readonly document: AislideDocument
  /** The document as the session holds it, not a copy: read it or hand it on to the core, never change it. A later change of the session leaves it as it is. */
  readonly view: DeepReadonly<AislideDocument>
  readonly revision: number
  /** The content hash of the current document, read without copying the document. */
  readonly hash: string
  /** The number of slides of the current document, read without copying the document. */
  readonly slideCount: number
  readonly canUndo: boolean
  readonly canRedo: boolean
  readonly busy: boolean
  readonly fieldWarnings: string[]
  /** What `importTemplate` said of the file that this session was made from. Empty for every other session; `openPresentation` returns its warnings beside the session. */
  readonly importWarnings: string[]
  readonly graphDiagnostics: GraphDiagnosticsSnapshot | null
  /** Set by the latest accepted operation only: null unless the core had something to say of it, such as the texts for which another design or theme has too little room. */
  readonly renderWarnings: import('./types').RenderWarningsSnapshot | null
  /** Set by the latest accepted operation only: null unless remove_elements removed something. Lists group children and attached connectors removed in addition to the requested IDs. */
  readonly removedElements: import('./types').RemovedElementsSnapshot | null
  /** Set by the latest accepted operation only: null unless regenerating a part dropped child review settings (table_headers or accessibility) whose targets are no longer drawn. */
  readonly droppedReview: import('./types').DroppedReviewSnapshot | null
  getSummary(options?: { offset?: number; limit?: number; slideId?: string }): SessionSummary
  transact(operations: PatchOperation[], options?: TransactionOptions): Promise<AislideDocument>
  /** 1..128 typed operations, one core transaction and Undo per changed batch. Prefer add_part/add_graph for regenerable metadata; add_elements is unmanaged. add_graph accepts layout here only; update_graph retains its existing PartLayout. Core capacity and 128 total metadata entries still apply. */
  applyOperations(operations: AuthoringOperation[], options?: AuthoringOptions): Promise<AislideDocument>
  addElements(slideId: string, elements: Element[], options?: AuthoringOptions): Promise<AislideDocument>
  /** Geometry only; group child geometry and absolute table tracks scale, fonts and strokes do not. */
  setFrames(slideId: string, frames: { id: string; frame: Frame }[], options?: AuthoringOptions): Promise<AislideDocument>
  /** Partial overlay; retains unspecified run and paragraph styles, unlike applyFormat's format-painter semantics. */
  setTextStyle(slideId: string, input: { ids: string[]; style: RunStyle }, options?: AuthoringOptions): Promise<AislideDocument>
  setTextPadding(slideId: string, input: { ids: string[]; padding: import('./types').TextPadding | null }, options?: AuthoringOptions): Promise<AislideDocument>
  setRichText(slideId: string, input: { id: string; paragraphs: import('./types').RichParagraph[] }, options?: AuthoringOptions): Promise<AislideDocument>
  composeSlide(slideId: string, input: { id: string; spec: import('./types').CompositionSpec }, options?: AuthoringOptions): Promise<AislideDocument>
  setSlideBackground(slideId: string, color: string, options?: AuthoringOptions): Promise<AislideDocument>
  /** Replaces connector settings; omitted start/end/routing clear them. Visual properties remain unchanged. */
  setConnector(slideId: string, input: { id: string; connector: ConnectorSettings; frame?: Frame | null }, options?: AuthoringOptions): Promise<AislideDocument>
  setPictureCrop(slideId: string, input: { id: string; crop: Crop }, options?: AuthoringOptions): Promise<AislideDocument>
  setHyperlink(slideId: string, input: { id: string; link: string | null }, options?: AuthoringOptions): Promise<AislideDocument>
  setShapeAdjustment(slideId: string, input: { id: string; adjustment: ShapeAdjustment }, options?: AuthoringOptions): Promise<AislideDocument>
  addPicture(slideId: string, input: PictureInput, options?: AuthoringOptions): Promise<AislideDocument>
  updateChart(slideId: string, input: { id: string; kind?: import('./types').ChartKind | null; categories?: string[] | null; series?: import('./types').ChartSeries[] | null; options?: import('./types').ChartOptions | null; replace_options?: boolean | null; frame?: Frame | null }, options?: AuthoringOptions): Promise<AislideDocument>
  /** Removes top-level elements. Group children and connectors attached to a removed element go with them; read the full list from removedElements. */
  removeElements(slideId: string, ids: string[], options?: AuthoringOptions): Promise<AislideDocument>
  /** Imports selected authored source slides with matching canvas in one Undo. Native source documents fail closed. */
  importSlides(source: AislideDocument, input: SlideImportInput, options?: AuthoringOptions): Promise<AislideDocument>
  replaceDeck(deck: Deck, options?: ReplaceOptions): Promise<AislideDocument>
  /** Changes the report, also in an opened presentation: the slides of its changed sections are made anew, in the design that the deck has by now, or all of them in that of another `designPreset`. The others stay as they are, and so do slides that were added. `slides` tells which is which, `keptEdits` which edits stay on the slides made anew, for the report says the same there as before, and `overwritten` which are replaced; one Undo. The report has the `id` of each section, item and metric that stays, or `remove` names it; one without `id` gets that of the former one which it surely is, listed in `adopted`, and is new elsewhere. Values from cells of a source keep their bindings where the report still has them. Each slide has the ID of its section. */
  updateReport(report: Report, options?: TransactionOptions & { /** Another design, theme or font makes all slides of the report anew. */ designPreset?: string; theme?: Theme; fontFamily?: string; remove?: string[] }): Promise<{ document: AislideDocument; issues: import('./types').Issue[]; slides: import('./types').SlideChanges; overwritten: import('./types').ReportEdit[]; keptEdits: import('./types').ReportEdit[]; adopted: string[] }>
  updateDesign(design: Design, options?: TransactionOptions): Promise<AislideDocument>
  setMasterTheme(masterId: string, theme: Theme | null, options?: TransactionOptions): Promise<AislideDocument>
  setDesignField(field: import('./types').DesignField, options?: TransactionOptions): Promise<AislideDocument>
  applyDesignPreset(presetId: string, options?: TransactionOptions): Promise<AislideDocument>
  applyTheme(theme: Theme, options?: TransactionOptions): Promise<AislideDocument>
  assignLayout(slideId: string, layoutId: string, options?: AssignLayoutOptions): Promise<AislideDocument>
  addObject(slideId: string, input: Omit<ObjectInput, 'page'>, options?: TransactionOptions): Promise<AislideDocument>
  addAsset(slideId: string, input: Omit<AssetInput, 'page'>, options?: TransactionOptions): Promise<AislideDocument>
  editSlides(operations: SlideOperation[], options?: TransactionOptions): Promise<AislideDocument>
  editElements(slideId: string, operations: ElementOperation[], options?: TransactionOptions): Promise<AislideDocument>
  updateNotes(slideId: string, notes: string, options?: TransactionOptions): Promise<AislideDocument>
  updateRichNotes(slideId: string, paragraphs: import('./types').RichParagraph[], options?: TransactionOptions): Promise<AislideDocument>
  updateAuxiliaryDesign(design: import('./types').AuxiliaryDesign, options?: TransactionOptions): Promise<AislideDocument>
  addComment(slideId: string, comment: CommentInput, options?: TransactionOptions): Promise<AislideDocument>
  modernComment(slideId: string, operation: ModernCommentOperation, options?: TransactionOptions): Promise<AislideDocument>
  setTableHeaders(slideId: string, elementId: string, policy: TableHeaders, options?: TransactionOptions): Promise<AislideDocument>
  replyComment(slideId: string, parentId: string, comment: CommentInput, options?: TransactionOptions): Promise<AislideDocument>
  resolveComment(slideId: string, commentId: string, resolved: boolean, options?: TransactionOptions): Promise<AislideDocument>
  removeComment(slideId: string, commentId: string, options?: TransactionOptions): Promise<AislideDocument>
  setAccessibility(slideId: string, elementId: string, metadata: ElementAccessibility | null, options?: TransactionOptions): Promise<AislideDocument>
  setReadingOrder(slideId: string, order: string[], options?: TransactionOptions): Promise<ReadingOrderResult>
  refreshFields(referenceDate: string, options?: TransactionOptions & { referenceTime?: string; locale?: string }): Promise<AislideDocument>
  checkAccessibility(options?: RequestOptions): Promise<AccessibilityReport>
  inspectDocument(options?: RequestOptions): Promise<DocumentInspection>
  exportCleanCopy(input: CleanCopyOptions, options?: RequestOptions): Promise<CleanCopyExport>
  searchText(input: SearchOptions, options?: RequestOptions): Promise<TextSearchResult>
  textAssist(input: TextAssistInput, options?: RequestOptions): Promise<TextAssistance>
  textAiStatus(options?: RequestOptions): Promise<ProviderStatus>
  applyTextAssist(slideId: string, input: ApplyTextAssistInput, options?: TransactionOptions): Promise<AislideDocument>
  importProofingDictionary(input: DictionaryImport, options?: RequestOptions): Promise<ProofingDictionary>
  proofText(input: ProofTextInput, options?: RequestOptions): Promise<ProofResult>
  copyFormat(slideId: string, input: CopyFormatInput, options?: RequestOptions): Promise<FormatSnapshot>
  sampleSlidePixel(slideId: string, x: number, y: number, options?: RequestOptions): Promise<import('./types').SlidePixelSample>
  applyFormat(slideId: string, input: ApplyFormatInput, options?: TransactionOptions): Promise<AislideDocument>
  setProofingLanguage(slideId: string, input: { id: string; language: string }, options?: TransactionOptions): Promise<AislideDocument>
  /** Choose replace_all=true or selected matches exclusively. Checks revision, expected match text and native preservation. */
  replaceText(input: TextReplaceOptions, options?: TransactionOptions): Promise<AislideDocument>
  /** Exact explicit family replacement; does not install fonts or replace theme tokens. */
  replaceFont(from: string, to: string, options?: TransactionOptions): Promise<AislideDocument>
  embedFont(input: EmbedFontInput, options?: TransactionOptions): Promise<AislideDocument>
  setFontUsage(sha256: string, licenseAcknowledged: boolean, options?: TransactionOptions): Promise<AislideDocument>
  listFonts(options?: RequestOptions): Promise<FontInspection>
  /** Apply a rich run style to [start,end) Unicode-scalar offsets in text or shape content. */
  formatText(slideId: string, input: FormatTextInput, options?: TransactionOptions): Promise<AislideDocument>
  replaceTextContent(slideId: string, input: ReplaceTextContentInput, options?: TransactionOptions): Promise<AislideDocument>
  /** Replace rich paragraphs and synchronize plain text. An empty array clears content. */
  updateParagraphs(slideId: string, input: UpdateParagraphsInput, options?: TransactionOptions): Promise<AislideDocument>
  editTable(slideId: string, input: EditTableInput, options?: TransactionOptions): Promise<AislideDocument>
  /** Copy leaves revision/history unchanged. Imported raw-copy and topology changes fail closed. Inspect effects for detached/stale metadata. */
  editSelection(slideId: string, operation: SelectionOperation, options?: TransactionOptions & { clipboard?: ElementBundle | null }): Promise<SelectionEditResult>
  combineShapes(slideId: string, input: CombineShapesInput, options?: TransactionOptions): Promise<SelectionEditResult>
  /** Each dimension is 320..4096. Scale may make part metadata stale; keep rejects out-of-bounds content. */
  resizeCanvas(input: CanvasResizeInput, options?: TransactionOptions): Promise<AislideDocument>
  /** Apply prepared image bytes without hidden processing; preserve frame/crop/alt, remove superseded SVG source. */
  applyImageEdit(slideId: string, input: ApplyImageEditInput, options?: TransactionOptions): Promise<AislideDocument>
  /** Return template bytes without writing a file or changing the document. */
  exportTemplate(kind: TemplateKind, options?: RequestOptions): Promise<TemplateExport>
  previewMasterImport(input: MasterImportInput, options?: TransactionOptions & { expectedHash?: string }): Promise<MasterImportPreview>
  importMasters(input: MasterImportInput, expectedCandidateHash: string, options?: TransactionOptions & { expectedHash?: string }): Promise<AislideDocument>
  previewRecipe(slideId: string, selection: RecipeSelection, options?: RecipePreviewOptions): Promise<RecipePreview>
  applyRecipe(slideId: string, selection: RecipeSelection, options: RequestOptions & RecipeApplyOptions): Promise<AislideDocument>
  exportStatic(input?: StaticExportOptions, options?: RequestOptions): Promise<StaticExport>
  previewPresentation(input?: PreviewOptions, options?: RequestOptions): Promise<PresentationPreview>
  preflightPresentation(input?: PreflightOptions, options?: RequestOptions): Promise<PreflightReport>
  setReferences(input: import('./types').ReferenceOptions, options?: AuthoringOptions): Promise<AislideDocument>
  readonly referencePublication: import('./types').ReferencePublication | null
  prepareDelivery(input?: DeliveryOptions, options?: TransactionOptions & { expectedHash?: string }): Promise<PreparedDelivery>
  previewSlideRevision(slideId: string, edits: RevisionEdit[], options?: TransactionOptions & { expectedHash?: string; maxDimension?: number }): Promise<RevisionPreview>
  applySlideRevision(slideId: string, edits: RevisionEdit[], options: RequestOptions & { expectedRevision: number; expectedHash: string; candidateHash: string }): Promise<AislideDocument>
  addPart(slideId: string, input: { id: string; spec: PartSpec }, options?: TransactionOptions): Promise<AislideDocument>
  updatePart(slideId: string, input: { id: string; spec: PartSpec }, options?: TransactionOptions): Promise<AislideDocument>
  detachPart(slideId: string, input: { id: string }, options?: AuthoringOptions): Promise<AislideDocument>
  addGraph(slideId: string, input: { id: string; spec: GraphSpec }, options?: TransactionOptions): Promise<AislideDocument>
  updateGraph(slideId: string, input: { id: string; spec: GraphSpec }, options?: TransactionOptions): Promise<AislideDocument>
  applyGraph(slideId: string, input: { id: string; operations: GraphOperation[] }, options?: TransactionOptions): Promise<AislideDocument>
  undo(options?: RequestOptions): Promise<AislideDocument>
  redo(options?: RequestOptions): Promise<AislideDocument>
  exportPresentation(options?: RequestOptions): Promise<PresentationExport>
  exportPowerpointInteractive(input: import('./types').PowerpointInteractiveOptions, options?: RequestOptions): Promise<import('./types').PowerpointInteractiveExport>
  exportCopilotInteractive(input: { acknowledged_experimental: true; javascript_labs?: import('./types').JavascriptLabSelection[] }, options?: RequestOptions): Promise<import('./types').CopilotInteractiveExport>
}