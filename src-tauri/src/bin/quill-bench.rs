//! `quill-bench [engineId…]`: benchmark installed engines over
//! `%LOCALAPPDATA%\Quill\Eval\*.wav` + `.txt`, writing `%TEMP%\quill\bench.json`.
//! `quill-bench --download assetId…`: fetch models through Quill's downloader.
//! `quill-bench --segments <dir>`: wait after release by early-segment window.
//! `quill-bench --s1-lookup <dir>`: S1-mini with and without prompt lookup.
//! `quill-bench --vocabulary <dir>`: vocabulary matched as written and by sound.
//! `quill-bench --hotwords <dir>`: Parakeet hotword experiment (see bench.rs).

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--s1") {
        if let Err(e) = quill_lib::bench::s1_speed() {
            eprintln!("{e}");
        }
        return;
    }
    #[cfg(feature = "llama")]
    if args.first().map(String::as_str) == Some("--s1-lookup") {
        if let Err(e) = quill_lib::bench::s1::lookup(&args[1..]) {
            eprintln!("s1-lookup failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(all(feature = "sherpa", feature = "llama"))]
    if args.first().map(String::as_str) == Some("--vocabulary") {
        if let Err(e) = quill_lib::bench::vocabulary::run(&args[1..]) {
            eprintln!("vocabulary failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(feature = "sherpa")]
    if args.first().map(String::as_str) == Some("--segments") {
        if let Err(e) = quill_lib::bench::segments::run(&args[1..]) {
            eprintln!("segments failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(feature = "sherpa")]
    if args.first().map(String::as_str) == Some("--hotwords") {
        if let Err(e) = quill_lib::bench::hotwords(&args[1..]) {
            eprintln!("hotwords failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.first().map(String::as_str) == Some("--download") {
        if let Err(e) = quill_lib::bench::download(&args[1..]) {
            eprintln!("download failed: {e}");
            std::process::exit(1);
        }
        return;
    }
    match quill_lib::bench::run((!args.is_empty()).then_some(args)) {
        Ok(path) => println!("wrote {}", path.display()),
        Err(e) => {
            eprintln!("bench failed: {e}");
            std::process::exit(1);
        }
    }
}
