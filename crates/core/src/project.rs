//! A project is one folder (T1):
//!
//! ```text
//! <folder>/project.prismtranscribe   the project file (JSON)
//! <folder>/transcripts/<id>.json     one transcript per media file (<id>.locked when password protected)
//! <folder>/media/                    copies of recordings, only when "Copy media into project" is chosen
//! <folder>/temp/                     16 kHz copies, job checkpoints; emptied when jobs end ("Clean up")
//! <folder>/cache/                    waveform peaks and playback copies; can always be rebuilt
//! ```
//!
//! By default the project links to the original recordings (open decision 6). The original is never modified; its
//! SHA-256 is stored at import and checked when the project opens.

use crate::crypt::{self, CryptError, Lock};
use crate::local;
use crate::model::{ModelError, Transcript};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};

pub const PROJECT_FILE: &str = "project.prismtranscribe";
pub const PROJECT_FORMAT: &str = "Prism Transcribe project";
pub const PROJECT_SCHEMA_VERSION: u32 = 1;

/// How the message for a recording that is gone starts, so a failure that says it can be told once the file is back.
pub const MISSING: &str = "the recording is not at";

#[derive(Debug, thiserror::Error)]
pub enum ProjectError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{path} is not a Prism Transcribe project file")]
    NotAProject { path: String },
    #[error("there is no Prism Transcribe project in {dir}: choose the folder that holds its project.prismtranscribe file, or start a new project")]
    NoProjectHere { dir: String },
    #[error("this project was written by a newer Prism Transcribe (schema {0}); update the app to open it")]
    NewerSchema(u32),
    #[error("the project file is damaged: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Transcript(#[from] ModelError),
    #[error("there is no media file with id {0} in this project")]
    NoSuchMedia(String),
    #[error("a project already exists in {0}")]
    Exists(String),
    #[error("{0} has a transcript, so it stays in the project")]
    HasTranscript(String),
    #[error("{MISSING} {place}: it was moved, renamed or deleted, or its drive is not connected. Put {label} back there, or use Choose file to say where it is now")]
    MediaMissing { label: String, place: String },
    #[error("this project is password protected; unlock it with its password first")]
    Locked,
    #[error("the project file is damaged: \"{0}\" is not a recording's id")]
    BadId(String),
    #[error("the transcript of {id} says it belongs to another recording, so it was not used")]
    WrongTranscript { id: String },
    #[error("{label} is not linked: {why}")]
    NotLinked { label: String, why: NotLinked },
    #[error("a recording on a network address cannot be linked: choose Copy media into project, or copy the recording to this computer first")]
    NetworkLink,
    #[error("this project had a password and no longer has one. Nothing is saved without it until you say so in the recordings list")]
    ProtectionRemoved,
    #[error("{0}'s transcript is still sealed with a password this project no longer has, so it was not replaced")]
    StillSealed(String),
    #[error("the {0} folder is a link to another place, so nothing in it was deleted")]
    LinkedFolder(String),
    #[error("{0}")]
    Crypt(#[from] CryptError),
}

pub type Result<T> = std::result::Result<T, ProjectError>;

/// Why a recording the project names is not opened. A project can come from someone else, so where it says a
/// recording is decides nothing on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NotLinked {
    /// A network address, or anything else that is not a plain place on a drive or inside the project: opening it
    /// could make Windows sign in to a server the project chose. Never opened.
    Network,
    /// A place on this computer that nobody here has linked or agreed to yet.
    Unconfirmed,
}

impl std::fmt::Display for NotLinked {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            NotLinked::Network => "the project names a place that is not on one of this computer's drives, which is never opened. Choose the recording's file",
            NotLinked::Unconfirmed => "the project names a file on this computer that nobody here has agreed to use. Agree in the recordings list, or choose the file",
        })
    }
}

/// A recording's id: F and digits. Ids become file names, so nothing else is let in.
pub fn is_media_id(id: &str) -> bool {
    id.strip_prefix('F').is_some_and(|n| (1..=9).contains(&n.len()) && n.bytes().all(|b| b.is_ascii_digit()))
}

fn check_id(id: &str) -> Result<()> {
    if is_media_id(id) {
        Ok(())
    } else {
        Err(ProjectError::BadId(id.into()))
    }
}

enum Place {
    /// `C:\...`: on a drive with a letter.
    Drive,
    /// Inside the project folder.
    Inside,
    Elsewhere,
}

/// What kind of place a project file's `source` is, from its text alone; nothing is opened or asked about.
fn place(source: &str) -> Place {
    let b = source.as_bytes();
    let sep = |c: u8| c == b'/' || c == b'\\';
    if b.is_empty() || source.chars().any(|c| c.is_control()) {
        return Place::Elsewhere;
    }
    if cfg!(windows) {
        if b.len() > 3 && b[0].is_ascii_alphabetic() && b[1] == b':' && sep(b[2]) && !sep(b[3]) && !source[3..].contains(':') {
            return Place::Drive;
        }
    } else if b[0] == b'/' && b.get(1) != Some(&b'/') {
        return Place::Drive;
    }
    // ".." and what Windows may read as it (".. ", "...").
    let up = |part: &str| !part.is_empty() && part != "." && part.trim_matches(['.', ' ']).is_empty();
    if sep(b[0]) || source.contains(':') || source.split(['/', '\\']).any(up) {
        return Place::Elsewhere;
    }
    Place::Inside
}

/// A place as a person reads it, without Windows' `\\?\` prefix.
fn plain(p: &Path) -> String {
    let s = p.display().to_string();
    s.strip_prefix(r"\\?\").map(String::from).unwrap_or(s)
}

/// The text a link to `original` (canonically `canonical`) is stored as. A mapped drive keeps its letter: Windows
/// gives the network address behind it, which is not stored or opened.
fn link_text(original: &Path, canonical: &Path) -> Result<String> {
    let plain = |p: &Path| {
        let s = p.to_string_lossy().into_owned();
        match s.strip_prefix(r"\\?\") {
            Some(rest) if !rest.starts_with(r"UNC\") => rest.to_string(),
            _ => s,
        }
    };
    [plain(canonical), plain(&std::path::absolute(original)?)].into_iter().find(|s| matches!(place(s), Place::Drive)).ok_or(ProjectError::NetworkLink)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MediaStatus {
    #[default]
    Imported,
    Transcribing,
    Transcribed,
    Failed,
}

/// The optional fields asked at import (T1), plus what the import measured.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ImportFields {
    /// A short label such as INT-07.
    #[serde(default)]
    pub label: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub date: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interviewer: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expected_speakers: Option<u32>,
    /// ISO 639-1, or None for automatic.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The Advanced panel (T2): which model pack to use, `light-1` or `heavy-1`; `None` picks the light pack, or the
    /// heavy one when the language is outside the light pack's.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pack: Option<String>,
    /// One microphone per person (T1): transcribe track by track, or channel by channel, each a known speaker.
    #[serde(default, skip_serializing_if = "TrackMode::is_mixed")]
    pub tracks: TrackMode,
}

/// How the people in a recording are separated.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TrackMode {
    /// Everyone in one mix: speakers are found by diarization.
    #[default]
    Mixed,
    /// One audio track per person.
    Tracks,
    /// One channel per person (a two-microphone recorder's left and right, a multichannel WAV).
    Channels,
}

impl TrackMode {
    pub fn is_mixed(&self) -> bool {
        *self == TrackMode::Mixed
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MediaFile {
    pub id: String,
    #[serde(flatten)]
    pub fields: ImportFields,
    /// Where the recording is: absolute for a link, relative to the project folder for a copy.
    pub source: String,
    pub copied: bool,
    pub sha256: String,
    pub bytes: u64,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub has_video: bool,
    /// How many audio tracks the file has, and the first track's channels (0 when not known), so the Advanced panel
    /// can offer to transcribe one microphone at a time.
    #[serde(default)]
    pub audio_tracks: u32,
    #[serde(default)]
    pub channels: u32,
    pub imported: String,
    #[serde(default)]
    pub status: MediaStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

/// The notation menu's entries when a project starts (T4); the list is editable per project. `hh:mm:ss` is
/// replaced by the playback time when inserted, and `…` marks where the cursor goes.
pub fn default_notation() -> Vec<String> {
    ["[inaudible hh:mm:ss]", "[unclear: …]", "[crosstalk]", "[laughter]", "[pause]", "[redacted]"].map(String::from).to_vec()
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProjectFile {
    pub format: String,
    pub schema_version: u32,
    /// A random id, so a key file (T6) can tell which project it belongs to. Given on create, or on the first open
    /// of a project made before phase 4.
    #[serde(default)]
    pub id: String,
    pub name: String,
    pub created: String,
    #[serde(default)]
    pub files: Vec<MediaFile>,
    #[serde(default = "default_notation")]
    pub notation: Vec<String>,
    /// The project word list (T4, T6): pseudonyms, field terms and words the suggestions pass was told are not
    /// names. Never suggested as names.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub word_list: Vec<String>,
    /// Set when the transcripts are password protected (open decision 7); see [`crate::crypt`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lock: Option<Lock>,
    /// The batch queue (T8).
    #[serde(default, skip_serializing_if = "crate::queue::Queue::is_unused")]
    pub queue: crate::queue::Queue,
}

/// A new random project id (hex).
pub fn new_id() -> String {
    let mut b = [0u8; 8];
    getrandom::getrandom(&mut b).expect("the operating system's random number source");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// What opening a project found about one recording.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum MediaCheck {
    Unchanged,
    /// The file is there but its SHA-256 differs from the one stored at import.
    Changed { sha256: String },
    Missing,
    /// Not opened, so nothing is known about the file.
    NotLinked { why: NotLinked },
}

pub struct Project {
    pub dir: PathBuf,
    pub file: ProjectFile,
}

pub fn now() -> String {
    chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true)
}

/// Today's date on this computer's clock, for documents a person reads (YYYY-MM-DD).
pub fn today() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

/// Write a file so that a crash leaves either the old or the new contents, never half of one.
pub fn write_atomic(path: &Path, contents: &[u8]) -> std::io::Result<()> {
    let tmp = path.with_extension(format!("{}.saving", path.extension().and_then(|e| e.to_str()).unwrap_or("tmp")));
    {
        use std::io::Write;
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(contents)?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

/// A symbolic link or a junction. (A file OneDrive keeps in the cloud is neither.)
fn is_link(p: &Path) -> bool {
    std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_symlink())
}

fn sealed_file(p: &Path) -> bool {
    let mut start = [0u8; crypt::MAGIC.len()];
    std::fs::File::open(p).and_then(|mut f| f.read_exact(&mut start)).is_ok() && crypt::is_sealed(&start)
}

fn remove_if_there(p: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(p) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

pub fn sha256_file(path: &Path) -> std::io::Result<(String, u64)> {
    let mut f = std::fs::File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 1 << 20];
    let mut n_total = 0u64;
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        n_total += n as u64;
        h.update(&buf[..n]);
    }
    Ok((h.finalize().iter().map(|b| format!("{b:02x}")).collect(), n_total))
}

/// Remove the files in `dir` that belong to one recording (`<id>.something`).
fn remove_for(dir: &Path, id: &str, which: impl Fn(&str) -> bool) -> Result<()> {
    if is_link(dir) {
        return Err(ProjectError::LinkedFolder(dir.file_name().unwrap_or_default().to_string_lossy().into_owned()));
    }
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if name.split('.').next() == Some(id) && which(&name) {
            remove_if_there(&e.path())?;
        }
    }
    Ok(())
}

impl Project {
    pub fn create(dir: &Path, name: &str) -> Result<Self> {
        if dir.join(PROJECT_FILE).exists() {
            return Err(ProjectError::Exists(dir.display().to_string()));
        }
        std::fs::create_dir_all(dir.join("transcripts"))?;
        std::fs::create_dir_all(dir.join("temp"))?;
        let p = Project {
            dir: dir.to_path_buf(),
            file: ProjectFile {
                format: PROJECT_FORMAT.into(),
                schema_version: PROJECT_SCHEMA_VERSION,
                id: new_id(),
                name: name.into(),
                created: now(),
                files: Vec::new(),
                notation: default_notation(),
                word_list: Vec::new(),
                lock: None,
                queue: Default::default(),
            },
        };
        p.save()?;
        Ok(p)
    }

    /// Open a project from its folder or its project file.
    pub fn open(path: &Path) -> Result<Self> {
        let p = Project::open_file(path)?;
        if p.file.id.is_empty() {
            // A project from before phase 4: give it its id once, under the lock that guards the project file.
            return Project::update(&p.dir, |q| Ok(Project { dir: q.dir.clone(), file: q.file.clone() }));
        }
        Ok(p)
    }

    fn open_file(path: &Path) -> Result<Self> {
        let (dir, file) = if path.is_dir() { (path.to_path_buf(), path.join(PROJECT_FILE)) } else { (path.parent().unwrap_or(Path::new(".")).to_path_buf(), path.to_path_buf()) };
        let text = match std::fs::read_to_string(&file) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(ProjectError::NoProjectHere { dir: dir.display().to_string().trim_start_matches(r"\\?\").to_string() }),
            r => r?,
        };
        let v: serde_json::Value = serde_json::from_str(&text)?;
        if v.get("format").and_then(|f| f.as_str()) != Some(PROJECT_FORMAT) {
            return Err(ProjectError::NotAProject { path: file.display().to_string() });
        }
        let version = v.get("schema_version").and_then(|n| n.as_u64()).unwrap_or(0) as u32;
        if version > PROJECT_SCHEMA_VERSION {
            return Err(ProjectError::NewerSchema(version));
        }
        let pf: ProjectFile = serde_json::from_value(v)?;
        pf.files.iter().map(|m| &m.id).chain(pf.queue.items.iter().map(|i| &i.id)).try_for_each(|id| check_id(id))?;
        std::fs::create_dir_all(dir.join("transcripts"))?;
        std::fs::create_dir_all(dir.join("temp"))?;
        Ok(Project { dir, file: pf })
    }

    pub fn save(&self) -> Result<()> {
        write_atomic(&self.dir.join(PROJECT_FILE), (serde_json::to_string_pretty(&self.file)? + "\n").as_bytes())?;
        Ok(())
    }

    pub fn temp_dir(&self) -> PathBuf {
        self.dir.join("temp")
    }

    /// Things kept between sessions that can always be rebuilt: waveform peaks, playback copies.
    pub fn cache_dir(&self) -> PathBuf {
        self.dir.join("cache")
    }

    pub fn media(&self, id: &str) -> Result<&MediaFile> {
        self.file.files.iter().find(|m| m.id == id).ok_or_else(|| ProjectError::NoSuchMedia(id.into()))
    }

    pub fn media_mut(&mut self, id: &str) -> Result<&mut MediaFile> {
        self.file.files.iter_mut().find(|m| m.id == id).ok_or_else(|| ProjectError::NoSuchMedia(id.into()))
    }

    /// The recording's path on disk, or why it is not to be opened. Every use of a recording goes through here, and
    /// nothing outside this computer is touched to decide: a place inside the project (not through a link), or one on
    /// a drive that the person here linked or agreed to.
    pub fn media_path(&self, m: &MediaFile) -> Result<PathBuf> {
        match self.link_state(m) {
            Ok(p) => Ok(p),
            Err(why) => Err(ProjectError::NotLinked { label: m.fields.label.clone(), why }),
        }
    }

    fn link_state(&self, m: &MediaFile) -> std::result::Result<PathBuf, NotLinked> {
        match place(&m.source) {
            Place::Drive if local::link_agreed(&self.file.id, &m.source) => Ok(PathBuf::from(&m.source)),
            Place::Drive => Err(NotLinked::Unconfirmed),
            Place::Elsewhere => Err(NotLinked::Network),
            Place::Inside => {
                let mut p = self.dir.clone();
                for part in m.source.split(['/', '\\']).filter(|x| !x.is_empty()) {
                    p.push(part);
                    if is_link(&p) {
                        return Err(NotLinked::Network);
                    }
                }
                Ok(p)
            }
        }
    }

    /// [`Project::media_path`], and the file is there to be read.
    pub fn recording(&self, m: &MediaFile) -> Result<PathBuf> {
        let p = self.media_path(m)?;
        if p.is_file() {
            return Ok(p);
        }
        Err(ProjectError::MediaMissing { label: m.fields.label.clone(), place: plain(&p) })
    }

    /// The recordings that are linked but not there now: (id, where they were expected).
    pub fn missing(&self) -> Vec<(String, String)> {
        self.file.files.iter().filter_map(|m| self.link_state(m).ok().filter(|p| !p.is_file()).map(|p| (m.id.clone(), plain(&p)))).collect()
    }

    /// Let go of failures whose cause is gone: a recording that is back where it was expected, or one that needed
    /// FFmpeg when FFmpeg is here now (`ffmpeg`). The file can be transcribed again, and its failed place in the queue
    /// goes. True when anything changed.
    ///
    /// Up to 1.0.1 a missing recording failed with the FFmpeg message, so that message on a kind of file that never
    /// needs FFmpeg is the same failure.
    pub fn settle(&mut self, ffmpeg: bool) -> bool {
        let cured = |error: &str, source: &str| {
            let native = Path::new(source).extension().and_then(|e| e.to_str()).is_some_and(|e| ["wav", "mp3", "m4a", "aac", "flac", "ogg"].contains(&e.to_ascii_lowercase().as_str()));
            error.starts_with(MISSING) || (error.starts_with("this file needs FFmpeg") && (ffmpeg || native))
        };
        let there: Vec<(String, String)> = self.file.files.iter().filter(|m| self.link_state(m).is_ok_and(|p| p.is_file())).map(|m| (m.id.clone(), m.source.clone())).collect();
        let mut changed = false;
        for (id, source) in there {
            if let Some(m) = self.file.files.iter_mut().find(|m| m.id == id && m.status == MediaStatus::Failed && m.duration > 0.0 && m.error.as_deref().is_some_and(|e| cured(e, &source))) {
                (m.status, m.error) = (MediaStatus::Imported, None);
                changed = true;
            }
            let before = self.file.queue.items.len();
            self.file.queue.items.retain(|i| !(i.id == id && i.state == crate::queue::ItemState::Failed && i.error.as_deref().is_some_and(|e| cured(e, &source))));
            if self.file.queue.items.len() != before {
                self.file.queue.rev += 1;
                changed = true;
            }
        }
        changed
    }

    /// The recordings that are not opened, and why: (id, why, the place the project names).
    pub fn not_linked(&self) -> Vec<(String, NotLinked, String)> {
        self.file.files.iter().filter_map(|m| self.link_state(m).err().map(|why| (m.id.clone(), why, m.source.clone()))).collect()
    }

    /// The person here agrees that the project may use these places (as [`Project::not_linked`] gave them). Only ones
    /// still in the project, on a drive, are taken.
    pub fn agree_links(&self, sources: &[String]) {
        for m in self.file.files.iter().filter(|m| sources.contains(&m.source) && matches!(place(&m.source), Place::Drive)) {
            local::agree_link(&self.file.id, &m.source);
        }
    }

    /// Link a recording to the file the person chose. Its SHA-256 stays the one from import, so another file shows as
    /// changed.
    pub fn relink(dir: &Path, id: &str, chosen: &Path) -> Result<()> {
        let source = link_text(chosen, &std::fs::canonicalize(chosen)?)?;
        Project::update(dir, |p| {
            let m = p.media_mut(id)?;
            m.source = source.clone();
            m.copied = false;
            // Whatever went wrong went wrong with the file it had before.
            if m.status == MediaStatus::Failed && m.duration > 0.0 {
                (m.status, m.error) = (MediaStatus::Imported, None);
            }
            if p.file.queue.items.iter().any(|i| i.id == id && i.state == crate::queue::ItemState::Failed) {
                p.file.queue.remove(id);
                p.file.queue.rev += 1;
            }
            local::agree_link(&p.file.id, &source);
            Ok(())
        })
    }

    fn next_id(&self) -> String {
        let n = self.file.files.iter().filter_map(|m| m.id.strip_prefix('F')?.parse::<u32>().ok()).max().unwrap_or(0) + 1;
        format!("F{n:03}")
    }

    /// Add a recording: hash it (and copy it into `media/` when `copy` is set). Decoding and the 16 kHz copy are
    /// the media crate's job; the caller fills `duration` and `has_video` afterwards.
    pub fn add_media(&mut self, original: &Path, mut fields: ImportFields, copy: bool) -> Result<String> {
        let chosen = original;
        let original = std::fs::canonicalize(chosen)?;
        let link = if copy { None } else { Some(link_text(chosen, &original)?) };
        let (sha256, bytes) = sha256_file(&original)?;
        let id = self.next_id();
        let source = if let Some(link) = link {
            local::agree_link(&self.file.id, &link);
            link
        } else {
            let dir = self.dir.join("media");
            std::fs::create_dir_all(&dir)?;
            let name = format!("{id}-{}", original.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default());
            std::fs::copy(&original, dir.join(&name))?;
            format!("media/{name}")
        };
        if fields.label.trim().is_empty() {
            fields.label = original.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| id.clone());
        }
        self.file.files.push(MediaFile { id: id.clone(), fields, source, copied: copy, sha256, bytes, duration: 0.0, has_video: false, audio_tracks: 0, channels: 0, imported: now(), status: MediaStatus::Imported, error: None });
        self.save()?;
        Ok(id)
    }

    /// Compare every recording with the SHA-256 stored at import (T1: "a file whose checksum changes after import
    /// shows a warning on open").
    pub fn check_media(&self) -> Vec<(String, MediaCheck)> {
        self.file
            .files
            .iter()
            .map(|m| {
                let state = match self.link_state(m).map(|p| sha256_file(&p)) {
                    Err(why) => MediaCheck::NotLinked { why },
                    Ok(Err(_)) => MediaCheck::Missing,
                    Ok(Ok((h, _))) if h == m.sha256 => MediaCheck::Unchanged,
                    Ok(Ok((h, _))) => MediaCheck::Changed { sha256: h },
                };
                (m.id.clone(), state)
            })
            .collect()
    }

    /// The plain transcript file.
    pub fn transcript_path(&self, id: &str) -> PathBuf {
        self.dir.join("transcripts").join(format!("{id}.json"))
    }

    /// The sealed transcript file, when the project is password protected.
    pub fn locked_path(&self, id: &str) -> PathBuf {
        self.dir.join("transcripts").join(format!("{id}.locked"))
    }

    pub fn is_protected(&self) -> bool {
        self.file.lock.is_some()
    }

    /// Whether the project had a password and the project file no longer says so, other than by turning it off here:
    /// saving then would write plain text where the person expects it sealed.
    pub fn protection_removed(&self) -> bool {
        !self.is_protected() && (local::was_protected(&self.file.id) || self.file.files.iter().any(|m| self.still_sealed(&m.id)))
    }

    /// A transcript sealed under a password the project no longer has.
    fn still_sealed(&self, id: &str) -> bool {
        !self.is_protected() && self.locked_path(id).exists() && !self.transcript_path(id).exists()
    }

    /// The person says the project may go on without its password.
    pub fn accept_unprotected(&self) {
        if !self.is_protected() {
            local::set_protected(&self.file.id, false);
        }
    }

    /// Whether the transcripts can be read now: not protected, or unlocked in this session.
    pub fn is_unlocked(&self) -> bool {
        !self.is_protected() || crypt::key_for(&self.dir).is_some()
    }

    /// Read bytes that may be sealed, opening them with the project's key.
    pub fn read_maybe_sealed(&self, path: &Path) -> Result<Vec<u8>> {
        let data = std::fs::read(path)?;
        if !crypt::is_sealed(&data) {
            return Ok(data);
        }
        let key = crypt::key_for(&self.dir).ok_or(ProjectError::Locked)?;
        Ok(crypt::unseal(&key, &data)?)
    }

    /// Bytes as the project stores them: sealed when it is password protected.
    pub fn seal_if_protected(&self, data: &[u8]) -> Result<Vec<u8>> {
        if !self.is_protected() {
            if local::was_protected(&self.file.id) {
                return Err(ProjectError::ProtectionRemoved);
            }
            return Ok(data.to_vec());
        }
        let key = crypt::key_for(&self.dir).ok_or(ProjectError::Locked)?;
        Ok(crypt::seal(&key, data))
    }

    pub fn load_transcript(&self, id: &str) -> Result<Option<Transcript>> {
        check_id(id)?;
        // Turning protection on or off can be cut short by a crash and leave both files; the one in the project's
        // current mode was written last.
        let (sealed, plain) = (self.locked_path(id), self.transcript_path(id));
        let p = match (self.is_protected(), sealed.exists(), plain.exists()) {
            (_, false, false) => return Ok(None),
            (true, true, _) | (false, true, false) => sealed,
            _ => plain,
        };
        let bytes = self.read_maybe_sealed(&p)?;
        let t = Transcript::from_json(&String::from_utf8_lossy(&bytes))?;
        if t.media != id {
            return Err(ProjectError::WrongTranscript { id: id.into() });
        }
        Ok(Some(t))
    }

    pub fn save_transcript(&self, t: &Transcript) -> Result<()> {
        check_id(&t.media)?;
        let m = self.media(&t.media)?;
        if self.still_sealed(&t.media) {
            return Err(ProjectError::StillSealed(m.fields.label.clone()));
        }
        let data = self.seal_if_protected(t.to_json().as_bytes())?;
        if self.is_protected() {
            write_atomic(&self.locked_path(&t.media), &data)?;
            remove_if_there(&self.transcript_path(&t.media))?;
        } else {
            write_atomic(&self.transcript_path(&t.media), &data)?;
            remove_if_there(&self.locked_path(&t.media))?;
        }
        Ok(())
    }

    /// Unlock a password-protected project for this session.
    pub fn unlock(&self, password: &str) -> Result<()> {
        let lock = self.file.lock.as_ref().ok_or(ProjectError::Locked)?;
        crypt::remember(&self.dir, crypt::open_lock(lock, password)?);
        local::set_protected(&self.file.id, true);
        // Earlier versions (up to 0.1.0-alpha.3) wrote job checkpoints, which hold recognised words, in plain text.
        for m in &self.file.files {
            let _ = self.remove_temp(&m.id, |name| name.contains(".job.") && !sealed_file(&self.temp_dir().join(name)));
        }
        Ok(())
    }

    /// Turn password protection on (`Some`), change the password, or turn it off (`None`). Every transcript is
    /// read with the old key and written again with the new one, or in plain text. The project must be unlocked.
    pub fn set_password(dir: &Path, password: Option<&str>) -> Result<()> {
        Project::update(dir, |p| {
            if !p.is_unlocked() {
                return Err(ProjectError::Locked);
            }
            if p.protection_removed() {
                return Err(ProjectError::ProtectionRemoved);
            }
            let ids: Vec<String> = p.file.files.iter().map(|m| m.id.clone()).collect();
            let all: Vec<Transcript> = ids.iter().filter_map(|id| p.load_transcript(id).transpose()).collect::<Result<_>>()?;
            match password {
                Some(pw) => {
                    let (lock, key) = crypt::new_lock(pw)?;
                    p.file.lock = Some(lock);
                    crypt::remember(&p.dir, key);
                    // The project file first, so a crash part way leaves files the project can still read.
                    p.save()?;
                    for t in &all {
                        p.save_transcript(t)?;
                    }
                    local::set_protected(&p.file.id, true);
                }
                None => {
                    // The plain transcripts first, the project file next, the sealed ones last: whenever it is cut
                    // short, every transcript can be read in the mode the project file says.
                    for t in &all {
                        write_atomic(&p.transcript_path(&t.media), t.to_json().as_bytes())?;
                    }
                    p.file.lock = None;
                    p.save()?;
                    local::set_protected(&p.file.id, false);
                    for t in &all {
                        remove_if_there(&p.locked_path(&t.media))?;
                    }
                    crypt::forget(&p.dir);
                }
            }
            // Checkpoints hold recognised words: ones from before are plain, or sealed under a key that is gone.
            for id in &ids {
                p.remove_temp(id, |_| true)?;
            }
            Ok(())
        })
    }

    /// Change the project on disk safely while other threads may be changing it too: open it fresh, apply `f`, save,
    /// all under one lock for the whole program. Long work (decoding, transcribing) happens outside, between two
    /// short updates, so an import finishing during a transcription is never overwritten.
    pub fn update<R>(dir: &Path, f: impl FnOnce(&mut Project) -> Result<R>) -> Result<R> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let mut p = Project::open_file(dir)?;
        if p.file.id.is_empty() {
            p.file.id = new_id();
        }
        let r = f(&mut p)?;
        p.save()?;
        Ok(r)
    }

    /// Take a recording out of the project: its entry, its place in the queue, and its temporary and cached files. The
    /// recording itself is never touched, and a copy in `media/` stays where it is. One with a transcript is refused
    /// unless `with_transcript` says the person agreed to its being deleted too, so no work is lost unasked.
    pub fn remove_media(dir: &Path, id: &str, with_transcript: bool) -> Result<()> {
        Project::update(dir, |p| {
            p.media(id)?;
            if p.transcript_path(id).exists() || p.locked_path(id).exists() {
                if !with_transcript {
                    return Err(ProjectError::HasTranscript(p.media(id)?.fields.label.clone()));
                }
                if is_link(&p.dir.join("transcripts")) {
                    return Err(ProjectError::LinkedFolder("transcripts".into()));
                }
                remove_if_there(&p.transcript_path(id))?;
                remove_if_there(&p.locked_path(id))?;
            }
            p.file.files.retain(|m| m.id != id);
            p.file.queue.remove(id);
            p.file.queue.rev += 1;
            for d in [p.temp_dir(), p.cache_dir()] {
                // The entry goes either way; a linked folder's files are left alone.
                let _ = remove_for(&d, id, |_| true);
            }
            Ok(())
        })
    }

    /// Remove one recording's files in `temp` that `which` (given the file's name) picks.
    pub fn remove_temp(&self, id: &str, which: impl Fn(&str) -> bool) -> Result<()> {
        check_id(id)?;
        remove_for(&self.temp_dir(), id, which)
    }

    /// Remove temporary audio and job files left behind (the "Clean up" button). Returns how many were removed.
    pub fn clean_up(&self) -> Result<usize> {
        if is_link(&self.temp_dir()) {
            return Err(ProjectError::LinkedFolder("temp".into()));
        }
        let mut n = 0;
        if let Ok(rd) = std::fs::read_dir(self.temp_dir()) {
            for e in rd.flatten() {
                let p = e.path();
                if is_link(&p) {
                    // The link goes; what it points at stays.
                    std::fs::remove_dir(&p).or_else(|_| std::fs::remove_file(&p))?;
                } else if p.is_dir() {
                    std::fs::remove_dir_all(&p)?;
                } else {
                    std::fs::remove_file(&p)?;
                }
                n += 1;
            }
        }
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_import_check_and_reopen() {
        let tmp = tempfile::tempdir().unwrap();
        let rec = tmp.path().join("interview one.wav");
        std::fs::write(&rec, b"RIFF....pretend audio").unwrap();
        let dir = tmp.path().join("proj");
        let mut p = Project::create(&dir, "Study A").unwrap();
        assert!(matches!(Project::create(&dir, "again"), Err(ProjectError::Exists(_))));
        let id = p.add_media(&rec, ImportFields { expected_speakers: Some(2), ..Default::default() }, false).unwrap();
        assert_eq!(id, "F001");
        let id2 = p.add_media(&rec, ImportFields { label: "INT-02".into(), ..Default::default() }, true).unwrap();
        assert_eq!(id2, "F002");
        assert!(dir.join("media").join("F002-interview one.wav").exists());

        let p = Project::open(&dir).unwrap();
        assert_eq!(p.file.name, "Study A");
        assert_eq!(p.media("F001").unwrap().fields.label, "interview one", "label defaults to the file name");
        assert_eq!(p.media("F001").unwrap().fields.expected_speakers, Some(2));
        assert!(p.check_media().iter().all(|(_, c)| *c == MediaCheck::Unchanged));

        std::fs::write(&rec, b"RIFF....changed audio").unwrap();
        let checks = p.check_media();
        assert!(matches!(checks[0].1, MediaCheck::Changed { .. }), "the linked original changed");
        assert_eq!(checks[1].1, MediaCheck::Unchanged, "the copy did not");
        std::fs::remove_file(&rec).unwrap();
        assert_eq!(p.check_media()[0].1, MediaCheck::Missing);
    }

    #[test]
    fn transcripts_save_and_load() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Project::create(tmp.path(), "x").unwrap();
        assert!(p.load_transcript("F001").unwrap().is_none());
        let rec = tmp.path().join("a.wav");
        std::fs::write(&rec, b"RIFF").unwrap();
        let id = p.add_media(&rec, ImportFields::default(), false).unwrap();
        let mut t = crate::model::tests::sample();
        t.media = id.clone();
        p.save_transcript(&t).unwrap();
        assert_eq!(p.load_transcript(&id).unwrap().unwrap(), t);
        std::fs::write(p.temp_dir().join("chunk.wav"), b"x").unwrap();
        assert_eq!(p.clean_up().unwrap(), 1);
    }

    #[test]
    fn password_protection_on_change_and_off() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Project::create(tmp.path(), "x").unwrap();
        assert_eq!(p.file.id.len(), 16);
        let rec = tmp.path().join("a.wav");
        std::fs::write(&rec, b"RIFF").unwrap();
        let id = p.add_media(&rec, ImportFields::default(), false).unwrap();
        let mut t = crate::model::tests::sample();
        t.media = id.clone();
        p.save_transcript(&t).unwrap();

        Project::set_password(tmp.path(), Some("open sesame")).unwrap();
        let p = Project::open(tmp.path()).unwrap();
        assert!(p.is_protected() && p.is_unlocked());
        assert!(!p.transcript_path(&id).exists(), "the plain copy is gone");
        let raw = std::fs::read(p.locked_path(&id)).unwrap();
        assert!(crate::crypt::is_sealed(&raw) && !raw.windows(5).any(|w| w == b"Maria"));
        assert_eq!(p.load_transcript(&id).unwrap().unwrap(), t);

        // Locked: nothing can be read or written; a wrong password is refused; the right one opens it.
        crate::crypt::forget(tmp.path());
        assert!(matches!(p.load_transcript(&id), Err(ProjectError::Locked)));
        assert!(matches!(p.save_transcript(&t), Err(ProjectError::Locked)));
        assert!(matches!(Project::set_password(tmp.path(), None), Err(ProjectError::Locked)));
        assert!(matches!(p.unlock("open says me"), Err(ProjectError::Crypt(CryptError::WrongPassword))));
        p.unlock("open sesame").unwrap();
        assert_eq!(p.load_transcript(&id).unwrap().unwrap(), t);

        Project::set_password(tmp.path(), Some("new one")).unwrap();
        crate::crypt::forget(tmp.path());
        let p = Project::open(tmp.path()).unwrap();
        assert!(p.unlock("open sesame").is_err());
        p.unlock("new one").unwrap();
        Project::set_password(tmp.path(), None).unwrap();
        let p = Project::open(tmp.path()).unwrap();
        assert!(!p.is_protected() && !p.locked_path(&id).exists());
        assert_eq!(p.load_transcript(&id).unwrap().unwrap(), t);
    }

    #[test]
    fn an_old_project_gets_an_id() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(PROJECT_FILE), r#"{"format":"Prism Transcribe project","schema_version":1,"name":"old","created":"2026-11-01T00:00:00Z"}"#).unwrap();
        let p = Project::open(tmp.path()).unwrap();
        assert_eq!(p.file.id.len(), 16);
        assert_eq!(Project::open(tmp.path()).unwrap().file.id, p.file.id, "kept");
    }

    #[test]
    fn other_json_is_not_a_project() {
        let tmp = tempfile::tempdir().unwrap();
        std::fs::write(tmp.path().join(PROJECT_FILE), r#"{"format":"something else"}"#).unwrap();
        assert!(matches!(Project::open(tmp.path()), Err(ProjectError::NotAProject { .. })));
    }

    #[test]
    fn a_folder_without_a_project_says_so_in_words() {
        let tmp = tempfile::tempdir().unwrap();
        let e = Project::open(tmp.path()).err().unwrap();
        assert!(matches!(e, ProjectError::NoProjectHere { .. }));
        let words = e.to_string();
        assert!(words.contains("no Prism Transcribe project") && !words.contains("os error"), "{words}");
    }

    #[test]
    fn a_recording_without_a_transcript_can_be_removed_and_one_with_a_transcript_cannot() {
        let tmp = tempfile::tempdir().unwrap();
        let mut p = Project::create(tmp.path(), "x").unwrap();
        let rec = tmp.path().join("a.wav");
        std::fs::write(&rec, b"RIFF").unwrap();
        let a = p.add_media(&rec, ImportFields::default(), false).unwrap();
        let b = p.add_media(&rec, ImportFields::default(), false).unwrap();
        std::fs::write(p.temp_dir().join(format!("{a}.16k.wav")), b"x").unwrap();
        std::fs::create_dir_all(p.cache_dir()).unwrap();
        std::fs::write(p.cache_dir().join(format!("{a}.peaks")), b"x").unwrap();
        std::fs::write(p.cache_dir().join(format!("{b}.peaks")), b"x").unwrap();
        Project::update(tmp.path(), |q| {
            q.file.queue.add(std::slice::from_ref(&a));
            Ok(())
        })
        .unwrap();
        let mut t = crate::model::tests::sample();
        t.media = b.clone();
        p.save_transcript(&t).unwrap();

        Project::remove_media(tmp.path(), &a, false).unwrap();
        let p = Project::open(tmp.path()).unwrap();
        assert!(p.media(&a).is_err() && p.file.queue.items.is_empty());
        assert!(!p.temp_dir().join(format!("{a}.16k.wav")).exists() && !p.cache_dir().join(format!("{a}.peaks")).exists());
        assert!(p.cache_dir().join(format!("{b}.peaks")).exists(), "another file's cache is left alone");
        assert!(rec.exists(), "the recording itself is never touched");
        assert!(matches!(Project::remove_media(tmp.path(), &b, false), Err(ProjectError::HasTranscript(_))));
        assert!(Project::open(tmp.path()).unwrap().media(&b).is_ok());
        // Once the person agrees, its transcript goes with it, and the recording still stays.
        Project::remove_media(tmp.path(), &b, true).unwrap();
        let p = Project::open(tmp.path()).unwrap();
        assert!(p.file.files.is_empty() && !p.transcript_path(&b).exists() && rec.exists());
    }

    #[test]
    fn a_failure_goes_when_its_cause_does() {
        use crate::queue::ItemState;
        let tmp = tempfile::tempdir().unwrap();
        let rec = tmp.path().join("a.wav");
        std::fs::write(&rec, b"RIFF").unwrap();
        let dir = tmp.path().join("proj");
        let mut p = Project::create(&dir, "x").unwrap();
        let id = p.add_media(&rec, ImportFields { label: "INT-01".into(), ..Default::default() }, false).unwrap();
        let away = tmp.path().join("moved.wav");
        std::fs::rename(&rec, &away).unwrap();
        let said = p.recording(p.media(&id).unwrap()).unwrap_err().to_string();
        assert!(said.contains("a.wav") && said.contains("INT-01") && !said.contains("FFmpeg") && !said.contains(r"\\?\"), "{said}");
        assert_eq!(p.missing().len(), 1);

        // As 1.0.1 left it: failed on the card with the FFmpeg message, and in the queue.
        let fail = |p: &mut Project, why: &str| {
            let m = p.media_mut(&id).unwrap();
            (m.status, m.error, m.duration) = (MediaStatus::Failed, Some(why.into()), 60.0);
            p.file.queue.add(std::slice::from_ref(&id));
            p.file.queue.items[0].state = ItemState::Failed;
            p.file.queue.items[0].error = Some(why.into());
        };
        fail(&mut p, "this file needs FFmpeg, a free program");
        assert!(!p.settle(false), "it is still missing");
        std::fs::rename(&away, &rec).unwrap();
        assert!(p.settle(false));
        assert!(p.media(&id).unwrap().error.is_none() && p.media(&id).unwrap().status == MediaStatus::Imported && p.file.queue.items.is_empty());
        fail(&mut p, &said);
        assert!(p.settle(false) && p.file.queue.items.is_empty());
        // A failure with another cause stays until it is tried again.
        fail(&mut p, "the audio in this file could not be read: the file may be damaged");
        assert!(!p.settle(true));
        // Pointing it at another file answers it.
        p.save().unwrap();
        Project::relink(&dir, &id, &rec).unwrap();
        let p = Project::open(&dir).unwrap();
        assert!(p.media(&id).unwrap().error.is_none() && p.file.queue.items.is_empty());
    }
}
