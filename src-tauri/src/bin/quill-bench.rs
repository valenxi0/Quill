//! `quill-bench [engineId…]`: benchmark installed engines over
//! `%LOCALAPPDATA%\Quill\Eval\*.wav` + `.txt`, writing `%TEMP%\quill\bench.json`.
//! `quill-bench --download assetId…`: fetch models through Quill's downloader.
//! `quill-bench --s1`: S1-mini load and cleanup time on one text.
//! `quill-bench --s1-lookup <dir>`: S1-mini with and without prompt lookup.
//! `quill-bench --cleanup <dir>`: what cleanup changes in transcripts.
//! `quill-bench --segments <dir>`: wait after release by early-segment window.
//! `quill-bench --vocabulary <dir>`: vocabulary matched as written and by sound.
//! `quill-bench --hotwords <dir>`: Parakeet hotword experiment (see bench.rs).

use quill_lib::bench;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (command, rest) = args.split_first().map_or(("", &args[..]), |(c, rest)| (c.as_str(), rest));
    let result = match command {
        "--s1" => bench::s1_speed(),
        #[cfg(feature = "llama")]
        "--s1-lookup" => bench::s1::lookup(rest),
        "--cleanup" => bench::s1::cleanup(rest),
        #[cfg(feature = "sherpa")]
        "--segments" => bench::segments::run(rest),
        #[cfg(all(feature = "sherpa", feature = "llama"))]
        "--vocabulary" => bench::vocabulary::run(rest),
        #[cfg(feature = "sherpa")]
        "--hotwords" => bench::hotwords(rest),
        "--download" => bench::download(rest),
        _ => bench::run((!args.is_empty()).then(|| args.clone())),
    };
    if let Err(e) = result {
        eprintln!("quill-bench {command} failed: {e}");
        std::process::exit(1);
    }
}
