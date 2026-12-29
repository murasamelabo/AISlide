# AISlide Studio

**Repository history.** This repository was re-created from the project's earlier public repository, which is no longer public. Only the project's current state was carried over, as a single commit; the earlier commit history and pull requests are not included, and the issues were copied here with new numbers (each copy notes its original number).

A local-first slide editor with an independently implemented Rust PresentationML core, a Tauri desktop application, and headless CLI/MCP access.

**Blank startup, icon categories and master presets.** Studio starts with one empty slide; **New report** explicitly opens the synthetic sample. The full Lucide catalog can be filtered by its 42 official categories together with keywords. **Edit masters and layouts > Browse presets** offers seven original styles with native editable layouts, theme colors, fonts, margins, gutters and content/part regions.

**Status: experimental research prototype.** It covers native editable generation, package-preserving import, source-bound transactions and headless automation. It is not a full PowerPoint replacement or a production release, and its APIs and behavior may change. See the [support matrix](docs/support-matrix.md).

**Current file workflow: one standard, unencrypted Open XML PPTX.** Use **Open PPTX** and **Save PPTX**. There is no other file beside it: the current slide XML is authoritative, and the report, sources, bindings and part definitions are in a standard Custom XML part inside the PPTX.

**Native charts.** The catalog has 24 native chart kinds with embedded workbooks and basic PNG/PDF output for all 24. Histogram Office fixtures retain a deliberate `val`-bin encoding exception: **two known SDK 3.5.1 schema errors per histogram chartEx resource**. These are fixture-specific checks, not full Office parity. See [chart qualification](docs/authoring/chart-ex.md). New charts get a designed look that stays editable: one text size, theme colors, values on the marks where they fit and no legend for a single series. See [the look of new charts](docs/authoring/chart-look.md).

**Parts library: 145 editable presets across 37 categories, including five interactive prototypes.** Enter labels, axes, values, relationships or schedules to create theme-linked native graphics. Frameless lists, horizontal milestone flows, vertical rail flows, categorical roadmaps and open icon/fact/image columns offer non-card expressions. Plans, decisions and structures have presets of their own: a schedule with dates, milestones, a check matrix, a quadrant, SWOT, pros and cons, a checklist, a layer stack, an organization chart and a code panel. Technical briefing parts (icon cards, icon rows, shifts, step cards and agendas) remain available. Specialized business-analysis presets cover KPI cards, bullet graphs, plan-versus-actual variance, Harvey balls, heatmaps, RACI and risk matrices, Pareto and control charts, fishbone, swimlane, Sankey, customer journey and C4 container views; they are opt-in and never replace a category's default variant. See [list selection guidance](docs/authoring/README.md#choose-a-list-composition) and the [sample generator](tools/parts-demo.mjs). Run `node tools/briefing-demo.mjs <new-output-directory> --editorial` for a synthetic before/after comparison of the six non-card parts. These are deterministic design presets, not AI-generated artwork.

**Filled process diagrams and evidence-led MCP authoring.** Horizontal/vertical flows, trees and cycles now use stage panels, hierarchy blocks and segmented arrows with safe label areas. Four English best-practice profiles support consulting decisions, technical explanations, event talks and reports. MCP can retrieve guides, validate an evidence-linked outline and create a new editable presentation without inventing values or calling a model. The consulting guide retains 48 patterns with honest implementation status; dedicated summary/closing templates supplement the existing parts. See [guided authoring and complete input examples](docs/authoring/README.md).

**Proposal mode: plan a new deck with the user before it is built.** An assistant writes a brief from the instruction, and the shared core proposes two or three outlines, a visual for each point with alternatives and with the candidates it holds back and why, the information each slide needs and the questions still to ask. The user's choice becomes a plan that the deck is created from: a choice that the brief rules out is refused with what to change, and a guided input is compared with the plan. The mode is opt-in for MCP (`--proposal-mode on` or `set_proposal_mode`): while it is on, the tools that start a new deck ask for a plan first. They check that a plan exists, not that the deck follows it. Proposals come from fixed rule tables over the brief. No model is called, and no fact, number or source is verified. See [planning with the user](docs/authoring/README.md#plan-with-the-user-first) and the [contract](docs/api.md#proposal-mode).

**Review mode (experimental): comment on the rendered slides.** With `--review-mode on`, MCP opens a page on 127.0.0.1 that shows each slide as the core renders it and outlines the element under the pointer. The user comments on an element, a point, a whole slide or the whole deck, then presses Send to AI or asks in the conversation; the assistant edits the deck with the usual tools and answers each comment, and the page follows the edits. A comment can carry up to three part presets, chosen from sample pictures drawn from synthetic examples, and asked for candidates, the assistant suggests presets with its reasons. The first request of a comment can also carry up to three images, pasted, dropped, picked or named by the path of a local file, which the assistant sees and can place in the deck. Finish review tells the assistant that the user wants no more changes. Comments stay in the server process and, with `--output-dir`, in a JSON file in the output folder; they never enter the presentation. Nothing in the mode calls a model, and a comment is a request, not a verified fact. See the [contract](docs/api.md#review-mode-experimental).

**Architecture diagrams through Studio, SDK and MCP.** The **Architecture diagram** command opens a six-shape editor with boundaries, movement, resizing, alignment, arrangement along the arrows, grid, straight/right-angle routes and arrowheads. Graphs are native PPTX objects with internal metadata and Undo/Redo. See the [five-slide sample generator](tools/graphs-demo.mjs) and the [graph API](docs/api.md#architecture-graphs).

**Icons inside architecture nodes.** Select a node and use **Choose icon** to add a library icon or supplied SVG/PNG/JPEG beside its label. Change/remove, movement, Undo and single-PPTX reopen share the graph workflow. Graph-specific image preparation caps the longest side at 256px; SVG becomes PNG. Use `node tools/graphs-demo.mjs --icons` for a reproducible synthetic example.

**Studio design is inspired by the Digital Agency Design System (DADS).** Local Noto fonts, blue actions, neutral surfaces, larger controls and keyboard focus are adapted for the editor. Existing slide themes are unchanged. This is not a full DADS compliance or government endorsement claim.

**Workspace commands and asset insertion.** Right-click the canvas, slide thumbnails, layers, objects or graph nodes for relevant actions. Create a blank presentation, insert/duplicate/delete/reorder/rename slides, choose a save filename, and protect unsaved edits when opening or creating a file. **Insert icons** includes all **1,818 icons from Lucide React 1.43.0**, with full-catalog name search, 60-item pages, the existing English/Japanese search tags, and SVG/PNG/JPEG import. Figma **Copy as SVG** can be pasted on the canvas or into the SVG input; the safe inert path subset is retained as SVG with a bounded transparent PNG fallback, not converted into arbitrary editable shapes. Graph icons remain raster-only. See [current workspace operations](docs/support-matrix.md#workspace-operations).

The built-in example remains deterministic and explicitly synthetic. Model generation is a separate operation. Existing PPTX engine code is not used.

Local input materials, task-specific examples and generated deliverables are not included in this repository. Reproducible synthetic examples live in `tools/*-demo.mjs`.

## Run

Prerequisites: Node.js 24+, Rust stable, and the platform dependencies described in the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/). Windows 11 with Microsoft 365 PowerPoint is the initial compatibility target. PowerPoint is optional at runtime.

```sh
npm ci
npm run core:build
npm run dev
```

Open **http://127.0.0.1:4173**. The development-only HTTP adapter launches the same Rust CLI used by MCP. It accepts only same-origin requests on loopback; it is not a deployable web backend. Use another port when occupied, for example `npm run dev --workspace studio -- --host 127.0.0.1 --port 4174`.

### Desktop

```sh
npm run build
npm run tauri:build
```

On Windows, run `apps/studio/src-tauri/target/debug/aislide-studio.exe`. This embeds the frontend and requires no Vite server. It is an unsigned development executable, not an installer. `npm run tauri:dev` runs the native development shell while Vite is running separately.

On Windows ARM64, `tools/cargo.mjs` uses an isolated x64 GNU Rust/LLVM-MinGW toolchain under the ignored `.tools/` directory when present, and otherwise calls Cargo from PATH. Native ARM64/MSVC builds have not been verified. The local toolchain is not part of the application distribution and is not downloaded automatically.

### Windows Setup

Windows setup uses Tauri's NSIS installer. It installs for the current user without requesting administrator access and registers **Start > AISlide > AISlide Studio**. The finish page also offers a desktop shortcut. Uninstalling removes the installer's shortcuts and app registration; it does not delete presentations or unrelated files in the installation folder. Save your work and close AISlide before installing, updating or uninstalling: running instances cause setup to stop rather than terminate the app.

```sh
npm run setup:build
```

The default is a release build. Output is under `apps/studio/src-tauri/target/<Rust-host>/release/bundle/nsis/`. For the locally verified, unsigned development installer, run `npm run setup:build -- --debug --no-sign`; its output uses `debug` instead. To regenerate an installer from that same setup build, use `npm run setup:bundle -- --debug --no-sign`. `--dry-run` prints the commands without building or installing.

Setup builds into a separate directory so the currently running development executable is not overwritten. `CARGO_BUILD_TARGET` and `CARGO_TARGET_DIR` overrides are rejected to avoid bundling a different output. A fresh build needs Rust/platform prerequisites; Tauri downloads and hash-checks NSIS tooling when absent. Setup uses the system WebView2 runtime and can download Microsoft's bootstrapper when needed. This does not enable login-time startup, pin to the taskbar, register PPTX associations, sign the app or publish a release.

`npm run test:setup` checks configuration and build routing without installing. The opt-in `npm run test:setup:installed` installs a randomly named test application, launches its Start Menu link and uninstalls it, using temporary files and its own shortcuts.

### Optional Local Model

The optional qualification setup downloads about 1.1 GB of pinned, hash-verified Qwen2.5-1.5B Q4_K_M weights and an official llama.cpp Windows CPU runtime into ignored `.tools/local-model`. It does not install a system service, change global AI settings, or require cloud credentials. Model quality varies; approved outlines and `schema` mode give this small model a more reliable structure.

```powershell
npm run model:setup
$runtime = Get-ChildItem .tools/local-model/llama-*-bin-win-cpu-*.zip | Select-Object -First 1
Expand-Archive -LiteralPath $runtime.FullName -DestinationPath .tools/local-model/runtime
npm run dev:local-model
```

The final command prints a free loopback Studio URL and owns both servers. Ctrl+C closes them. Do not extract over an existing runtime without checking its version. To run a bounded, GUI-free real-model qualification instead, use `npm run model:qualify`; it generates twelve slides through MCP, checks known synthetic chart values, edits, undoes, exports, and stops its model server.

**What an earlier version saved opens as a presentation.** Presentations stay compatible: every PPTX that opened before opens, also one that an earlier version of AISlide saved. Such a presentation is one like any other then: its slides can be edited, but the diagrams are no longer [parts](docs/api.md#records-of-other-versions) that are drawn again from their definition, and its sources and managed references are not known. A project file (`.aislide.json`) that an earlier version saved beside a `.pptx` is of no use any more: open the `.pptx`. A [local recovery copy](docs/api.md#static-export-and-recovery) of unsaved work stays until you discard it, but only the version that saved it restores it. Scripts that were written for an earlier version may need changes: until the first release, the ways of authoring change without support for the former ones.

## Features

- Twelve-slide synthetic example plus a source-bound report compiler, with cover, metrics, table, columns, statement, chart and process recipes. With a design preset an outline becomes [a whole deck](docs/authoring/report-sections.md) with agenda, dividers, icon cards, timelines, pictures, diagrams, quotations and a closing slide as well.
- Editable rich text/paragraphs and speaker notes, 40 preset shapes, bounded adaptive-curve Boolean operations including fragment, formatted/merged table cells, 24 native chart kinds with embedded XLSX, PNG/JPEG and inert SVG pictures, groups and connectors. Static rendering includes eight default WordArt warps, six SVD-fitted trendline types, forecasts, error bars and bounded axis options; no full 3D, all Excel formats or arbitrary warp adjustments. Histogram retains the documented schema exception.
- Thirty-six part categories with three original layouts each plus three frameless list alternatives, structured data/JSON input, actual previews, metadata updates and Undo/Redo. Native charts retain raw workbook values; diagrams and map outlines remain ordinary grouped shapes, text and connectors.
- Direct canvas editing, multiple selection/move/resize, copy/paste, group/order/visibility/lock controls, alignment/guides, IME-aware drafts and Undo/Redo. Seven-kind object-style painting and a rendered-slide PNG eyedropper supplement text-format painting and supplied-dictionary proofing. Local-only model proofread/translation requires review before one revision-checked Apply/Undo; observed Japanese quality failures require human review. See [local AI editing](docs/authoring/local-ai.md).
- Native master/layout topology editing, owner-specific themes, POTX/THMX, custom canvas dimensions and master/layout/slide number/date/footer fields, including semantic field inheritance after reopen. Rich notes and notes/handout-master editing are bounded; auxiliary-master deletion, native notes-page resizing and handout imposition remain unsupported. Date/time evaluation covers datetime1..13 in en-US, with an explicit clock for datetime8..13. See [master fields and themes](docs/authoring/master-fields-themes.md).
- Safe SVG text and embedded PNG/JPEG plus a bounded EMF/WMF record subset, without external resource fetching. Optional pinned U2NetP CPU foreground segmentation produces alpha, but does not guarantee fine-hair quality; its 768 MiB admission budget is not an RSS hard cap, and in-flight CPU inference is non-preemptible. Weights are not bundled or published. See [local AI setup and rights](docs/authoring/local-ai.md).
- CSV, scalar-table JSON, bounded XLSX, UTF-8 text/Markdown, text PDF, and PNG/JPEG evidence intake. Explicit column/range mapping; optional Windows-local image OCR with word regions.
- Source hashes, exact cell/page locators, attribution and transformations. Changing a bound value invalidates its citation until corrected or explicitly detached.
- Shared revision/hash-checked atomic JSON Patch transactions, bounded Undo/Redo, and a portable JavaScript/TypeScript client.
- Model-generated reports with optional approved outlines, Rust-type-derived JSON Schema, at most one validation repair, cancellation and review before application. A design preset and Japanese/English output language can be selected; preset drafts are composed from layout patterns in that preset's design tokens and rejected, not shrunk, when text does not fit.
- Design tokens derived from the deck design (frames, spacing, type scale, per-script title budgets and theme color roles) drive `compose_slide` pattern mode: statement, quote, metric, label, image, table, chart, card and managed-part blocks fill layout-pattern slots whose heights, text size and spacing follow the content, with master decorations retained and run languages tagged from their script.
- Single-file PPTX opening and saving, with native text/style, theme, master/layout contents, table, picture, chart, group and connector reading. The report, sources and bindings travel inside the PPTX without a scene snapshot or external JSON.
- Part-preserving edits of reopened PPTX files, with explicit rejection of unsupported complex formatting. Supported presentations allow slide and master/layout structural edits within capacity/preservation guards. Native sections/custom slide shows block slide structural editing, and deleting referenced content fails rather than breaking links.
- Static PNG/JPEG and outlined PDF with searchable/selectable English/Japanese Unicode text, real structure tags, alt text and declared table headers. Visible PDF text remains outlines, not editable text; no font programs are redistributed. Direct print uses a PNG-only same-document portal and the user-confirmed system dialog; native Print/Cancel was verified with Cancel only, without submitting a job. Opt-in recovery remains off by default, with both Undo/Redo stacks capped at 30 receipts/4 MiB each and five entries/48 MiB each/100 MiB total. Seven-day expiry runs when the enabled store opens; originals remain untouched. See [static output and recovery](docs/support-matrix.md#static-output-and-recovery).
- Separate local modern GUID-author threads with three states, rich bodies/replies and guarded native edits, alongside legacy comments. Masked PII candidates are manual-review hints, not selectable redaction categories. Explicit table headers, effective-theme/alt checks and selective clean copies do not establish PDF/UA, WCAG, authenticated mentions or a blanket PII-removal guarantee. See [review and comments](docs/authoring/review-phase6.md).
- Exact original bytes on a no-op round trip. A supported patch changes its slide part while preserving untouched entry payloads; edited ZIP containers are not claimed byte-identical.
- Installed-font measurement, overflow/missing-glyph reports and opt-in document-local static TTF/OTF full EOT v1 embedding with fsType checks (eight faces, 12 MiB/face, 24 MiB total, also constrained by the complete document). A real 5.77 MB static Japanese font is qualified in SDK/MCP/Studio; no OS installation, subsetting or Office typography certification. See [font limits](docs/authoring/fonts.md).
- Strict schemas, bounded archives/rasters/PDF streams, unsafe-name/duplicate-entry rejection, and no fetching or execution of imported content.

Use **Sources** for data mapping and source review, **Open PPTX** to open one presentation, and **Validate layout** for font diagnostics. **Review document** > **Design** lists what might make the deck better to look at and easier to follow, separately from the warnings about its layout, and goes to the slide in question; it changes nothing by itself. **Save PPTX** creates a new PPTX with optional internal source metadata and does not overwrite existing files. **Inspect PPTX** remains the independent simple-text inspector. **Report data** accepts structured report JSON, never arbitrary HTML/CSS or executable model output, also in an opened presentation that has one, and makes the slides of changed sections anew in the present design.

Double-click text, a table or a group to edit on the canvas. Ctrl/Cmd+Enter or the check icon commits; Escape cancels outside IME composition. **Insert objects**, **Edit theme**, and **Edit masters and layouts** expose the authoring controls. Reopened PPTX files support bounded native edits while preserving the original package; unsupported changes fail before committing.

Open **Parts library**, choose a category/layout, enter data and select **Insert part**. Select the resulting group and use **Edit part data** to update it. **Save PPTX** retains the metadata internally. Manual or external edits that no longer match it disable semantic replacement without discarding the native objects. Insertion does not rearrange existing slide content; choose space on the slide before inserting.

Open **Architecture diagram**, choose an example or add shapes, and select **Insert graph**. Select the group and use **Edit graph** to reopen it. Canvas, Preview and JSON share Rust validation; invalid JSON retains its draft, and closing without insertion/update leaves the slide unchanged. Property forms provide alternatives to dragging and connecting. Graph-local Undo/Redo is separate from the single document revision created on application. Saving needs only the PPTX. draw.io XML interchange, self-loops, nested boundaries and automatic obstacle avoidance are not supported.

## Headless CLI

After `npm run core:build` the executable is `target/dev-opt/aislide.exe` on Windows, or `target/dev-opt/aislide` on other systems.

```sh
aislide sample
aislide generate input.json new-report.pptx
aislide generate input.json new-report.pptx --design-preset trust
aislide inspect existing.pptx
aislide request
```

`request` reads one JSON document from stdin and writes one JSON result to stdout. Errors go to stderr with a nonzero exit status. `generate` uses atomic, create-new publication and never overwrites the input or an existing destination. It prints the `path`, the number of `slides` and `bytes`, and the `issues` of `compile`, such as content that a layout does not show (`SECTION_FIELD_UNUSED`); read them before you pass the file on. `--design-preset` composes each section in one of the seven design presets instead of the fixed report layout. An `image` takes the bytes of a picture or a [preset photo](docs/api.md#preset-photos) by name, `{"base64":"photo:meeting","mime_type":"image/jpeg","alt":""}`.

The shared JSON API includes `sample`, `compile`, `update_report`, `provider_status`, `generate`, `ingest`, `data_report`, `create_picture`, `create_diagram`, `object_catalog`, `create_object`, `part_catalog`, `create_part`, `insert_part`, `update_part`, `layout_patterns`, `resolve_layout_pattern`, `design_defaults`, `design_tokens`, `update_design`, `apply_theme`, `assign_layout`, `new_document`, `transaction`, `undo_transaction`, `open_presentation`, `export_presentation`, `measure_layout`, `ocr_status`, `export`, `validate`, `inspect`, `roundtrip`, `package_manifest` and `patch_text`. The default `large` profile permits 256 slides, 8192 elements, 32 MiB complete document including immutable origin, 96 MiB JSON wire and 16 MiB archive. Explicit `standard` and `legacy` preserve their prior numeric budgets. Image, source, static-output and recovery budgets remain independent. See [API contracts](docs/api.md).

The CLI `generate` subcommand and low-level JSON `export` perform deterministic structural export. Use the document operations for source-integrity and measured-layout gates. Model inference uses the JSON `generate` operation, not the similarly named CLI subcommand.

Workspace JSON operations also include `create_presentation`, `edit_slides`, `edit_elements` and `create_asset`. Their mutations use the same document revisions and transaction history.

```sh
npm run demo
```

This produces a uniquely named PPTX in `.artifacts/` without overwriting previous results.

## MCP

```sh
node tools/mcp.mjs --output-dir ./output
```

The official MCP SDK exposes stdio tools for model generation, source ingestion/mapping, complete document reads, atomic edits, Undo/Redo, object/part insertion, part metadata updates, master/theme editing, layout assignment, layout measurement and single-PPTX export/reopen. The GUI need not be running. `aislide://report/example` supplies the structured example. VS Code configuration is in [.vscode/mcp.json](.vscode/mcp.json).

Generation creates a new in-memory document and never automatically exports it. Up to eight documents and eight source handles are retained; each document's Undo/Redo history has count and memory caps. Export is disabled without `--output-dir`, accepts a plain filename only, and refuses existing files. No generic filesystem, shell, or network tool is exposed.

Calls that do not depend on each other can be sent together: the server runs the core requests of calls for different decks, of calls that name no deck and of separate validations side by side, as many as `--core-concurrency` says (`auto` by default: half of the processors and four at most; `1` runs one request at a time). Calls for one deck keep their order. `npm run core:build` builds the core with the `dev-opt` profile: on one Windows machine the seven core requests of a twelve-slide guided deck took 827 ms with it instead of 3,044 ms with the plain `dev` build. [Build profile and measured speed](docs/implementation.md#build-profile-and-measured-speed) has the conditions, the other timings and the memory measured for requests that run side by side.

Graph MCP tools are `create_graph`, `layout_graph` and `apply_graph`, and `part_catalog` with `preset_id:"diagram/custom"` describes a graph; `apply_operations` has the operations `add_graph` and `update_graph`, and `get_document` with `slide_id` and `id` reads one graph. Mutations require the current `expected_revision`. `node tools/graphs-demo.mjs` exercises creation, export, reopen, movement and byte-identical Undo through the official MCP SDK in a new artifact directory. See [the graph API](docs/api.md#architecture-graphs).

Workspace MCP tools are `create_presentation`, `edit_slides`, `edit_elements`, `register_assets` and `add_asset`. They share revision checks, input limits, history and the existing output-directory restrictions. SVG is parsed/rasterized locally with `resvg`; bounded safe text and embedded PNG/JPEG are supported. Scripts, external resources and unsupported effects are rejected, never fetched or executed.

`node tools/workspace-demo.mjs` creates a synthetic five-slide qualification in a new `.artifacts/` directory, including SVG icons, independent copied chart workbooks, native slide insertion/deletion/reordering and standalone reopen checks.

### 日本語技術資料と再利用スキル

用途の選択と担当の提示は `slide-planning`、日本語の専門構成は組織・営業・経営・業務推進・学習研究・広報創作の6スキルと `tech-deck-ja`、文言は日英の編集スキル、PPTX実行は `aislide-authoring` が担当します。33用途を7専門担当でカバーし、候補の提示だけなら構成・実行は始めません。[スキルの使い分けと配置表](.github/skills/README.md) に従い、必要な担当と共有参照を同じスコープへ配置します。AISlide MCP の接続は別の前提条件です。このリポジトリでは11スキルとも追加コピー不要です。

日本語の技術解説を作る場合は「`tech-deck-ja` で日本語技術資料を構成し、`aislide-authoring` で AISlide MCP の編集可能な PPTX を新規作成」と明示できます。資料本文は日本語の報告調、例は明示的な架空データです。作成時に日本語フォントと共通レイアウトを決め、管理対象 graphs / parts と承認済み原図を使います。詳細は [日本語技術資料の実行手順](docs/authoring/README.md#japanese-technical-decks) を参照してください。スキル導入によるインストール、既存資料の上書き、公開、デプロイは行いません。

## Reusable Client

[packages/client/index.mjs](packages/client/index.mjs) accepts a transport function, so Node, Studio and Tauri use the same session behavior. The client supplies immutable snapshots, revision-checked edits, inverse receipts, Undo/Redo and intake APIs. Hashes and receipts are integrity/concurrency metadata, not authentication credentials. See [the client guide](packages/client/README.md) for a complete example.

## Model Configuration

Set process environment variables before starting Studio, Vite, or the MCP server. AISlide does not automatically load `.env` files. For a running local OpenAI-compatible server:

```powershell
$env:AISLIDE_AI_BASE_URL = 'http://127.0.0.1:1234/v1'
$env:AISLIDE_AI_MODEL = 'your-installed-model-id'
npm run dev
```

The server must support non-streaming `POST /v1/chat/completions` and return a single JSON report. The path is derived from the configured base URL; the sample port and model name are placeholders, not a bundled server. No model is installed automatically.

| Variable | Behavior |
| --- | --- |
| `AISLIDE_AI_BASE_URL` | Operator-controlled OpenAI-compatible base URL |
| `AISLIDE_AI_MODEL` | Model identifier, required |
| `AISLIDE_AI_API_KEY` | Optional bearer credential, supplied through the local process environment, never chat or document input |
| `AISLIDE_AI_ALLOW_REMOTE` | `1` permits non-loopback HTTPS; otherwise remote endpoints are rejected |
| `AISLIDE_AI_JSON_MODE` | `1` for JSON object mode; `0` for providers without `response_format`; `schema` for compatible JSON Schema servers |
| `AISLIDE_AI_TIMEOUT_SECONDS` | 1-300 seconds; default 120 |

Remote transmission additionally requires per-request `allow_remote: true`, or the Studio consent checkbox. Brief and source text are sent to the displayed endpoint. Endpoint and credential overrides in UI, model output, or MCP arguments are rejected. Redirects, HTTP retries, system proxies, and external relationship fetching are disabled.

Studio leaves the existing deck unchanged until **Apply draft**. Cancellation, malformed output, or provider failure does not replace it. A draft with IDs that are used up in the open presentation, as they mostly are once a slide was removed by hand, opens as a new presentation; Studio asks first about unsaved changes. Model output passes the same report and geometry validation as deterministic input, but facts and citations remain **unverified**. There is no silent sample/template fallback.

`max_repairs` is `0` by default, and `1` in the MCP tool `generate_report`. `1` authorizes one extra model call for a report schema/layout validation error, within the same overall time budget. HTTP errors, refusals and connection failures are not automatically retried. Optional `outline` entries fix the exact titles and layout order. Returned provenance includes the attempt count. Generated content and supplied source text are retained locally in the document/checkpoint when applied or attached; remote consent only controls transmission to the provider.

The core operation `provider_status` (MCP `authoring_capabilities` with `topic:"models"`) reports configuration only, not connectivity or credential validity. For MCP generation, configure the client request timeout longer than the provider budget; the CLI bridge permits up to 310 seconds. A real local Qwen2.5-1.5B run was qualified through MCP; arbitrary cloud providers and broad model quality have not been qualified.

## Testing

```sh
node tools/cargo.mjs test --workspace
npm run test:bridge
npm run test:mcp
npm run test:sdk
npm run test:extraction
npm run test:generation
npm run test:e2e
npm run test:generation:e2e
npm run build
npm run lint
npm run test:native
npm run encoding:check
```

`npm run bench:core` is a measurement, not a gate: it times the core requests of a synthetic twelve-slide guided deck against the built `aislide` binary and prints the median of each. Browser E2E uses installed Microsoft Edge through Playwright. Generation tests use an explicitly synthetic loopback provider fixture, not a real model or paid API. The Windows GitHub Actions workflow runs the core, bridge, MCP, browser and native gates without model credentials. The optional Windows PowerPoint checks operate on disposable copies outside cloud-synchronized folders:

```powershell
./tools/verify-demo.ps1
```

Failed Edge editor tests upload available screenshots, error contexts and Playwright traces as an `edge-e2e-failure-<part>-<run_attempt>` artifact on the failed Verify run, retained for seven days. Artifact collection does not retry or suppress the failing editor gate.

After `npm run tauri:build`, `npm run test:native:e2e` runs direct editing, IME, object insertion, master/theme/layout editing, Undo and the generation workflow in a separately owned Windows desktop WebView using a disposable profile and loopback fixture. It closes the test application and removes its debugging profile afterward. This interactive desktop check is separate from hosted CI.

Optional network/desktop qualifications are deliberately separate: `npm run test:corpus` downloads the pinned public fixture set, `npm run demo:benchmark` fetches attributed World Bank data, `npm run model:qualify` uses the prepared local model, and `tools/verify-powerpoint.ps1` checks Office on disposable copies. None is presented as a credential-free hosted CI result.

The Open XML validator downloads pinned official NuGet packages from Microsoft's public .NET mirror into `.tools/openxml`. It performs schema validation only. The PowerPoint check confirms the generated sample opens, contains native objects and notes, and exports two preview images. It does not establish universal Office compatibility, interactive edit parity, or freedom from every repair/dialog condition.

See [docs/implementation.md](docs/implementation.md) for implementation boundaries.

### AI Guidance and Review Workflows

`issue-guidance.yml` comments an implementation approach on open issues without a linked or issue-numbered branch, then labels them `ai-guidance`. `pr-review.yml` posts an advisory verdict on non-draft PRs without checking out PR code; it never approves or merges. Both use **@murasamelabo's personal Copilot subscription** and change no code.

1. Sign in as `murasamelabo` and confirm the subscription and Copilot CLI/model policies at [Copilot settings](https://github.com/settings/copilot).
2. Create a [fine-grained personal access token](https://github.com/settings/personal-access-tokens/new) with the **account permission `Copilot Requests: read`**. Repository write permissions are not needed for this token.
3. In this repository's **Settings > Secrets and variables > Actions**, register it as **`MURASAMELABO_COPILOT_TOKEN`**. Enter the value only in the secret form, never in chat or source files. The workflows do not fall back to the old `COPILOT_GITHUB_TOKEN` secret.

The workflows pass that secret to the CLI as `COPILOT_GITHUB_TOKEN` and verify that its owner is `murasamelabo` before making Copilot requests. Copilot usage is charged to the token owner's subscription, not inferred from the repository owner or the account running this setup session. The separate built-in `github.token` handles repository reads, issue comments/labels and PR comments; allow GitHub Actions to write to issues and pull requests.

Both workflows explicitly use **GPT 6.1 Sol (`gpt-6.1-sol`)** via the CLI's `--model` option. The repository variable `AI_MODEL` is not used, so an old account's model setting cannot override this selection. Confirm that this model is enabled for `murasamelabo`. `Access denied by policy settings` requires checking that account's CLI/model policies; changing the workflow alone cannot grant Copilot access.

Missing, invalid, expired or wrong-account tokens fail explicitly. Guidance continues processing other eligible issues after a Copilot failure but fails the overall job, leaving failed issues unlabeled for retry. After merging and registering the secret, run **Actions > Issue Guidance > Run workflow**, then open or update a non-draft PR to exercise PR Review. Regression checks for the Ubuntu workflow scripts run with `node --test tools/copilot-workflows.test.mjs`.

## Limitations

Full arbitrary-PPTX editing, unrestricted imported master/theme rewriting, exact Office typography, presentation/animation/video playback, encryption and cloud coauthoring are outside the current scope. The 24-kind chart catalog does not cover every Office chart family or formatting combination; histogram retains the explicit schema exception. Automatic scanned-PDF rendering/OCR, in-place source AutoSave, credential-vault UI, broad cloud-model qualification, signed installers and cross-platform distribution remain unqualified or unsupported. Imported SmartArt/OLE/media and unknown extensions are preserved, not executed or fully rendered. ZIP64, encrypted presentations, legacy `.ppt`, non-UTF-8 edited XML and signed-package edits are rejected; protected originals remain untouched. Parts have bounded data sizes; maps have generalized coastlines rather than country borders/geocoding, and nominal Venn layouts do not calculate area-accurate intersections. See the [support matrix](docs/support-matrix.md) for the supported subset.

Synthetic data must not be treated as factual, template compilation must not be described as AI generation, and structural validation must not be described as Office visual parity.

## Design Reference

Source: [Digital Agency Design System website](https://design.digital.go.jp/dads/), adapted for AISlide. デジタル庁デザインシステムウェブサイトを参考に、AISlide向けに編集・加工。Noto Sans JP and Noto Sans Mono retain SIL Open Font License 1.1.

AISlide adapts the website's typography, color, spacing, buttons, input accessibility and modal guidance (v2.18.0, with its [usage notices](https://design.digital.go.jp/dads/introduction/notices/)): locally served Noto Sans JP/Noto Sans Mono supplied by Fontsource, 16px principal text, 8/16/24/32 spacing, neutral surfaces, `#0017c1` actions and black/yellow focus. Document fonts, chart colors and themes remain independent. This is an adaptation, not full DADS conformity, and no Digital Agency logo or endorsement is implied.

## License

The project license has **not** been selected. Public source visibility does not establish a general redistribution license for the project. Third-party dependencies retain their own licenses. No Office fonts, external slide engine source, or third-party presentations are bundled. The geographic parts include Natural Earth 1:110m land polygons in [world-land.geojson](crates/aislide-core/src/parts/world-land.geojson), from [natural-earth-vector](https://raw.githubusercontent.com/nvkelso/natural-earth-vector/master/geojson/ne_110m_land.geojson) (SHA-256 `9e0729ee253ca7d7a5c4ae9395fb1902264c5377c52e224d13dd85010e2835d9`). The [Natural Earth terms](https://www.naturalearthdata.com/about/terms-of-use/) place the data in the public domain and allow modification and redistribution. No runtime network fetch is used.

The preset photos in [photos](crates/aislide-core/src/photos) are from [Wikimedia Commons](https://commons.wikimedia.org/), under [CC0 1.0](https://creativecommons.org/publicdomain/zero/1.0/), cut and made smaller; `books` is softened too. [photos.json](crates/aislide-core/src/photos/photos.json) names author, source and SHA-256 of each. CC0 covers copyright only, not trademarks or the rights of people and of the owners of places shown. They stay CC0 whatever license the project gets.