//! S1-mini by Superwhisper through llama.cpp (section 2.2).
//!
//! The system turn is decoded once and kept in the KV cache; each cleanup
//! drops everything after it and decodes only the user turn.

use std::num::NonZeroU32;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::context::LlamaContext;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::params::LlamaModelParams;
use llama_cpp_2::model::{AddBos, LlamaModel};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;
use llama_cpp_2::{list_llama_ggml_backend_devices, LlamaBackendDeviceType};
use quill_core::text::directive::Directive;
use quill_core::pipeline::{cleanup_budget, CleanError};
use quill_core::text::finish::tidy_s1;
use quill_core::text::lookup::{draft, DRAFT, MATCH};

use super::{gpu, TextCleaner};

const N_CTX: u32 = 4096;
const N_BATCH: u32 = 2048;
const MAX_OUTPUT: usize = 1024;

fn time_limit(prompt: usize, budget: usize) -> Duration {
    CALL_BASE + PROMPT_TOKEN * prompt as u32 + OUTPUT_TOKEN * budget as u32
}
const CALL_BASE: Duration = Duration::from_secs(5);
const PROMPT_TOKEN: Duration = Duration::from_millis(10);
const OUTPUT_TOKEN: Duration = Duration::from_millis(80);

const SYSTEM: &str = "<|im_start|>system\nYou are a text normalizer for speech-to-text transcripts. The input begins with a control line specifying the styling, structure, and context settings; clean the transcript to match those settings and output only the cleaned text.<|im_end|>\n";

/// The user turn. Only the trained control values are valid.
pub fn user_turn(directive: Directive, transcript: &str) -> String {
    let control = directive.control_line();
    format!(
        "<|im_start|>user\n{control}\n{transcript}<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n"
    )
}

/// The backend can only be initialized once per process.
fn backend() -> Result<&'static LlamaBackend, String> {
    static BACKEND: OnceLock<Result<LlamaBackend, String>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut b = LlamaBackend::init().map_err(|e| e.to_string())?;
            b.void_logs();
            Ok(b)
        })
        .as_ref()
        .map_err(Clone::clone)
}

struct Loaded {
    // Field order matters: the context borrows the model and drops first.
    ctx: LlamaContext<'static>,
    model: Box<LlamaModel>,
    prefix_len: usize,
    on_gpu: bool,
}

/// Drafting from the transcript (`quill_core::text::lookup`).
#[derive(Debug, Clone, Copy)]
pub(crate) struct Lookup {
    /// Tokens that must match, and how many are then proposed.
    pub size: usize,
    pub max: usize,
    /// A token decoded in a batch gets slightly different logits than one
    /// decoded alone. When the best two are closer than this, the token is
    /// decoded again alone, so the pick is the one plain decoding makes.
    pub margin: f32,
}

impl Default for Lookup {
    fn default() -> Self {
        Self { size: MATCH, max: DRAFT, margin: 0.5 }
    }
}

/// How far the best logit is ahead of the second best.
fn lead(logits: &[f32]) -> f32 {
    let (mut first, mut second) = (f32::NEG_INFINITY, f32::NEG_INFINITY);
    for &l in logits {
        if l > first {
            second = first;
            first = l;
        } else if l > second {
            second = l;
        }
    }
    first - second
}

pub struct S1Mini {
    path: PathBuf,
    threads: usize,
    loaded: Option<Loaded>,
    /// Draft from the transcript when on a GPU. On the CPU a longer batch
    /// costs about as much as the tokens it saves.
    pub(crate) lookup: Option<Lookup>,
}

// SAFETY: a llama.cpp context may move between threads as long as only one
// thread uses it at a time. `EngineHost` keeps the cleaner behind a mutex.
unsafe impl Send for S1Mini {}

impl S1Mini {
    pub fn new(path: PathBuf, threads: usize) -> Self {
        Self { path, threads, loaded: None, lookup: Some(Lookup::default()) }
    }

    fn load_model(&self, gpu: bool) -> Result<Box<LlamaModel>, String> {
        let params = LlamaModelParams::default().with_n_gpu_layers(if gpu { 999 } else { 0 });
        LlamaModel::load_from_file(backend()?, &self.path, &params).map(Box::new).map_err(|e| e.to_string())
    }
}

/// Whether llama.cpp found a GPU to put the layers on. Without one it loads
/// on the CPU and reports nothing.
fn has_gpu() -> bool {
    list_llama_ggml_backend_devices()
        .iter()
        .any(|d| matches!(d.device_type, LlamaBackendDeviceType::Gpu | LlamaBackendDeviceType::IntegratedGpu))
}

fn failed(e: impl ToString) -> CleanError {
    CleanError::Failed(e.to_string())
}

fn decode_tokens(ctx: &mut LlamaContext, tokens: &[LlamaToken], start: usize) -> Result<(), String> {
    let mut batch = LlamaBatch::new(N_BATCH as usize, 1);
    for chunk_start in (0..tokens.len()).step_by(N_BATCH as usize) {
        batch.clear();
        let chunk = &tokens[chunk_start..(chunk_start + N_BATCH as usize).min(tokens.len())];
        for (i, t) in chunk.iter().enumerate() {
            let pos = (start + chunk_start + i) as i32;
            let last = chunk_start + i == tokens.len() - 1;
            batch.add(*t, pos, &[0], last).map_err(|e| e.to_string())?;
        }
        ctx.decode(&mut batch).map_err(|e| e.to_string())?;
    }
    Ok(())
}

impl TextCleaner for S1Mini {
    fn load(&mut self) -> Result<(), String> {
        if self.loaded.is_some() {
            return Ok(());
        }
        if !self.path.exists() {
            return Err(format!("{} is missing. Download the engine again.", self.path.display()));
        }
        let _start = gpu::start("S1-mini");
        let gpu_wanted = gpu::use_gpu();
        let (model, on_gpu) = match self.load_model(gpu_wanted) {
            Ok(m) => (m, gpu_wanted && has_gpu()),
            Err(e) if gpu_wanted => {
                log::warn!("S1-mini GPU load failed ({e}); using the CPU");
                (self.load_model(false)?, false)
            }
            Err(e) => return Err(e),
        };
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(N_CTX))
            .with_n_batch(N_BATCH)
            .with_n_threads(self.threads as i32)
            .with_n_threads_batch(self.threads as i32);
        // SAFETY: the model is boxed (stable address) and outlives the
        // context: `Loaded` drops `ctx` before `model`.
        let model_ref: &'static LlamaModel = unsafe { &*(model.as_ref() as *const LlamaModel) };
        let mut ctx = model_ref.new_context(backend()?, params).map_err(|e| e.to_string())?;
        // Prime the prefix.
        let prefix = model.str_to_token(SYSTEM, AddBos::Never).map_err(|e| e.to_string())?;
        decode_tokens(&mut ctx, &prefix, 0)?;
        self.loaded = Some(Loaded { ctx, model, prefix_len: prefix.len(), on_gpu });
        // Warm the generation path once.
        let _ = self.clean("okay so this is a test", Directive::default(), Instant::now() + cleanup_budget(6));
        Ok(())
    }

    fn is_loaded(&self) -> bool {
        self.loaded.is_some()
    }

    fn clean(&mut self, text: &str, directive: Directive, deadline: Instant) -> Result<String, CleanError> {
        let start = Instant::now();
        let l = self.loaded.as_mut().ok_or_else(|| failed("S1-mini is not loaded."))?;
        let lookup = self.lookup.filter(|_| l.on_gpu);
        let model: &LlamaModel = &l.model;
        l.ctx.clear_kv_cache_seq(Some(0), Some(l.prefix_len as u32), None).map_err(failed)?;

        let budget = {
            let n = model.str_to_token(text, AddBos::Never).map_err(failed)?.len();
            ((n as f64 * 1.3 + 32.0) as usize).min(MAX_OUTPUT)
        };
        let user = model.str_to_token(&user_turn(directive, text), AddBos::Never).map_err(failed)?;
        if l.prefix_len + user.len() + budget > N_CTX as usize {
            return Err(failed("The text is too long for S1-mini."));
        }
        let deadline = deadline.min(start + time_limit(user.len(), budget));
        if Instant::now() >= deadline {
            return Err(CleanError::TimedOut);
        }
        decode_tokens(&mut l.ctx, &user, l.prefix_len).map_err(CleanError::Failed)?;

        let mut sampler = LlamaSampler::greedy();
        let mut decoder = encoding_rs::UTF_8.new_decoder();
        let mut out = String::new();
        let mut written: Vec<LlamaToken> = Vec::with_capacity(budget);
        let mut pos = l.prefix_len + user.len();
        let mut batch = LlamaBatch::new(1 + lookup.map_or(0, |l| l.max), 1);
        // Where the logits that pick the next token are in the last batch:
        // first the prompt's last token, then the first of the batch.
        let mut logits_index = ((user.len() - 1) % N_BATCH as usize) as i32;
        // Tokens decoded ahead of being picked. Each is kept only while the
        // sampler picks the same one.
        let mut ahead: &[LlamaToken] = &[];
        'writing: while written.len() < budget {
            if Instant::now() >= deadline {
                return Err(CleanError::TimedOut);
            }
            let mut agreed = 0;
            let token = loop {
                if let (Some(lookup), Some(last), false) = (lookup, written.last(), ahead.is_empty()) {
                    if lead(l.ctx.get_logits_ith(agreed as i32)) < lookup.margin {
                        pos += agreed;
                        l.ctx.clear_kv_cache_seq(Some(0), Some(pos as u32 - 1), None).map_err(failed)?;
                        batch.clear();
                        batch.add(*last, pos as i32 - 1, &[0], true).map_err(failed)?;
                        l.ctx.decode(&mut batch).map_err(failed)?;
                        (ahead, agreed) = (&[], 0);
                    }
                }
                let token = sampler.sample(&l.ctx, logits_index + agreed as i32);
                sampler.accept(token);
                if model.is_eog_token(token) {
                    break 'writing;
                }
                out.push_str(&model.token_to_piece(token, &mut decoder, true, None).map_err(failed)?);
                written.push(token);
                if out.contains("<|im_end|>") || written.len() == budget {
                    break 'writing;
                }
                if ahead.get(agreed) != Some(&token) {
                    break token;
                }
                agreed += 1;
            };
            pos += agreed;
            if agreed < ahead.len() {
                l.ctx.clear_kv_cache_seq(Some(0), Some(pos as u32), None).map_err(failed)?;
            }
            ahead = lookup.map_or(&[], |l| draft(&user, &written, l.size, l.max.min(budget - written.len())));
            batch.clear();
            for (i, t) in std::iter::once(&token).chain(ahead).enumerate() {
                batch.add(*t, (pos + i) as i32, &[0], true).map_err(failed)?;
            }
            l.ctx.decode(&mut batch).map_err(failed)?;
            pos += 1;
            logits_index = 0;
        }
        Ok(tidy_s1(&out))
    }

    fn unload(&mut self) {
        self.loaded = None;
    }

    fn accelerator(&self) -> String {
        match &self.loaded {
            Some(l) if l.on_gpu => "Vulkan".into(),
            Some(_) => "CPU".into(),
            None => String::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lead_of_the_best_logit() {
        assert_eq!(lead(&[1.0, 4.0, 3.5, -2.0]), 0.5);
        assert_eq!(lead(&[2.0, 2.0]), 0.0);
        assert_eq!(lead(&[5.0, 1.0, 2.0]), 3.0);
    }
    use quill_core::{context::AppContext, settings::CleanupLevel};

    #[test]
    fn control_line_uses_all_directive_fields() {
        let d = Directive::for_recording(CleanupLevel::Compose, AppContext::Email, true).unwrap();
        assert_eq!(user_turn(d, "Hi team"), "<|im_start|>user\n[Styling: formal] [Structure: lists] [Context: email]\nHi team<|im_end|>\n<|im_start|>assistant\n<think>\n\n</think>\n\n");
        assert!(user_turn(Directive::default(), "hello").contains("[Styling: semi-formal] [Structure: prose] [Context: general]"));
    }

    #[test]
    #[ignore = "needs the installed S1-mini weights"]
    fn gpu_start_probe() {
        let models = crate::models::ModelManager::new(crate::paths::models_dir(), || {});
        let host = crate::engines::EngineHost::new(models, crate::platform::system::inference_threads());
        let start = std::time::Instant::now();
        host.with_cleaner(|_| ()).expect("S1-mini loads");
        println!("load {:.2}s", start.elapsed().as_secs_f64());
        println!("fallback: {:?}", gpu::fallback());
        let devices: Vec<String> =
            llama_cpp_2::list_llama_ggml_backend_devices().into_iter().map(|d| format!("{} ({})", d.name, d.description)).collect();
        println!("ggml devices: {devices:?}");
        let deadline = std::time::Instant::now() + cleanup_budget(8);
        let (out, _) = host.with_cleaner(|c| c.clean("so um I wanted to say uh hello", Directive::default(), deadline)).unwrap();
        println!("clean: {:?}", out.unwrap());
        if std::env::var_os("QUILL_GPU_PROBE_RETRY").is_some() {
            gpu::retry().unwrap();
            println!("cleared; GGML_DISABLE_VULKAN in the OS environment: {:?}", std::env::var_os("GGML_DISABLE_VULKAN"));
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["engines::s1::tests::gpu_start_probe", "--exact", "--ignored", "--nocapture"])
                .env_remove("QUILL_GPU_PROBE_RETRY")
                .output()
                .unwrap();
            for line in String::from_utf8_lossy(&child.stdout).lines().filter(|l| l.starts_with("fallback") || l.starts_with("ggml devices")) {
                println!("child {line}");
            }
            assert!(child.status.success(), "child probe failed");
        }
    }
}
