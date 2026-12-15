//! The second plugin: whisper.cpp, for the heavy pack (Whisper large-v3-turbo, about 99 languages).
//!
//! whisper.cpp runs as a **separate program**, `whisper-cli.exe`, as OpenStage Author's C5 already does (its ADR
//! 0002), so a build for the graphics card (Vulkan or CUDA) can replace the CPU build without changing this crate.
//! With whisper.cpp's CUDA backend beside whisper-cli and the GPU Voice Pack installed, it runs on an NVIDIA card
//! ([`crate::gpu_pack`]); the installer never carries NVIDIA's own files.
//! Only the recognize job goes through it; voice detection and speaker labelling stay with sherpa-onnx, so the heavy
//! pack needs the light pack beside it.
//!
//! Each call writes the stretches of speech as 16 kHz WAV files in a work folder, runs the program once for all of
//! them (so the 1.6 GB model is loaded once per batch, not once per stretch), reads its full JSON output and deletes
//! the files. Words are built from Whisper's tokens with the same rule as Parakeet's, and a word's confidence is the
//! geometric mean of its tokens' probabilities. Whisper's times come from its own token timestamps and are looser
//! than Parakeet's (the spec: "the editor shows them as approximate").
//!
//! Whisper marks a change of voice with a dash, as subtitles do; those dashes are left out. Now and then it writes a
//! whole stretch in lower case with no punctuation; such a stretch is recognized once more with a punctuated stretch
//! of the same recording as its prompt, which brings the sentences back.
//!
//! Whisper can write text over long silences. Only the speech the voice detector found is ever given to it, and
//! the job drops any word that falls outside detected speech ([`crate::job::JobOptions::drop_outside_speech`]).

use crate::pipeline::words_from_tokens;
use crate::{Result, SpeechError, SpeechRecognizer, Word, SAMPLE_RATE};
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// The program's file name.
pub const PROGRAM: &str = "whisper-cli.exe";

/// Where whisper.cpp is: the path given (Settings), `PRISM_WHISPER`, a `whisper` folder beside this program,
/// beside this program, or a `whisper.cpp` folder in the shared model folder.
pub fn find_program(given: Option<&Path>, model_dir: &Path) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(g) = given {
        candidates.push(if g.is_dir() { g.join(PROGRAM) } else { g.to_path_buf() });
    }
    if let Some(e) = std::env::var_os("PRISM_WHISPER").map(PathBuf::from) {
        candidates.push(if e.is_dir() { e.join(PROGRAM) } else { e });
    }
    if let Some(dir) = std::env::current_exe().ok().and_then(|e| e.parent().map(Path::to_path_buf)) {
        candidates.push(dir.join("whisper").join(PROGRAM));
        candidates.push(dir.join(PROGRAM));
    }
    candidates.push(model_dir.join("whisper.cpp").join(PROGRAM));
    candidates.into_iter().find(|p| p.is_file())
}

/// The languages Whisper large-v3 recognizes (ISO 639-1 codes, from whisper.cpp's language table; "haw" and "yue"
/// have no two-letter code and are left out).
pub const WHISPER_LANGUAGES: &[&str] = &[
    "en", "zh", "de", "es", "ru", "ko", "fr", "ja", "pt", "tr", "pl", "ca", "nl", "ar", "sv", "it", "id", "hi", "fi", "vi", "he", "uk", "el", "ms", "cs", "ro",
    "da", "hu", "ta", "no", "th", "ur", "hr", "bg", "lt", "la", "mi", "ml", "cy", "sk", "te", "fa", "lv", "bn", "sr", "az", "sl", "kn", "et", "mk", "br",
    "eu", "is", "hy", "ne", "mn", "bs", "kk", "sq", "sw", "gl", "mr", "pa", "si", "km", "sn", "yo", "so", "af", "oc", "ka", "be", "tg", "sd", "gu", "am",
    "yi", "lo", "uz", "fo", "ht", "ps", "tk", "nn", "mt", "sa", "lb", "my", "bo", "tl", "mg", "as", "tt", "ln", "ha", "ba", "jw", "su",
];

pub struct WhisperCli {
    program: PathBuf,
    model: PathBuf,
    threads: i32,
    work: PathBuf,
    /// The GPU Voice Pack, when whisper-cli should load NVIDIA's runtime from it ([`crate::gpu_pack`]).
    gpu: Option<crate::gpu_pack::GpuPack>,
    /// The end of the last stretch that came back in sentences: the prompt for one that does not.
    sentences: std::sync::Mutex<Option<String>>,
}

/// A prompt for another stretch: the last sentences of `words`, up to 200 characters; none when they are not in
/// sentences.
fn prompt_from(words: &[Word]) -> Option<String> {
    if !in_sentences(words) {
        return None;
    }
    let mut from = words.len();
    let mut len = 0;
    while from > 0 && len + words[from - 1].text.len() < 200 {
        from -= 1;
        len += words[from].text.len() + 1;
    }
    Some(words[from..].iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "))
}

/// Whether a stretch came back in sentences: any punctuation that ends one. A stretch of a few words is not judged.
fn in_sentences(words: &[Word]) -> bool {
    words.len() < 12 || words.iter().any(|w| w.text.contains(['.', '?', '!', '\u{3002}', '\u{ff1f}', '\u{ff01}', '\u{61f}', '\u{964}']))
}

impl WhisperCli {
    /// `work` is a folder the plugin may write its temporary WAV and JSON files in (the project's `temp`).
    pub fn new(program: &Path, model: &Path, threads: i32, work: &Path) -> Result<Self> {
        if !program.is_file() {
            return Err(SpeechError::MissingModel(format!("{} (the whisper.cpp program)", program.display())));
        }
        if !model.is_file() {
            return Err(SpeechError::MissingModel(model.display().to_string()));
        }
        Ok(Self { program: program.into(), model: model.into(), threads: threads.max(1), work: work.into(), gpu: None, sentences: Default::default() })
    }

    /// Run on the graphics card through the GPU Voice Pack: whisper-cli finds NVIDIA's runtime in the pack's folders.
    /// whisper.cpp falls back to the CPU by itself if its CUDA backend cannot start.
    pub fn with_gpu_pack(mut self, pack: crate::gpu_pack::GpuPack) -> Self {
        self.gpu = Some(pack);
        self
    }

    /// The pack this recognizer runs with, if any.
    pub fn gpu_pack(&self) -> Option<&crate::gpu_pack::GpuPack> {
        self.gpu.as_ref()
    }

    /// Recognize the pieces, then once more any that came back without sentences.
    fn run(&self, pieces: &[(&[f32], f64)], language: Option<&str>) -> Result<Vec<Vec<Word>>> {
        let mut all = self.run_once(pieces, language, None)?;
        let mut kept = self.sentences.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(p) = all.iter().filter(|w| w.len() >= 12).filter_map(|w| prompt_from(w)).next_back() {
            *kept = Some(p);
        }
        let flat: Vec<usize> = (0..all.len()).filter(|&i| !in_sentences(&all[i])).collect();
        if let (false, Some(prompt)) = (flat.is_empty(), kept.as_deref()) {
            let again: Vec<(&[f32], f64)> = flat.iter().map(|&i| pieces[i]).collect();
            for (i, words) in flat.into_iter().zip(self.run_once(&again, language, Some(prompt))?) {
                // Kept only when it helped and lost nothing.
                if in_sentences(&words) && words.len() * 10 >= all[i].len() * 9 {
                    all[i] = words;
                }
            }
        }
        Ok(all)
    }

    fn run_once(&self, pieces: &[(&[f32], f64)], language: Option<&str>, prompt: Option<&str>) -> Result<Vec<Vec<Word>>> {
        if pieces.is_empty() {
            return Ok(Vec::new());
        }
        let dir = self.work.join(format!("whisper-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let result = (|| {
            let mut wavs = Vec::new();
            for (i, (samples, _)) in pieces.iter().enumerate() {
                let p = dir.join(format!("piece-{i:04}.wav"));
                write_wav(&p, samples)?;
                wavs.push(p);
            }
            let mut cmd = std::process::Command::new(&self.program);
            cmd.arg("-m").arg(&self.model).args(["-t", &self.threads.to_string(), "-l", language.unwrap_or("auto"), "-ojf", "-np"]);
            if let Some(p) = prompt {
                cmd.arg("--prompt").arg(p);
            }
            for w in &wavs {
                cmd.arg("-f").arg(w);
            }
            if let Some(path) = self.gpu.as_ref().and_then(crate::gpu_pack::path_with) {
                cmd.env("PATH", path);
            }
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
            }
            let out = cmd.output()?;
            if !out.status.success() {
                let err = String::from_utf8_lossy(&out.stderr);
                let tail: Vec<&str> = err.lines().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect();
                return Err(SpeechError::NoResult { what: format!("whisper.cpp (exit {}): {}", out.status.code().unwrap_or(-1), tail.join(" / ")) });
            }
            let mut all = Vec::new();
            for (w, (_, offset)) in wavs.iter().zip(pieces) {
                let json = std::fs::read_to_string(PathBuf::from(format!("{}.json", w.display())))
                    .map_err(|_| SpeechError::NoResult { what: format!("whisper.cpp output for {}", w.display()) })?;
                all.push(words_from_json(&json, *offset)?);
            }
            Ok(all)
        })();
        let _ = std::fs::remove_dir_all(&dir);
        result
    }
}

fn write_wav(path: &Path, samples: &[f32]) -> Result<()> {
    let spec = hound::WavSpec { channels: 1, sample_rate: SAMPLE_RATE, bits_per_sample: 16, sample_format: hound::SampleFormat::Int };
    let mut w = hound::WavWriter::create(path, spec).map_err(|e| SpeechError::Audio(e.to_string()))?;
    for &x in samples {
        w.write_sample((x.clamp(-1.0, 1.0) * 32767.0).round() as i16).map_err(|e| SpeechError::Audio(e.to_string()))?;
    }
    w.finalize().map_err(|e| SpeechError::Audio(e.to_string()))
}

#[derive(Deserialize)]
struct Out {
    #[serde(default)]
    transcription: Vec<Segment>,
}
#[derive(Deserialize)]
struct Segment {
    #[serde(default)]
    tokens: Vec<Token>,
}
#[derive(Deserialize)]
struct Token {
    text: String,
    offsets: Offsets,
    #[serde(default)]
    p: f32,
}
#[derive(Deserialize)]
struct Offsets {
    from: i64,
    to: i64,
}

/// Words from whisper-cli's `-ojf` JSON. Special tokens (`[_BEG_]`, `[_TT_150]` ...) are left out; times are in
/// milliseconds from the start of the piece.
pub fn words_from_json(json: &str, offset: f64) -> Result<Vec<Word>> {
    let out: Out = serde_json::from_str(json).map_err(|e| SpeechError::NoResult { what: format!("whisper.cpp output ({e})") })?;
    let (mut toks, mut ts, mut du, mut lp) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    let all: Vec<&Token> = out.transcription.iter().flat_map(|s| &s.tokens).filter(|t| !t.text.starts_with("[_") && !t.text.trim().is_empty()).collect();
    for (i, t) in all.iter().enumerate() {
        // A dash standing alone before a word marks a change of voice, as in subtitles. (" -5" is a number.)
        if t.text == " -" && all.get(i + 1).is_none_or(|n| !n.text.starts_with(|c: char| c.is_ascii_digit())) {
            continue;
        }
        toks.push(t.text.clone());
        ts.push(t.offsets.from as f32 / 1000.0);
        du.push(((t.offsets.to - t.offsets.from).max(0) as f32 / 1000.0).max(0.02));
        lp.push(t.p.clamp(1e-6, 1.0).ln());
    }
    Ok(words_from_tokens(&toks, &ts, &du, &lp, offset))
}

impl SpeechRecognizer for WhisperCli {
    fn recognize(&self, samples: &[f32], offset: f64, language: Option<&str>) -> Result<Vec<Word>> {
        Ok(self.run(&[(samples, offset)], language)?.pop().unwrap_or_default())
    }

    fn recognize_many(&self, pieces: &[(&[f32], f64)], language: Option<&str>) -> Result<Vec<Vec<Word>>> {
        self.run(pieces, language)
    }

    fn languages(&self) -> &[&'static str] {
        WHISPER_LANGUAGES
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whisper_json_becomes_words() {
        // Cut down from whisper-cli 1.9.5's -ojf output for the two-speaker fixture.
        let json = r#"{"result":{"language":"en"},"transcription":[{"tokens":[
            {"text":"[_BEG_]","offsets":{"from":0,"to":0},"p":0.5},
            {"text":" Thanks","offsets":{"from":490,"to":490},"p":0.82},
            {"text":" for","offsets":{"from":520,"to":740},"p":0.99},
            {"text":" Rivers","offsets":{"from":5420,"to":5530},"p":0.99},
            {"text":"ide","offsets":{"from":5580,"to":5590},"p":1.0},
            {"text":"?","offsets":{"from":5860,"to":5870},"p":0.96},
            {"text":"[_TT_300]","offsets":{"from":6000,"to":6000},"p":0.54}]}]}"#;
        let w = words_from_json(json, 10.0).unwrap();
        assert_eq!(w.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["Thanks", "for", "Riverside?"]);
        assert!((w[0].start - 10.49).abs() < 1e-6);
        assert!((w[1].end - 10.74).abs() < 1e-6);
        assert!((w[0].confidence - 0.82).abs() < 1e-4);
    }

    #[test]
    fn a_dash_for_a_change_of_voice_is_not_a_word() {
        let json = r#"{"transcription":[{"tokens":[
            {"text":" get","offsets":{"from":0,"to":100},"p":0.9},
            {"text":" done","offsets":{"from":200,"to":300},"p":0.9},
            {"text":".","offsets":{"from":300,"to":310},"p":0.9}]},{"tokens":[
            {"text":" -","offsets":{"from":400,"to":410},"p":0.9},
            {"text":" When","offsets":{"from":420,"to":500},"p":0.9},
            {"text":" back","offsets":{"from":600,"to":650},"p":0.9},
            {"text":"-","offsets":{"from":650,"to":660},"p":0.9},
            {"text":"end","offsets":{"from":660,"to":700},"p":0.9}]}]}"#;
        let w = words_from_json(json, 0.0).unwrap();
        assert_eq!(w.iter().map(|x| x.text.as_str()).collect::<Vec<_>>(), ["get", "done.", "When", "back-end"]);
    }

    #[test]
    fn a_stretch_without_sentences_is_known_and_the_prompt_is_the_end_of_one_with_them() {
        let words = |s: &str| -> Vec<Word> { s.split(' ').enumerate().map(|(i, w)| Word { text: w.into(), start: i as f64, end: i as f64 + 0.5, confidence: 1.0 }).collect() };
        let flat = words("what made it go well two weeks ago i was given a whole feature");
        assert!(!in_sentences(&flat) && prompt_from(&flat).is_none());
        assert!(in_sentences(&words("yes i think so")), "too short to judge");
        let good = words("I'm a developer on the billing team. I live in Lisbon, so I'm ahead of most of the team. My mornings are quiet.");
        let p = prompt_from(&good).unwrap();
        assert!(p.len() <= 200 && p.ends_with("My mornings are quiet."));
    }

    #[test]
    fn languages_cover_far_more_than_parakeet() {
        assert!(WHISPER_LANGUAGES.len() > 90);
        assert!(crate::models::PARAKEET_LANGUAGES.iter().all(|l| WHISPER_LANGUAGES.contains(l)));
        assert!(WHISPER_LANGUAGES.contains(&"ja") && WHISPER_LANGUAGES.contains(&"sw"));
    }
}
