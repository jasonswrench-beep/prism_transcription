//! The model packs: which files, from where, under which licence, with which SHA-256.
//!
//! Models live in one shared folder per computer so every suite tool that uses C5 finds the same files
//! (proposed in `CORE-REQUESTS.md`; the core has not fixed the location yet):
//! `%LOCALAPPDATA%\OpenStage\shared-models\speech\`, or the folder named by `PRISM_SPEECH_MODELS`.
//! The full record (licence text, where each file came from) is `docs/MODELS.md`.

use crate::{Result, SpeechError};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub struct ModelFile {
    /// Path under the shared speech-model folder.
    pub path: &'static str,
    pub bytes: u64,
    pub sha256: &'static str,
}

pub struct ModelPack {
    pub id: &'static str,
    pub name: &'static str,
    pub files: &'static [ModelFile],
}

pub const PARAKEET_DIR: &str = "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8";
/// Only for [`crate::sherpa::PyannoteLabeller`], the comparison labeller; not part of the light pack.
pub const SEGMENTATION_DIR: &str = "sherpa-onnx-pyannote-segmentation-3-0";
/// WeSpeaker ResNet34-LM (VoxCeleb, CC BY 4.0) with one metadata entry appended, `feature_normalize_type` =
/// `global-mean`, so sherpa-onnx removes each utterance's feature mean as WeSpeaker models need (docs/MODELS.md).
/// The installer downloads the published file and appends the entry ([`crate::install`]).
pub const EMBEDDING_FILE: &str = "wespeaker_en_voxceleb_resnet34_LM.global-mean.onnx";

/// The light default pack: CPU only, every machine.
pub const LIGHT_PACK: ModelPack = ModelPack {
    id: "light-1",
    name: "Light pack (Parakeet TDT 0.6B v3, WeSpeaker ResNet34-LM, Silero VAD)",
    files: &[
        ModelFile { path: "silero_vad.onnx", bytes: 643_854, sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6" },
        ModelFile { path: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/encoder.int8.onnx", bytes: 652_282_294, sha256: "1afbe69c1ffdabee94755f42e4daf1d93549131a3da11356bda84fcef0f2c479" },
        ModelFile { path: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/decoder.int8.onnx", bytes: 11_845_274, sha256: "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5" },
        ModelFile { path: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/joiner.int8.onnx", bytes: 6_355_277, sha256: "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98" },
        ModelFile { path: "sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/tokens.txt", bytes: 93_939, sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d" },
        ModelFile { path: "wespeaker_en_voxceleb_resnet34_LM.global-mean.onnx", bytes: 26_530_589, sha256: "ce2c5db3fb2c438f1d58de35577c951bc27ea0d41ef74968de4a480a1a59e39b" },
    ],
};

/// Whisper large-v3-turbo for whisper.cpp (MIT), in the shared folder as its publisher names it.
pub const WHISPER_MODEL: &str = "ggml-large-v3-turbo.bin";

/// The heavy optional pack (graphics card recommended): Whisper large-v3-turbo for about 99 languages, run by
/// whisper.cpp ([`crate::whisper`]). It recognizes speech only; voice detection and speaker labels come from the
/// light pack, which must be installed too. Phase 0 found no reason to add community-1 (docs/PHASE0-RESULTS.md):
/// its embedding is the light pack's.
pub const HEAVY_PACK: ModelPack = ModelPack {
    id: "heavy-1",
    name: "Heavy pack (Whisper large-v3-turbo on whisper.cpp)",
    files: &[ModelFile { path: WHISPER_MODEL, bytes: 1_624_555_275, sha256: "1fc70f774d38eb169993ac391eea357ef47c88757ef72ee5943879b7e8e2bc69" }],
};

/// The 25 languages Parakeet TDT 0.6B v3 recognizes (its model card).
pub const PARAKEET_LANGUAGES: &[&str] = &[
    "bg", "hr", "cs", "da", "nl", "en", "et", "fi", "fr", "de", "el", "hu", "it", "lv", "lt", "mt", "pl", "pt", "ro", "sk",
    "sl", "es", "sv", "ru", "uk",
];

/// The shared speech-model folder.
pub fn default_model_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("PRISM_SPEECH_MODELS") {
        return PathBuf::from(p);
    }
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).or_else(mac_support_dir).unwrap_or_else(|| PathBuf::from("."));
    base.join("OpenStage").join("shared-models").join("speech")
}

/// `~/Library/Application Support` on a Mac, which has no `%LOCALAPPDATA%`.
fn mac_support_dir() -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        std::env::var_os("HOME").map(|h| PathBuf::from(h).join("Library").join("Application Support"))
    } else {
        None
    }
}

/// Check that every file of a pack is there with the right size; with `hash`, also the SHA-256 (slower: the
/// Parakeet encoder alone is 650 MB). Returns the first problem found.
pub fn verify(pack: &ModelPack, dir: &Path, hash: bool) -> Result<()> {
    for f in pack.files {
        let p = dir.join(f.path);
        let meta = match std::fs::metadata(&p) {
            Ok(m) if m.is_file() => m,
            Ok(_) => return Err(SpeechError::MissingModel(format!("{} (a folder is there, not the file)", p.display()))),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(SpeechError::MissingModel(p.display().to_string())),
            Err(e) => return Err(SpeechError::UnreadableModel { path: p.display().to_string(), reason: e.to_string() }),
        };
        if meta.len() != f.bytes {
            return Err(SpeechError::WrongModelFile(format!("{} is {} bytes; it should be {}", p.display(), meta.len(), f.bytes)));
        }
        if hash {
            let got = sha256_file(&p)?;
            if got != f.sha256 {
                return Err(SpeechError::WrongModelFile(format!("{} has SHA-256 {got}; it should be {}", p.display(), f.sha256)));
            }
        }
    }
    Ok(())
}

pub fn sha256_file(path: &Path) -> Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hasher.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    const PACK: ModelPack = ModelPack {
        id: "test-1",
        name: "Test pack",
        files: &[
            ModelFile { path: "a.onnx", bytes: 3, sha256: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad" },
            ModelFile { path: "sub/b.txt", bytes: 2, sha256: "" },
        ],
    };

    /// The check names the file that is missing, the wrong size, or a folder, so the app can say why the pack is
    /// "not installed" (alpha 3 said only that).
    #[test]
    fn verify_names_the_file_and_what_is_wrong_with_it() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("a.onnx");
        let b = dir.path().join("sub").join("b.txt");

        let e = verify(&PACK, dir.path(), false).unwrap_err().to_string();
        assert!(e.starts_with("a model file is missing: ") && e.ends_with("a.onnx"), "{e}");

        std::fs::write(&a, b"abc").unwrap();
        let e = verify(&PACK, dir.path(), false).unwrap_err().to_string();
        assert!(e.starts_with("a model file is missing: ") && e.ends_with("b.txt"), "{e}");

        std::fs::create_dir_all(&b).unwrap();
        let e = verify(&PACK, dir.path(), false).unwrap_err().to_string();
        assert!(e.contains("b.txt (a folder is there, not the file)"), "{e}");

        std::fs::remove_dir(&b).unwrap();
        std::fs::write(&b, b"abcd").unwrap();
        let e = verify(&PACK, dir.path(), false).unwrap_err().to_string();
        assert!(e.starts_with("a model file is the wrong size or damaged: "), "{e}");
        assert!(e.ends_with("b.txt is 4 bytes; it should be 2"), "{e}");

        std::fs::write(&b, b"ab").unwrap();
        assert!(verify(&PACK, dir.path(), false).is_ok());

        std::fs::write(&a, b"abd").unwrap();
        let e = verify(&PACK, dir.path(), true).unwrap_err().to_string();
        assert!(e.contains("a.onnx has SHA-256 ") && e.contains("; it should be ba7816bf"), "{e}");
    }
}
