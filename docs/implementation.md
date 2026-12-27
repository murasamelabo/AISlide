# AISlide Implementation

## Research PoC

The initial slice has been extended across the three research proofs. See the [support matrix](support-matrix.md) and [API contracts](api.md). Arbitrary PowerPoint feature parity and production readiness are not established.

- Independently implement PresentationML with generic ZIP/XML libraries. Do not copy an existing PPTX engine.
- Use a Rust core shared by a headless command line, MCP, and the Tauri editor.
- Generate a deterministic, editable data report from structured input.
- Preserve the original archive exactly on a no-op save. On a supported edit, preserve untouched part payloads; do not claim unchanged ZIP container bytes after repacking.
- Reject unsafe archive paths, duplicate parts, encryption, oversized expansion, DTDs, and unsupported edits.
- Never execute embedded content or automatically fetch external relationships.
- Keep PowerPoint optional and validate only disposable copies.

## Delivered

`crates/aislide-core` owns the bounded package container, strict scene/report models, deterministic layouts, native PPTX generation, simple imported text patches, and JSON operation dispatch. `crates/aislide-cli` and the Tauri shell both call that core. The official-SDK MCP server and the development HTTP adapter invoke the CLI through a bounded fixed-executable bridge.

Studio supports structured reports, model drafts, source mapping, source-bound project checkpoints, text/geometry/style edits, native chart data, pictures/crop, process groups, Undo/Redo, measured layout checks and bounded native import. Charts are real DrawingML chart parts with editable embedded XLSX; pictures and connectors are native objects, not slide screenshots.

`generation.rs` owns the OpenAI-compatible transport, operator-only provider configuration, remote consent policy, bounded response parsing, report compilation and unverified provenance. It exposes synchronous CLI and asynchronous Tauri entry points. Studio applies a draft only after confirmation; MCP creates a separate in-memory deck. Cancellation drops the Rust HTTP future in the native app, or terminates the fixed CLI process in the development/MCP adapters. Native cancellation is scoped to the requesting window and operation ID.

Generation is a bounded structured-output workflow, not an autonomous agent loop. It has no model tools, browsing or external file access. HTTP errors are not retried. A user may explicitly allow one report-validation repair inside the same deadline. Schema mode derives JSON Schema from Rust types and can enforce an approved outline. A pinned real local Qwen model has been exercised through MCP; fixture tests remain separate from that evidence. Content and citations are never automatically declared factual.

`sources.rs` and `extraction.rs` parse bounded input without execution. `data_report.rs` binds chart/table values to exact source cells. `document.rs` seals canonical state, validates revisions and sources, applies atomic JSON Patch and produces checked inverse receipts. `packages/client` is the shared transport/session adapter, not a second document engine. Original-preserving import retains immutable input bytes in the document. Project publication is exclusive per file; racing collisions can leave a reported partial pair, and recovery does not delete public paths.

Native input is intentionally restricted: classic non-ZIP64 packages, Transitional PresentationML, up to 256 inspected slides, UTF-8 XML, direct top-level text shapes only for patches. Signed-package edits and ambiguous/empty/mixed/CDATA text runs are rejected. Opaque parts are preserved, not rendered or activated.

Native style CSP currently permits inline styles because geometry is rendered as React style properties; scripts remain restricted to bundled application code. Raw document HTML, SVG, script and remote relationships are not executed.

## Initial Acceptance Checks

| Contract | Evidence |
| --- | --- |
| No-op save is byte-identical | `cargo test -p aislide-core --test package` |
| Editing one part preserves opaque part payloads | `cargo test -p aislide-core --test package` |
| Path traversal and unbounded expansion are rejected | `cargo test -p aislide-core --test package` |
| Generated objects remain PowerPoint-native | Package structure tests and optional M365 check |
| GUI and headless clients use one layout result | Shared core integration tests |

## Build Profile And Measured Speed

The MCP server, the SDK bridge and the Node tests start one `aislide` process for every core request, so the speed of that executable is paid on every tool call. `npm run core:build` builds it with the `dev-opt` profile into `target/dev-opt`: the dependencies (font loading, rasterizing, compression, JSON) are fully optimized and the workspace crates lightly, and debug assertions, overflow checks and incremental rebuilds stay as in `dev`. `cargo test` keeps the `dev` profile. With the same settings in `dev`, the test binaries of the workspace took 863 seconds to build instead of 328 with the dependencies already built, and 1,944 seconds the first time. Since 2026-12-22 `dev` optimizes the dependencies lightly (`opt-level = 1`) and leaves the workspace crates as they are: the 74 test programs then ran for 185 seconds instead of 471 in all, and building the dependencies, which happens once, took 7 minutes 36 seconds instead of 4 minutes 39.

The numbers below were measured on 2026-12-05 on one Windows 11 machine with 16 logical processors, Rust 1.99.1 and Node 26.13. They are medians of five round trips with synthetic content. A round trip is what a tool call pays for the core: encoding the request, starting the process, running it and parsing the answer. Model time and network time are not part of it. `npm run bench:core` repeats the first table on another machine.

| Core request for a twelve-slide guided deck | `dev` build | `dev-opt` build |
| --- | --- | --- |
| `validate_guided_presentation` | 411 ms | 111 ms |
| `create_guided_presentation` | 434 ms | 114 ms |
| `apply_operations`, the notes of one slide | 185 ms | 58 ms |
| `apply_operations`, one part added | 304 ms | 108 ms |
| `preview_presentation`, eight pages as a 640px sheet | 737 ms | 166 ms |
| `preflight_presentation`, eight pages | 358 ms | 128 ms |
| `export_presentation` (PPTX) | 615 ms | 143 ms |
| The seven requests, summed | 3,044 ms | 827 ms |

A request that touches no document (`capacity_profiles`) takes about 33 ms in either build, which is the cost of starting the process. The profile gives nearly the speed of a release build: measured before the change to the fonts described next, the seven requests took 897 ms with the profile and 852 ms with a `release` build. The other 70 ms of the last row appeared in the requests that prepare fonts, after that change: a process now reads the installed fonts once and shares them between text measurement and rendering, and it reads the family names of the font files on up to four threads.

The profile has a cost. The first `npm run core:build` builds the dependencies a second time, optimized: 8 minutes 13 seconds on that machine. After a change to one core module (`proposal.rs`) the build took 2 minutes 7 seconds. CI keeps the built dependencies in a cache; see the next paragraph.

The Windows checks of the Verify workflow run in four jobs side by side: the Rust tests, the Node suites with the desktop application, and the editor tests in two parts. Each job builds what it needs, and a last job with the name `windows`, which the rule of the main branch requires, fails unless all of them have passed. `.github/actions/windows-setup` gives a job its cache. The key of a cache contains the hash of the root `Cargo.toml`, because the cache action itself reads only the lock files and the manifests of the member crates and so does not see a change to a build profile. Without that hash one cache from 2026-12-05, from before `dev-opt`, counted as a full match until 2026-12-27: every run built the 360 dependencies again for `dev-opt` and, since `dev` optimizes them too, for the tests, about nine minutes each. The single job then took 57 to 85 minutes, depending on the machine. When the root `Cargo.toml` or a lock file changes, the first run builds the dependencies and saves them for the next one. GitHub shares the caches of the main branch with every pull request, but not those of one pull request with another.

Core requests also run side by side. The bridge admits a bounded number of processes to its editing lane, and the MCP server sets that number with `--core-concurrency` (default `auto`: half of the processors, four at most). Calls for different decks, calls that name no deck, and the independent requests of one call (the check of a guided input and its comparison with a plan) then overlap. A request that cannot start at once takes its place in the queue on arrival, so that a call arriving later does not overtake it, and its wait counts against the timeout only once the requests its own call already has in the lane have ended: the two requests of one call take turns when the lane has no room for both (one place, a request that takes the whole lane, places held by other calls), and the call is not refused because of its own request. A place that a request gives back to another request of its own call passes in the next turn of the event loop: when the first has failed, the call has cancelled the other by then, and the place goes to the next call instead of starting a core process whose result nobody reads. When one of the two fails, the other is cancelled and the call answers once both have left the core: a request left to run would keep its place after its call had answered, and the next call would wait for it or, on a server that does not wait, be refused as busy. A cancelled request keeps its place until its process has closed: Node reports a cancellation as soon as it has sent the kill, before the process is gone, and a place returned then would let the lane run one process more than it admits. Calls for the same deck still run one at a time. A request that waits for its place keeps its size and not its encoded form, which the bridge builds again at its turn: up to 32 requests can wait, and their payloads would otherwise stay in memory together. A request above 16 MiB and a `generate`, `text_assist` or `segment_image` request take the whole lane, so that the largest payloads and the requests that wait for a model never run together. Four MCP calls sent together for a three-slide guided deck measured:

| Four calls at once | `--core-concurrency 1` | `--core-concurrency auto` (4) |
| --- | --- | --- |
| `validate_guided_presentation` | 347 ms | 118 ms |
| `create_guided_presentation` | 372 ms | 134 ms |
| `preview_presentation`, four decks | 485 ms | 169 ms |
| `preflight_presentation`, four decks | 388 ms | 146 ms |
| Preview, preflight, accessibility check and deck validation, four decks | 293 ms | 135 ms |

Without the MCP server, one preview of eight pages took 180 ms, four at once 226 ms and eight at once 319 ms.

Since 2026-12-22 the core does less work for the same answer. An edit verifies the document it is given once and passes the proof on, the presentation that a document was opened from is decoded and read once per request, with nothing of it kept in memory afterwards, and up to four pages of a preview, a static export or a PDF are drawn at the same time (fewer where the rasters, the decoded pictures or the effects of four pages would exceed the render budget). The 52 requests that were compared gave the same bytes before and after. Two answers differ on purpose: a PDF with several pictures on one page is now the same file every time, where the order of its resources used to change from run to run, and a PNG that is over its size limit by 12 bytes or less is now refused, or made smaller where a preview may shrink, instead of coming back without its last bytes. The table shows the medians of five runs of each build, taken in turns on the same machine while it was busy with other work, so the times are longer than those above and only the two columns compare:

| One core request, `dev-opt` build | Before | After |
| --- | --- | --- |
| Notes of one slide, 20 slides created here | 418 ms | 348 ms |
| Notes of one slide, 128 slides created here | 1,721 ms | 1,312 ms |
| Notes of one slide, 20 slides opened from a PPTX | 1,196 ms | 582 ms |
| One part changed, the same opened deck | 1,497 ms | 805 ms |
| Notes of one slide, an opened deck with twelve pictures | 4,211 ms | 2,393 ms |
| Opening the PPTX of 20 slides | 527 ms | 358 ms |
| Preview of eight pages at 1280 px | 561 ms | 385 ms |
| Static PNG of eight pages | 630 ms | 421 ms |
| PDF of eight pages | 719 ms | 489 ms |
| Delivery with eight pages checked, 20 opened slides | 2,074 ms | 862 ms |

The check of a created deck, a preflight, a preview of one page and the export of a created deck take as long as before. `timing: true` on a request shows where its time goes ([Request Timing](api.md#request-timing)).

Memory was measured on 2026-12-05 as well, on the same machine and with synthetic content. A wrapper process started the server inside a Windows job object, so that the job held the server and every core process it started: the peak commit of the job is the most private memory that all of them held at one moment. Each core process ran under a wrapper of its own, which recorded the peak of that process and adds under 1 MiB to the job. The pictures were PNG files of 1920×1080 pixels and 0.8 MiB each. One core process peaked at:

| One core process | Request | Peak commit | Peak working set |
| --- | --- | --- | --- |
| A request without a document (`capacity_profiles`) | under 0.1 MiB | 1 MiB | 8 MiB |
| Guided deck of 3 to 32 slides: validation, creation, preflight, PPTX export | under 0.4 MiB | 3 to 10 MiB | 13 to 21 MiB |
| The same decks: preview of up to eight pages, as a 640px sheet or as 1600px PNG pages | under 0.4 MiB | 6 to 22 MiB | 17 to 35 MiB |
| The same decks: static PNG of up to eight pages at scale 2 | under 0.4 MiB | 32 to 38 MiB | 43 to 49 MiB |
| Twelve slides with twelve pictures: preview, preflight | 13.3 MiB | 86 MiB | 89 MiB |
| The same deck: PPTX export | 13.3 MiB | 100 MiB | 103 MiB |
| The same deck: the notes of one slide changed | 13.3 MiB | 117 MiB | 121 MiB |
| The request that adds the twelve pictures | 13.3 MiB | 129 MiB | 127 MiB |
| Opening the 9.6 MiB PPTX of that deck | 12.8 MiB | 207 MiB | 203 MiB |

The core refuses a static PNG at scale 2.5 (its render budget), so the row at scale 2 is close to the most that one export holds. A process holds several times its request: six to ten times for the requests of the picture deck, which all carry the document, and sixteen times for opening its PPTX.

The job of the server and its core processes peaked at the following commit, with the calls sent four at a time in three rounds. Each number is the median of three sessions, with the lowest and the highest in brackets:

| Four calls at once | `--core-concurrency 1` | `--core-concurrency auto` (4) |
| --- | --- | --- |
| Three-slide guided deck: the five batches of the table above | 124 MiB (124–124) | 144 MiB (144–144) |
| Twelve-slide guided deck, four decks: 1600px PNG previews, static PNG and PDF, PPTX export | 211 MiB (208–242) | 325 MiB (324–339) |
| Twelve slides with twelve pictures, four decks: preview, preflight, PPTX export, the notes of one slide changed | 854 MiB (849–915) | 1,037 MiB (884–1,063) |
| Four calls that open the 9.6 MiB PPTX | 835 MiB (693–886) | 1,244 MiB (1,228–1,363) |

Most of each number is the server process, which keeps the open decks and passes every payload: with the default setting it peaked alone at 116 MiB, 219 MiB, 956 MiB and 1,015 MiB in the four rows (medians again). The core processes that ran together held at most 25 MiB, 149 MiB, 465 MiB and 827 MiB, counted as the sum of their own peaks, against 6 MiB, 38 MiB, 117 MiB and 207 MiB for one process at a time. The four opened files are the heaviest case found: each request stays below the 16 MiB above which a request takes the whole lane. Eight such calls with `--core-concurrency 8` peaked at 2,189 MiB, against 1,072 MiB with one request at a time. The numbers hold for this machine and this content, and the memory that a deployment can spare was not assessed. Where memory is scarce, `--core-concurrency 1` restores one request at a time.

Drawing several pages at the same time costs memory, and reading an opened presentation once saves some. In the comparison of 2026-12-22 a preview of eight pages at 1280 px peaked at a working set of 49 MiB instead of 28 MiB, a sheet of eight pages of the deck with twelve pictures at 102 MiB instead of 89 MiB, and the export of that deck after it was opened from its PPTX at 143 MiB instead of 209 MiB. Pages with large pictures are drawn fewer at a time: with a picture of 4096 x 2048 px on each of eight pages, the preview peaked at 80 MiB and took as long as one page after another (84 MiB before); without that limit it needed 258 MiB. The tables above were not measured again.

What stays as it was: every request still starts a process and carries the whole document, so the time grows with the deck (validation of 32 slides measured 167 ms against 108 ms for 12), and latency remains workload-dependent. A core process that stays running between requests, concurrent reads of one deck and creation of slides in parallel were considered and not built.

## Remaining Boundaries

Full arbitrary import/master/theme editing, SmartArt editing, exact Office text/rendering parity, broad cloud-model quality, OS-backed credential storage, persistent history/autosave, automatic scanned-PDF rendering, signed installers and platform expansion remain outside this research checkpoint. Native blocking extractors are bounded but not process-isolated. No installed Office fonts, model binaries or third-party presentations are redistributed with source.

The project license has not been selected. Generated deliverables, task-specific examples and input materials, local toolchains, environment files and test artifacts are not included in this repository.