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

The MCP server, the SDK bridge and the Node tests start one `aislide` process for every core request, so the speed of that executable is paid on every tool call. `npm run core:build` builds it with the `dev-opt` profile into `target/dev-opt`: the dependencies (font loading, rasterizing, compression, JSON) are fully optimized and the workspace crates lightly, and debug assertions, overflow checks and incremental rebuilds stay as in `dev`. `cargo test` keeps the `dev` profile. With the same settings in `dev`, the test binaries of the workspace took 863 seconds to build instead of 328 with the dependencies already built, and 1,944 seconds the first time.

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

The profile has a cost. The first `npm run core:build` builds the dependencies a second time, optimized: 8 minutes 13 seconds on that machine. After a change to one core module (`proposal.rs`) the build took 2 minutes 7 seconds. The effect on the duration of the CI job was not measured. A run of that job without a cache builds the dependencies for both profiles, so the limit of the Windows job was raised from 90 to 120 minutes; with a cache the job builds the workspace crates once more, for the profile, and its Node suites start a faster executable.

Core requests also run side by side. The bridge admits a bounded number of processes to its editing lane, and the MCP server sets that number with `--core-concurrency` (default `auto`: half of the processors, four at most). Calls for different decks, calls that name no deck, and the independent requests of one call (the check of a guided input and its comparison with a plan) then overlap. A request that cannot start at once first waits for the requests its own call already has in the lane, outside the queue and its timeout, so the two requests of one call take turns when the lane has no room for both (one place, a request that takes the whole lane, places held by other calls) and the call is not refused because of its own request. When one of the two fails, the other is cancelled and the call answers once both have left the core: a request left to run would keep its place after its call had answered, and the next call would wait for it or, on a server that does not wait, be refused as busy. A cancelled request keeps its place until its process has closed: Node reports a cancellation as soon as it has sent the kill, before the process is gone, and a place returned then would let the lane run one process more than it admits. Calls for the same deck still run one at a time. A request that waits for its place keeps its size and not its encoded form, which the bridge builds again at its turn: up to 32 requests can wait, and their payloads would otherwise stay in memory together. A request above 16 MiB and a `generate`, `text_assist` or `segment_image` request take the whole lane, so that several requests that hold much memory or wait for a model never run together. Four MCP calls sent together for a three-slide guided deck measured:

| Four calls at once | `--core-concurrency 1` | `--core-concurrency auto` (4) |
| --- | --- | --- |
| `validate_guided_presentation` | 347 ms | 118 ms |
| `create_guided_presentation` | 372 ms | 134 ms |
| `preview_presentation`, four decks | 485 ms | 169 ms |
| `preflight_presentation`, four decks | 388 ms | 146 ms |
| Preview, preflight, accessibility check and deck validation, four decks | 293 ms | 135 ms |

Without the MCP server, one preview of eight pages took 180 ms, four at once 226 ms and eight at once 319 ms. The peak memory of the processes that run together was not measured; `--core-concurrency 1` restores one request at a time.

What stays as it was: every request still starts a process and carries the whole document, so the time grows with the deck (validation of 32 slides measured 167 ms against 108 ms for 12), and latency remains workload-dependent. A core process that stays running between requests, concurrent reads of one deck and creation of slides in parallel were considered and not built.

## Remaining Boundaries

Full arbitrary import/master/theme editing, SmartArt editing, exact Office text/rendering parity, broad cloud-model quality, OS-backed credential storage, persistent history/autosave, automatic scanned-PDF rendering, signed installers and platform expansion remain outside this research checkpoint. Native blocking extractors are bounded but not process-isolated. No installed Office fonts, model binaries or third-party presentations are redistributed with source.

The project license has not been selected. Generated deliverables, task-specific examples and input materials, local toolchains, environment files and test artifacts are not included in this repository.