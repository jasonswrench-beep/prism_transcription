//! A project folder can come from someone else. These tests open projects whose files were changed by hand and check
//! that nothing outside the project is opened, read or written because of what they say.

use prism_transcribe_core::export::ExportOptions;
use prism_transcribe_core::project::{ImportFields, MediaCheck, NotLinked, Project, ProjectError, PROJECT_FILE};
use prism_transcribe_engine::{self as engine, EngineError, ExportFormat, Settings};
use prism_transcribe_speech::models;
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures").join(name)
}

/// Change the project file by hand.
fn rewrite(dir: &Path, f: impl FnOnce(&mut serde_json::Value)) {
    let file = dir.join(PROJECT_FILE);
    let mut v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
    f(&mut v);
    std::fs::write(file, serde_json::to_string_pretty(&v).unwrap()).unwrap();
}

/// A project with one recording (F001) and a transcript for it.
fn project(dir: &Path) -> Project {
    Project::create(dir, "Shared").unwrap();
    let id = engine::import(dir, &fixture("two-speaker.wav"), ImportFields { label: "INT-01".into(), ..Default::default() }, false, None, &mut |_| true).unwrap();
    assert_eq!(id, "F001");
    let json = r#"{"schema_version":1,"media":"F001","speakers":[{"id":"S1","label":"Speaker 1"}],"turns":[{"speaker":"S1","start":0.0,"end":1.0,"words":[{"text":"Hello","start":0.0,"end":0.5,"confidence":1.0,"speaker":"S1"}]}]}"#;
    let t = prism_transcribe_core::model::Transcript::from_json(json).unwrap();
    let p = Project::open(dir).unwrap();
    p.save_transcript(&t).unwrap();
    p
}

fn not_linked<T>(r: engine::Result<T>) -> bool {
    matches!(r, Err(EngineError::Project(ProjectError::NotLinked { .. })))
}

/// Everything that uses a recording, on one that is not linked: each refuses, or does without it.
fn use_everything(dir: &Path, d: &Path) {
    let settings = Settings { offline: true, ..Settings::load() };
    let p = Project::open(dir).unwrap();
    assert!(p.check_media().iter().all(|(_, c)| matches!(c, MediaCheck::NotLinked { .. })), "opening a project");
    // With no cached waveform or playback copy, so each would have to read the recording.
    let _ = std::fs::remove_dir_all(p.cache_dir());
    assert!(not_linked(engine::peaks(dir, "F001", &settings)));
    assert!(not_linked(engine::playback_file(dir, "F001", &settings)));
    assert!(not_linked(engine::transcribe(dir, "F001", &settings, &mut |_| true)));
    if models::verify(&models::LIGHT_PACK, &settings.model_dir(), false).is_ok() {
        let turns = p.load_transcript("F001").unwrap().unwrap().turns;
        assert!(not_linked(engine::find_speakers_again(dir, "F001", &turns, None, &settings)));
    }
    let source = p.media("F001").unwrap().source.clone();
    for (ext, format) in [("txt", ExportFormat::Text), ("docx", ExportFormat::Word), ("srt", ExportFormat::Srt), ("csv", ExportFormat::Csv), ("xlsx", ExportFormat::Xlsx), ("prismtx", ExportFormat::Prismtx), ("qdpx", ExportFormat::Qdpx)] {
        let out = d.join(format!("out.{ext}"));
        engine::export_files(&p, &["F001".into()], format, &out, &ExportOptions::default(), false).unwrap();
        if matches!(format, ExportFormat::Prismtx | ExportFormat::Qdpx) {
            let mut z = zip::ZipArchive::new(std::fs::File::open(&out).unwrap()).unwrap();
            for i in 0..z.len() {
                let mut text = String::new();
                let _ = std::io::Read::read_to_string(&mut z.by_index(i).unwrap(), &mut text);
                assert!(!text.contains(&source) && !text.contains(&source.replace('\\', "\\\\")) && !text.contains(&source.replace('\\', "/")), "{ext} does not pass the place on");
            }
        }
    }
}

/// A named pipe this test owns. Anything that opens the path (even to ask for its size) connects to it.
#[cfg(windows)]
mod pipe {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_PIPE_LISTENING, HANDLE};
    use windows::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW, PIPE_NOWAIT};

    pub struct Pipe(HANDLE);

    impl Pipe {
        pub fn new(name: &str) -> Pipe {
            let h = unsafe { CreateNamedPipeW(&HSTRING::from(format!(r"\\.\pipe\{name}")), PIPE_ACCESS_DUPLEX, PIPE_NOWAIT, 1, 512, 512, 0, None) };
            assert!(!h.is_invalid());
            let pipe = Pipe(h);
            assert!(!pipe.was_opened());
            pipe
        }

        pub fn was_opened(&self) -> bool {
            unsafe { ConnectNamedPipe(self.0, None).is_err() && GetLastError() != ERROR_PIPE_LISTENING }
        }
    }

    impl Drop for Pipe {
        fn drop(&mut self) {
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
#[test]
fn a_network_or_device_path_in_a_project_is_never_opened() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("proj");
    project(&dir);
    let name = format!("prism-transcribe-test-{}", std::process::id());
    // The same pipe by the device path and through this computer's own network name.
    for source in [format!(r"\\.\pipe\{name}"), format!(r"\\localhost\pipe\{name}"), format!("//localhost/pipe/{name}"), format!(r"\\?\pipe\{name}"), format!(r"\\?\UNC\localhost\pipe\{name}"), format!(r"\/localhost\pipe\{name}")] {
        let pipe = pipe::Pipe::new(&name);
        rewrite(&dir, |v| v["files"][0]["source"] = source.clone().into());
        // Agreeing does not let such a place in.
        let p = Project::open(&dir).unwrap();
        p.agree_links(std::slice::from_ref(&source));
        assert_eq!(p.not_linked(), vec![("F001".to_string(), NotLinked::Network, source.clone())]);
        use_everything(&dir, d.path());
        assert!(!pipe.was_opened(), "{source} was opened");
    }
    // The test can tell: opening it does show.
    let pipe = pipe::Pipe::new(&name);
    let _ = std::fs::File::open(format!(r"\\.\pipe\{name}"));
    assert!(pipe.was_opened());
}

#[test]
fn other_places_that_are_not_plain_are_refused() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("proj");
    project(&dir);
    std::fs::write(d.path().join("outside.wav"), b"RIFF").unwrap();
    for source in ["../outside.wav", r"..\outside.wav", "media/../../outside.wav", "media/.. /../outside.wav", "media/.../outside.wav", "C:outside.wav", r"\outside.wav", "/outside.wav", "", "media/a.wav:stream", r"C:\\server\share\a.wav", r"C:\a.wav:stream", "http://127.0.0.1/a.wav", "file://localhost/a.wav", "a\nb.wav"] {
        // On a Mac, "/outside.wav" is a full path on this computer, which waits for the person's agreement instead
        // (a_place_on_this_computer_waits_for_the_person_once); on Windows it has no drive and is refused.
        if cfg!(not(windows)) && source == "/outside.wav" {
            continue;
        }
        rewrite(&dir, |v| v["files"][0]["source"] = source.into());
        let p = Project::open(&dir).unwrap();
        assert_eq!(p.not_linked().first().map(|n| n.1), Some(NotLinked::Network), "{source:?}");
        assert!(p.media_path(p.media("F001").unwrap()).is_err(), "{source:?}");
    }
    rewrite(&dir, |v| v["files"][0]["source"] = "media/sub/F001-a..b.wav".into());
    let p = Project::open(&dir).unwrap();
    assert_eq!(p.media_path(p.media("F001").unwrap()).unwrap(), dir.join("media").join("sub").join("F001-a..b.wav"));
}

#[test]
fn a_place_on_this_computer_waits_for_the_person_once() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("proj");
    let p = project(&dir);
    assert!(p.not_linked().is_empty(), "a recording imported here is linked");
    let other = d.path().join("other.wav");
    std::fs::copy(fixture("two-speaker.wav"), &other).unwrap();
    let source = other.display().to_string();
    rewrite(&dir, |v| v["files"][0]["source"] = source.clone().into());
    let p = Project::open(&dir).unwrap();
    assert_eq!(p.not_linked(), vec![("F001".to_string(), NotLinked::Unconfirmed, source.clone())]);
    use_everything(&dir, d.path());

    // Agreeing to some other place does nothing; agreeing to this one is remembered.
    p.agree_links(&["C:\\elsewhere.wav".into()]);
    assert_eq!(p.not_linked().len(), 1);
    p.agree_links(&[source]);
    let p = Project::open(&dir).unwrap();
    assert!(p.not_linked().is_empty());
    assert_eq!(p.check_media()[0].1, MediaCheck::Unchanged);

    // Choosing a file links it; another recording shows as changed.
    let different = d.path().join("different.wav");
    std::fs::write(&different, b"RIFF").unwrap();
    Project::relink(&dir, "F001", &different).unwrap();
    let p = Project::open(&dir).unwrap();
    assert!(matches!(p.check_media()[0].1, MediaCheck::Changed { .. }));
    // What one project may use says nothing about another's.
    let second = d.path().join("second");
    project(&second);
    rewrite(&second, |v| v["files"][0]["source"] = different.display().to_string().into());
    assert_eq!(Project::open(&second).unwrap().not_linked()[0].1, NotLinked::Unconfirmed);
}

#[cfg(windows)]
#[test]
fn a_link_inside_the_project_is_not_followed() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("proj");
    project(&dir);
    let outside = d.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::copy(fixture("two-speaker.wav"), outside.join("a.wav")).unwrap();
    std::fs::write(outside.join("F001.16k.wav"), b"keep").unwrap();
    let junction = |at: &Path| assert!(std::process::Command::new("cmd").args(["/c", "mklink", "/J"]).arg(at).arg(&outside).output().unwrap().status.success());
    junction(&dir.join("media"));
    rewrite(&dir, |v| v["files"][0]["source"] = "media/a.wav".into());
    let p = Project::open(&dir).unwrap();
    assert_eq!(p.not_linked()[0].1, NotLinked::Network);

    // Clean up leaves a linked temp folder's files alone, and unlinks a link inside a real one without following it.
    std::fs::remove_dir_all(dir.join("temp")).unwrap();
    junction(&dir.join("temp"));
    assert!(matches!(p.clean_up(), Err(ProjectError::LinkedFolder(_))));
    assert!(p.remove_temp("F001", |_| true).is_err());
    std::fs::remove_dir(dir.join("temp")).unwrap();
    std::fs::create_dir(dir.join("temp")).unwrap();
    junction(&dir.join("temp").join("inner"));
    assert_eq!(p.clean_up().unwrap(), 1);
    assert!(!dir.join("temp").join("inner").exists());
    assert_eq!(std::fs::read(outside.join("F001.16k.wav")).unwrap(), b"keep");
}

#[test]
fn an_id_that_is_not_one_is_refused_everywhere() {
    for password in [None, Some("a long password")] {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("proj");
        project(&dir);
        Project::set_password(&dir, password).unwrap();
        // A file outside the project that a crafted id would reach.
        let victim = d.path().join("victim.json");
        std::fs::write(&victim, b"untouched").unwrap();
        let good = std::fs::read_to_string(dir.join(PROJECT_FILE)).unwrap();
        let t = Project::open(&dir).unwrap().load_transcript("F001").unwrap().unwrap();
        for bad in ["../../victim", r"..\..\victim", "F001/../../../victim", "C:victim", r"C:\victim", "F", "F1x", "f001", "", "F0000000001", "F001.", "F٣"] {
            rewrite(&dir, |v| v["files"][0]["id"] = bad.into());
            assert!(matches!(Project::open(&dir), Err(ProjectError::BadId(_))), "{bad}");
            std::fs::write(dir.join(PROJECT_FILE), &good).unwrap();
            rewrite(&dir, |v| v["queue"] = serde_json::json!({"items": [{"id": bad, "added": ""}]}));
            assert!(matches!(Project::open(&dir), Err(ProjectError::BadId(_))), "{bad} in the queue");
            std::fs::write(dir.join(PROJECT_FILE), &good).unwrap();

            let p = Project::open(&dir).unwrap();
            let mut wrong = t.clone();
            wrong.media = bad.into();
            assert!(p.save_transcript(&wrong).is_err(), "{bad}");
            assert!(engine::save_transcript(&dir, wrong).is_err(), "{bad}");
            assert!(p.load_transcript(bad).is_err(), "{bad}");
            assert!(p.remove_temp(bad, |_| true).is_err(), "{bad}");
        }
        let p = Project::open(&dir).unwrap();
        // A real id, but of no recording here; and a transcript file that says it is another recording's.
        let mut other = t.clone();
        other.media = "F002".into();
        assert!(matches!(p.save_transcript(&other), Err(ProjectError::NoSuchMedia(_))));
        let data = p.seal_if_protected(other.to_json().as_bytes()).unwrap();
        std::fs::write(if password.is_some() { p.locked_path("F001") } else { p.transcript_path("F001") }, data).unwrap();
        assert!(matches!(p.load_transcript("F001"), Err(ProjectError::WrongTranscript { .. })));
        assert_eq!(std::fs::read(&victim).unwrap(), b"untouched");
        prism_transcribe_core::crypt::forget(&dir);
    }
}

#[test]
fn a_password_taken_out_of_the_project_file_is_noticed() {
    let d = tempfile::tempdir().unwrap();
    let dir = d.path().join("proj");
    project(&dir);
    Project::set_password(&dir, Some("a long password")).unwrap();
    let t = Project::open(&dir).unwrap().load_transcript("F001").unwrap().unwrap();
    rewrite(&dir, |v| {
        v.as_object_mut().unwrap().remove("lock");
    });
    let p = Project::open(&dir).unwrap();
    assert!(!p.is_protected() && p.protection_removed());
    assert!(p.save_transcript(&t).is_err());
    assert!(matches!(p.seal_if_protected(b"words"), Err(ProjectError::ProtectionRemoved)), "nothing else is written in plain either");
    assert!(p.locked_path("F001").exists() && !p.transcript_path("F001").exists(), "the sealed transcript is still there");
    // Going on without the password is the person's choice; a transcript still sealed is never replaced.
    p.accept_unprotected();
    assert!(p.seal_if_protected(b"words").is_ok());
    assert!(matches!(p.save_transcript(&t), Err(ProjectError::StillSealed(_))));

    // Turning it off here raises nothing.
    let dir = d.path().join("second");
    project(&dir);
    Project::set_password(&dir, Some("a long password")).unwrap();
    Project::set_password(&dir, None).unwrap();
    let p = Project::open(&dir).unwrap();
    assert!(!p.protection_removed());
    p.save_transcript(&t).unwrap();
}

fn names(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
    v.sort();
    v
}

/// What the data handling statement says about temporary files, on the real models.
#[test]
fn temporary_files_are_what_the_statement_says() {
    let settings = Settings { offline: true, ..Settings::load() };
    let models_here = models::verify(&models::LIGHT_PACK, &settings.model_dir(), false).is_ok();
    for password in [None, Some("a long password")] {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path().join("proj");
        Project::create(&dir, "Temporary").unwrap();
        let rec = d.path().join("rec.wav");
        std::fs::copy(fixture("two-speaker.wav"), &rec).unwrap();
        let id = engine::import(&dir, &rec, ImportFields::default(), false, None, &mut |_| true).unwrap();
        let temp = dir.join("temp");
        assert!(names(&temp).is_empty(), "after import: {:?}", names(&temp));
        std::fs::write(d.path().join("bad.wav"), b"RIFF not audio").unwrap();
        assert!(engine::import(&dir, &d.path().join("bad.wav"), ImportFields::default(), false, None, &mut |_| true).is_err());
        assert!(names(&temp).is_empty(), "after a failed import: {:?}", names(&temp));
        if password.is_some() {
            // A checkpoint from before the password (or from an earlier version) does not outlive it.
            std::fs::write(temp.join(format!("{id}.job.json")), b"{\"words\":\"Riverside\"}").unwrap();
            Project::set_password(&dir, password).unwrap();
            assert!(names(&temp).is_empty());
            std::fs::write(temp.join(format!("{id}.job.json")), b"{\"words\":\"Riverside\"}").unwrap();
            Project::open(&dir).unwrap().unlock("a long password").unwrap();
            assert!(names(&temp).is_empty(), "a plain checkpoint goes at unlock");
        }
        if !models_here {
            eprintln!("light pack not installed: the transcription part is skipped");
            continue;
        }
        // Cancelled once some words are recognised: only the checkpoint stays, and with a password it is sealed.
        let cancel = |settings: &Settings| {
            engine::transcribe(&dir, &id, settings, &mut |p| !matches!(p, engine::Progress::Recognize { done, .. } if done >= 2) && !matches!(p, engine::Progress::LabelSpeakers))
        };
        assert!(cancel(&settings).is_err());
        assert_eq!(names(&temp), vec![format!("{id}.job.json")], "after a cancel");
        let kept = std::fs::read(temp.join(format!("{id}.job.json"))).unwrap();
        let readable = String::from_utf8_lossy(&kept).contains("\"words\"");
        assert_eq!(readable, password.is_none(), "plain words only without a password");
        // The next run carries on from it, and leaves nothing.
        let mut first = None;
        let t = engine::transcribe(&dir, &id, &settings, &mut |p| {
            if let engine::Progress::Recognize { done, .. } = p {
                first.get_or_insert(done);
            }
            true
        })
        .unwrap();
        assert!(first.unwrap() >= 2, "carried on: {first:?}");
        assert!(t.turns.len() > 2);
        assert!(names(&temp).is_empty(), "after it finished: {:?}", names(&temp));

        // A failure leaves nothing either, not even the checkpoint of an earlier cancel.
        assert!(cancel(&settings).is_err());
        assert_eq!(names(&temp).len(), 1);
        std::fs::write(&rec, b"RIFF not audio any more").unwrap();
        assert!(engine::transcribe(&dir, &id, &settings, &mut |_| true).is_err());
        assert!(names(&temp).is_empty(), "after a failure: {:?}", names(&temp));

        let text = prism_transcribe_core::export::blocks_to_text(&engine::statement::blocks(&dir, &settings).unwrap());
        assert!(text.contains(if password.is_some() { "sealed with the project's password, as the transcripts are" } else { "it is plain text" }));
        prism_transcribe_core::crypt::forget(&dir);
    }
}
