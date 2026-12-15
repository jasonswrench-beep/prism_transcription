//! One transcription job: detect voice, recognize chunk by chunk, label speakers, make turns (T2).
//!
//! Long files are cut at silences into chunks so memory stays flat, and a checkpoint file records each finished
//! chunk, so a job that was cancelled or crashed resumes from the last finished chunk. The checkpoint is keyed by a
//! string the caller builds from everything that changes the result (the recording's SHA-256, the pack, the
//! options); a checkpoint with another key is ignored and replaced.

use crate::pipeline::{self, Chunk, Turn};
use crate::{Result, SpeakerLabeler, SpeakerSpan, SpeechError, SpeechRecognizer, SpeechSpan, VoiceDetector, Word, SAMPLE_RATE};
use serde::{Deserialize, Serialize};
use std::path::Path;

pub const CHECKPOINT_VERSION: u32 = 1;

#[derive(Clone, Debug)]
pub struct JobOptions {
    pub language: Option<String>,
    pub expected_speakers: Option<u32>,
    /// Longest chunk, seconds.
    pub chunk_seconds: f64,
    /// A wordless stretch of at least this many seconds inside a chunk is recognized again (phase 0, problem 1).
    pub regap_seconds: f64,
    /// Label speakers at all (false for a file with one known speaker, or one track of a multi-track file).
    pub label_speakers: bool,
    /// Chunks given to the recognizer in one call: 1 for engines inside this program, more for one that runs as a
    /// separate program and loads its model on every call (whisper.cpp). Batches of more than one skip the
    /// wordless-stretch check, which is for Parakeet.
    pub batch: usize,
    /// Drop every word that does not touch detected speech (within 0.3 s): the guard against Whisper writing text
    /// over silence.
    pub drop_outside_speech: bool,
    /// The recognizer's word times are loose (Whisper's): a speaker change a word or two from the end of a sentence
    /// goes to the sentence's end ([`pipeline::changes_at_sentence_ends`]).
    pub loose_times: bool,
}

impl Default for JobOptions {
    fn default() -> Self {
        Self { language: None, expected_speakers: None, chunk_seconds: 30.0, regap_seconds: 1.5, label_speakers: true, batch: 1, drop_outside_speech: false, loose_times: false }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(tag = "stage", rename_all = "snake_case")]
pub enum Progress {
    DetectVoice,
    Recognize { done: usize, total: usize, seconds: f64 },
    LabelSpeakers,
    Finished,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Checkpoint {
    version: u32,
    key: String,
    speech: Vec<SpeechSpan>,
    chunks: Vec<Chunk>,
    /// One entry per chunk; `None` until the chunk is recognized.
    words: Vec<Option<Vec<Word>>>,
    speakers: Option<Vec<SpeakerSpan>>,
}

/// Where a job keeps its checkpoint. It holds recognised words, so a password-protected project seals it.
pub trait Store {
    fn load(&self) -> Option<Vec<u8>>;
    fn save(&self, data: &[u8]) -> Result<()>;
    fn clear(&self);
}

/// A checkpoint in a plain file.
impl Store for Path {
    fn load(&self) -> Option<Vec<u8>> {
        std::fs::read(self).ok()
    }

    fn save(&self, data: &[u8]) -> Result<()> {
        let tmp = self.with_extension("saving");
        std::fs::write(&tmp, data)?;
        std::fs::rename(&tmp, self)?;
        Ok(())
    }

    fn clear(&self) {
        let _ = std::fs::remove_file(self);
    }
}

impl Checkpoint {
    fn load(store: &(impl Store + ?Sized), key: &str) -> Option<Self> {
        let c: Checkpoint = serde_json::from_slice(&store.load()?).ok()?;
        (c.version == CHECKPOINT_VERSION && c.key == key && c.words.len() == c.chunks.len()).then_some(c)
    }

    fn save(&self, store: &(impl Store + ?Sized)) -> Result<()> {
        store.save(&serde_json::to_vec(self).map_err(|e| SpeechError::Io(std::io::Error::other(e)))?)
    }
}

pub struct JobOutput {
    pub speech: Vec<SpeechSpan>,
    pub speaker_spans: Vec<SpeakerSpan>,
    pub turns: Vec<Turn>,
    /// How many chunks came from the checkpoint rather than being recognized now.
    pub resumed_chunks: usize,
}

/// Run the job on 16 kHz mono `samples`. `progress` returns false to cancel; the checkpoint stays, so the next run
/// with the same key carries on. The checkpoint is removed when the job finishes.
pub fn run(
    samples: &[f32],
    vad: &dyn VoiceDetector,
    asr: &dyn SpeechRecognizer,
    labeller: &dyn SpeakerLabeler,
    opts: &JobOptions,
    checkpoint: &(impl Store + ?Sized),
    key: &str,
    progress: &mut dyn FnMut(Progress) -> bool,
) -> Result<JobOutput> {
    let duration = samples.len() as f64 / SAMPLE_RATE as f64;
    let mut cp = match Checkpoint::load(checkpoint, key) {
        Some(c) => c,
        None => {
            if !progress(Progress::DetectVoice) {
                return Err(SpeechError::Cancelled);
            }
            let speech = vad.detect(samples)?;
            let chunks = pipeline::chunks_from_speech(&speech, opts.chunk_seconds, 0.25, duration);
            let c = Checkpoint { version: CHECKPOINT_VERSION, key: key.into(), words: vec![None; chunks.len()], speech, chunks, speakers: None };
            c.save(checkpoint)?;
            c
        }
    };
    let resumed = cp.words.iter().filter(|w| w.is_some()).count();
    let total = cp.chunks.len();
    let batch = opts.batch.max(1);
    let mut i = 0;
    while i < total {
        if cp.words[i].is_some() {
            i += 1;
            continue;
        }
        let done = cp.words.iter().filter(|w| w.is_some()).count();
        if !progress(Progress::Recognize { done, total, seconds: cp.chunks[i].start }) {
            return Err(SpeechError::Cancelled);
        }
        if batch == 1 {
            let w = pipeline::recognize_chunk(asr, samples, cp.chunks[i], opts.language.as_deref(), opts.regap_seconds)?;
            cp.words[i] = Some(w);
            i += 1;
        } else {
            let todo: Vec<usize> = (i..total).filter(|k| cp.words[*k].is_none()).take(batch).collect();
            let sr = SAMPLE_RATE as f64;
            let slice = |c: Chunk| &samples[((c.start * sr) as usize).min(samples.len())..((c.end * sr) as usize).min(samples.len())];
            let pieces: Vec<(&[f32], f64)> = todo.iter().map(|k| (slice(cp.chunks[*k]), cp.chunks[*k].start)).collect();
            let got = asr.recognize_many(&pieces, opts.language.as_deref())?;
            for (k, w) in todo.iter().zip(got) {
                cp.words[*k] = Some(w);
            }
            i = todo.last().map(|k| k + 1).unwrap_or(total);
        }
        cp.save(checkpoint)?;
    }
    if !progress(Progress::Recognize { done: total, total, seconds: duration }) {
        return Err(SpeechError::Cancelled);
    }
    let speaker_spans = match cp.speakers.clone() {
        Some(s) => s,
        None if opts.label_speakers => {
            if !progress(Progress::LabelSpeakers) {
                return Err(SpeechError::Cancelled);
            }
            let s = labeller.label_speech(samples, &cp.speech, opts.expected_speakers)?;
            cp.speakers = Some(s.clone());
            cp.save(checkpoint)?;
            s
        }
        None => Vec::new(),
    };
    let mut words: Vec<Word> = cp.words.iter().flatten().flatten().cloned().collect();
    words.sort_by(|a, b| a.start.total_cmp(&b.start));
    if opts.drop_outside_speech {
        words.retain(|w| cp.speech.iter().any(|s| w.end >= s.start - 0.3 && w.start <= s.end + 0.3));
    }
    let mut labels = if speaker_spans.is_empty() { vec![0; words.len()] } else { pipeline::speakers_for_words(&words, &speaker_spans) };
    if opts.loose_times {
        pipeline::changes_at_sentence_ends(&words, &mut labels);
    }
    let turns = pipeline::turns(words, &labels);
    checkpoint.clear();
    progress(Progress::Finished);
    Ok(JobOutput { speech: cp.speech, speaker_spans, turns, resumed_chunks: resumed })
}

/// For a recording whose speakers are already known (one track): labels nothing.
pub struct NoSpeakers;

impl SpeakerLabeler for NoSpeakers {
    fn label(&self, _: &[f32], _: Option<u32>) -> Result<Vec<SpeakerSpan>> {
        Ok(Vec::new())
    }
}

/// A voice detector that keeps only the 20 ms frames of `mask` (one microphone's own speaker, from
/// [`pipeline::dominance_masks`]), so a voice heard through another person's microphone is not recognized twice.
pub struct MaskedVad<'a> {
    pub inner: &'a dyn VoiceDetector,
    pub mask: Vec<bool>,
}

impl VoiceDetector for MaskedVad<'_> {
    fn detect(&self, samples: &[f32]) -> Result<Vec<SpeechSpan>> {
        Ok(pipeline::mask_spans(&self.inner.detect(samples)?, &self.mask, 0.25))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    /// Speech everywhere the signal is not zero, in 1-second blocks.
    struct BlockVad;
    impl VoiceDetector for BlockVad {
        fn detect(&self, s: &[f32]) -> Result<Vec<SpeechSpan>> {
            Ok(s.chunks(16_000)
                .enumerate()
                .filter(|(_, b)| b.iter().any(|x| *x != 0.0))
                .map(|(i, _)| SpeechSpan { start: i as f64 + 0.1, end: i as f64 + 0.9 })
                .collect())
        }
    }

    /// One word per call per second of input, counting how often it is called.
    struct CountingAsr<'a>(&'a Cell<usize>);
    impl SpeechRecognizer for CountingAsr<'_> {
        fn recognize(&self, s: &[f32], offset: f64, _: Option<&str>) -> Result<Vec<Word>> {
            self.0.set(self.0.get() + 1);
            let n = (s.len() as f64 / 16_000.0).round().max(1.0) as usize;
            Ok((0..n).map(|i| Word { text: format!("w{:.0}", offset + i as f64), start: offset + i as f64 + 0.3, end: offset + i as f64 + 0.6, confidence: 1.0 }).collect())
        }
        fn languages(&self) -> &[&'static str] {
            &["en"]
        }
    }

    struct TwoHalves;
    impl SpeakerLabeler for TwoHalves {
        fn label(&self, s: &[f32], _: Option<u32>) -> Result<Vec<SpeakerSpan>> {
            let mid = s.len() as f64 / 32_000.0;
            Ok(vec![SpeakerSpan { start: 0.0, end: mid, speaker: 0 }, SpeakerSpan { start: mid, end: mid * 2.0, speaker: 1 }])
        }
    }

    #[test]
    fn cancel_then_resume_from_the_last_finished_chunk() {
        let d = tempfile::tempdir().unwrap();
        let cp = d.path().join("job.json");
        let samples = vec![0.1f32; 16_000 * 40];
        let opts = JobOptions { chunk_seconds: 5.0, ..Default::default() };
        let calls = Cell::new(0);
        let asr = CountingAsr(&calls);

        // Cancel when the third chunk is about to start.
        let r = run(&samples, &BlockVad, &asr, &TwoHalves, &opts, cp.as_path(), "key-1", &mut |p| !matches!(p, Progress::Recognize { done: 2, .. }));
        assert!(matches!(r, Err(SpeechError::Cancelled)));
        assert!(cp.exists(), "the checkpoint stays after a cancel");
        let first = calls.get();

        // The next run carries on: it does not hear the first two chunks again.
        let out = run(&samples, &BlockVad, &asr, &TwoHalves, &opts, cp.as_path(), "key-1", &mut |_| true).unwrap();
        assert_eq!(out.resumed_chunks, 2);
        let total_chunks = out.speech.len().div_ceil(5);
        assert!(calls.get() - first <= total_chunks - 2 + 1, "only the remaining chunks were recognized");
        assert!(!cp.exists(), "the checkpoint is removed when the job finishes");
        let words: Vec<&Word> = out.turns.iter().flat_map(|t| &t.words).collect();
        assert!(words.windows(2).all(|p| p[0].start <= p[1].start), "word times only go forward");
        assert_eq!(out.turns.len(), 2, "two speakers, two turns");
    }

    #[test]
    fn a_checkpoint_for_another_key_is_ignored() {
        let d = tempfile::tempdir().unwrap();
        let cp = d.path().join("job.json");
        let samples = vec![0.1f32; 16_000 * 12];
        let opts = JobOptions { chunk_seconds: 5.0, ..Default::default() };
        let calls = Cell::new(0);
        let asr = CountingAsr(&calls);
        let _ = run(&samples, &BlockVad, &asr, &TwoHalves, &opts, cp.as_path(), "a", &mut |p| !matches!(p, Progress::Recognize { done: 1, .. }));
        let out = run(&samples, &BlockVad, &asr, &TwoHalves, &opts, cp.as_path(), "b", &mut |_| true).unwrap();
        assert_eq!(out.resumed_chunks, 0);
    }

    /// Counts calls of the batch method; words land in silence too, to be dropped.
    struct BatchAsr<'a>(&'a Cell<usize>);
    impl SpeechRecognizer for BatchAsr<'_> {
        fn recognize(&self, _: &[f32], _: f64, _: Option<&str>) -> Result<Vec<Word>> {
            unreachable!("a batching engine is only called through recognize_many")
        }
        fn recognize_many(&self, pieces: &[(&[f32], f64)], _: Option<&str>) -> Result<Vec<Vec<Word>>> {
            self.0.set(self.0.get() + 1);
            Ok(pieces.iter().map(|(_, o)| vec![Word { text: "said".into(), start: o + 0.3, end: o + 0.6, confidence: 1.0 }, Word { text: "ghost".into(), start: 500.0, end: 501.0, confidence: 1.0 }]).collect())
        }
        fn languages(&self) -> &[&'static str] {
            &["en"]
        }
    }

    #[test]
    fn batches_load_the_model_once_per_batch_and_silence_is_dropped() {
        let d = tempfile::tempdir().unwrap();
        let cp = d.path().join("job.json");
        let samples = vec![0.1f32; 16_000 * 40];
        let opts = JobOptions { chunk_seconds: 5.0, batch: 4, drop_outside_speech: true, label_speakers: false, ..Default::default() };
        let calls = Cell::new(0);
        let out = run(&samples, &BlockVad, &BatchAsr(&calls), &NoSpeakers, &opts, cp.as_path(), "k", &mut |_| true).unwrap();
        let chunks = out.speech.len().div_ceil(5);
        assert_eq!(calls.get(), chunks.div_ceil(4), "{chunks} chunks in batches of 4");
        let words: Vec<&Word> = out.turns.iter().flat_map(|t| &t.words).collect();
        assert!(words.iter().all(|w| w.text == "said"), "the word written over silence was dropped");
        assert_eq!(words.len(), chunks);
    }

    #[test]
    fn a_masked_detector_keeps_only_its_frames() {
        let samples = vec![0.1f32; 16_000 * 3];
        let mut mask = vec![false; 150];
        mask[50..100].iter_mut().for_each(|m| *m = true); // the second second
        let v = MaskedVad { inner: &BlockVad, mask };
        let spans = v.detect(&samples).unwrap();
        assert_eq!(spans.len(), 1);
        assert!((spans[0].start - 1.1).abs() < 1e-9 && (spans[0].end - 1.9).abs() < 1e-9, "{spans:?}");
    }
}
