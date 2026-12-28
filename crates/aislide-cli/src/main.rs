use aislide_core::{Error, Result, document, execute_request, protocol::MAX_REQUEST_BYTES, report::{CompileOptions, NewReport, ReportInput, compile_new}, pptx::inspect_pptx};
use std::io::{Read, Write};
use std::path::Path;

// A debug build of `execute` keeps the temporaries of every request in one stack frame, so a PDF export (`prepare_delivery`,
// `finalize_presentation`) needs about 0.95 MiB of stack, measured by lowering the limit until it overflowed. A Windows main thread has
// 1 MiB, which left no room, so the CLI works on a 16 MiB thread. MCP runs this binary; Studio and the tests run `execute` on threads of
// at least 2 MiB (the tokio blocking pool, the test harness). Splitting `execute` into smaller frames would remove the need.
const WORKER_STACK_BYTES: usize = 16 * 1024 * 1024;

fn main() {
    let outcome = std::thread::Builder::new().name("aislide-cli".into()).stack_size(WORKER_STACK_BYTES).spawn(run)
        .map_err(Error::Io)
        .and_then(|worker| worker.join().unwrap_or_else(|payload| std::panic::resume_unwind(payload)));
    if let Err(error) = outcome {
        eprintln!("{}", serde_json::json!({"error":error.to_string()}));
        std::process::exit(1);
    }
}

fn bounded_read(reader: impl Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit { return Err(Error::Limit("input file budget".into())); }
    Ok(bytes)
}

fn json_bytes(bytes: &[u8]) -> &[u8] {
    bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(bytes)
}

// Standard output flushes whatever it holds at each line end and holds only 1 KiB, and the serializer writes an answer in thousands of
// small pieces, so an answer of megabytes went to the pipe in about a thousand writes per megabyte. The buffer makes that sixteen.
const OUTPUT_BUFFER_BYTES: usize = 64 * 1024;

fn print_json(value: &serde_json::Value) -> Result<()> {
    let mut output = std::io::BufWriter::with_capacity(OUTPUT_BUFFER_BYTES, std::io::stdout().lock());
    serde_json::to_writer(&mut output, value)?;
    writeln!(output)?;
    // Dropping the buffer would write what is left and ignore a failure; the flush reports it.
    output.flush()?;
    Ok(())
}

/// Counts what is written to it and keeps nothing.
struct Counted(usize);

impl Write for Counted {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> { self.0 += bytes.len(); Ok(bytes.len()) }
    fn flush(&mut self) -> std::io::Result<()> { Ok(()) }
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    match args.first().map_or("request", String::as_str) {
        "request" if args.len() <= 1 => {
            let started = std::time::Instant::now();
            let bytes = bounded_read(std::io::stdin().lock(), MAX_REQUEST_BYTES)?;
            let read = started.elapsed();
            let request = aislide_core::preflight::json(json_bytes(&bytes))?;
            let parsed = started.elapsed() - read;
            // The text of the request is not needed once it is read; it was kept until the answer was written.
            drop(bytes);
            let mut response = execute_request(request)?;
            // Only the answer of a request that asked carries `timing` (see `aislide_core::timing`). It then also tells what this
            // program spent around the core: reading the request, reading its JSON, and writing the answer as JSON. The last is
            // measured by a pass that writes nowhere, because the answer cannot hold the time of its own writing.
            if response.get("timing").is_some() {
                aislide_core::timing::add_phase(&mut response, "read", read);
                aislide_core::timing::add_phase(&mut response, "parse", parsed);
                let started = std::time::Instant::now();
                serde_json::to_writer(Counted(0), &response)?;
                aislide_core::timing::add_phase(&mut response, "serialise", started.elapsed());
            }
            print_json(&response)
        }
        "sample" if args.len() == 1 => print_json(&execute_request(serde_json::json!({"op":"sample"}))?),
        "generate" if args.len() == 3 || (args.len() == 5 && args[3] == "--design-preset") => {
            let input = bounded_read(std::fs::File::open(&args[1])?, MAX_REQUEST_BYTES)?;
            let mut request = serde_json::json!({"report":aislide_core::preflight::json(json_bytes(&input))?});
            aislide_core::photos::resolve(&mut request, MAX_REQUEST_BYTES - input.len())?;
            let report: ReportInput = serde_json::from_value(request["report"].take())?;
            let NewReport { compiled, report } = compile_new(report, &CompileOptions { design_preset: args.get(4).cloned() })?;
            let (slides, issues) = (compiled.deck.slides.len(), serde_json::to_value(&compiled.issues)?);
            // The report and the definitions of its diagrams are in the file, so that a diagram can be edited as one when it is opened again. Nothing but the
            // structure decides whether there is a file.
            let (bytes, warnings) = document::structural_bytes(&document::create_with_parts("report".into(), compiled.deck, compiled.parts, Vec::new(), Vec::new(), Some(report), Default::default())?)?;
            let destination = Path::new(&args[2]);
            let parent = destination.parent().filter(|value| !value.as_os_str().is_empty()).unwrap_or(Path::new("."));
            let mut temporary = tempfile::NamedTempFile::new_in(parent)?;
            temporary.write_all(&bytes)?;
            temporary.as_file().sync_all()?;
            temporary.persist_noclobber(destination).map_err(|error| Error::Io(error.error))?;
            let mut answer = serde_json::json!({"path":destination,"slides":slides,"bytes":bytes.len(),"issues":issues});
            if !warnings.is_empty() { answer["warnings"] = serde_json::json!(warnings); }
            print_json(&answer)
        }
        "inspect" if args.len() == 2 => {
            let bytes = bounded_read(std::fs::File::open(&args[1])?, aislide_core::package::MAX_ARCHIVE_BYTES)?;
            print_json(&serde_json::to_value(inspect_pptx(bytes)?)?)
        }
        "--version" | "version" => {
            println!("aislide {} ({})", env!("CARGO_PKG_VERSION"), aislide_core::GIT_COMMIT);
            Ok(())
        }
        "--help" | "help" => {
            println!("AISlide\n  request                       JSON stdin -> JSON stdout\n  sample                        print the synthetic report input\n  generate input.json out.pptx [--design-preset ID]\n                                create a new native PPTX (no overwrite); an image takes the\n                                bytes of a picture as base64, or a preset photo by name:\n                                {{\"base64\":\"photo:meeting\",\"mime_type\":\"image/jpeg\",\"alt\":\"\"}}\n                                ({{\"op\":\"preset_photos\"}} to request lists them)\n  inspect file.pptx             inspect simple top-level text runs\n  --version                     print version and git commit");
            Ok(())
        }
        _ => Err(Error::Invalid("unknown command or arguments; use --help".into())),
    }
}