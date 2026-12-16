# Testing to do (only a person can check these)

Things the build sessions could not check themselves. Newest phase first. When one is done, delete it and note the
result in the matching results file.

## 1.1.0: the fixes the qualitative book asked for (2026-12-15)

- [ ] **Update from 1.0.1 with the button.** Settings, Check for updates: are the notes readable in the window, does it
  install, and does the program come back as 1.1.0 with your projects as they were?
- [ ] **A moved recording.** Move a recording, open its project, use Choose file, and transcribe it.
- [ ] **No number of speakers given**, on a real interview and a real focus group: is the number found right?
- [ ] **The heavy pack on a real recording:** do the turns start and end with the sentences?
- [ ] **A REFI-QDA project with its recordings in it**, imported into PrismQDA: do they play?
- [ ] **The Mac version of 1.1.0** starts and opens a project (the list for 1.0.1 below still stands).

## 1.0.1: the Mac version (2026-12-05)

Built, signed and notarized on GitHub's Mac runner; no person has opened it on a Mac yet.

- [ ] Open the .dmg, drag Prism Transcribe to Applications and open it: no warning should appear.
- [ ] Download the speech models, import a WAV and an MP3, and transcribe them. Check that the editor plays the
  recording, seeks, and that the volume boost works (the `media://localhost` address on the Mac).
- [ ] With FFmpeg from Homebrew (`brew install ffmpeg`), import a video; Settings should show it found. Without it, the
  message should say `brew install ffmpeg`. Choose the program in Settings with the file picker.
- [ ] Settings › Updates should say the Mac version does not update itself.
- [ ] Spelling: the Mac version has no spell checker (the Windows one is not there); check that nothing breaks.
- [ ] Send a transcript to PrismQDA on the same Mac.

## Why the speech models are "not installed" (2026-12-01)

Alpha 3 said "Speech models not installed" with no reason, once while all six files were in place: that window had
checked once at start-up while the folder could not be read, and kept the answer. The check now names the file that
is missing, the wrong size, a folder, or unreadable (tested in `crates/speech/src/models.rs` and `format.test.ts`).
For a person, on a build from this commit:

- [ ] Rename `silero_vad.onnx` in the speech models folder and start the app: the Speech models panel should say
  "Not installed yet: A model file is missing: …\silero_vad.onnx.", and hovering over "Speech models not installed"
  in the status bar should show the same. Rename it back and restart: "Speech models installed".
- [ ] **The re-check on focus.** With the app open and the models installed, rename `silero_vad.onnx`, click another
  program, then click back into Prism Transcribe: the status bar should change to "Speech models not installed"
  without a restart. Rename it back, click away and back: "Speech models installed" again.

## FFmpeg: guided, not shipped, for 1.0 (2026-12-01)

Jason's decision: Transcribe 1.0 ships no FFmpeg and tells the person how to get it. Settings, the status bar's
tooltip, Help and the import error say that WAV, MP3, M4A, FLAC and OGG need nothing more, and give two ways to get it
(`winget install Gyan.FFmpeg`, or a Windows build linked from ffmpeg.org chosen in Settings). The app also looks in
winget's program-link folders, so an FFmpeg installed while it runs is found when its window regains focus (tested in
`crates/media/src/lib.rs` and `format.test.ts`). For a person, on a build from this commit, on a computer without FFmpeg:

- [ ] Settings shows "FFmpeg (for video and other formats): not found" with the hint below it; with a project open,
  the status bar's "No FFmpeg" shows the same hint when the pointer rests on it.
- [ ] Import an MP4 or WMA: the message should name FFmpeg and say how to get it.
- [ ] With the app still open, run `winget install Gyan.FFmpeg` in a terminal, then click back into Prism Transcribe:
  Settings and the status bar should show the FFmpeg found (under `...\Microsoft\WinGet\Links\`), and the same
  file should now import.

## The GPU Voice Pack (2026-11-28)

Checked by tests (`crates/speech/src/gpu_pack.rs`: version.json, a folder or DLL another account can change, the
CUDA backend beside whisper-cli). The alpha 3 installer was read file by file: it holds no NVIDIA file (whisper-cli,
whisper.dll and the CPU ggml backends; the light pack's speech library is linked in, for the CPU). Not yet possible:
the pack is not released, and whisper.cpp's CUDA backend (`ggml-cuda.dll`) cannot be built on this computer (Phase 0,
"Graphics-card build of whisper.cpp"), so no installer has it yet. These need a person, once both exist:

- [ ] **The note.** On a computer with an NVIDIA card, without the pack, with an installer whose `whisper` folder has
  `ggml-cuda.dll`: the window opens with "For faster speech-to-text, install the GPU Voice Pack from the Hub." Dismiss
  it; it does not come back after a restart. On a computer without an NVIDIA card (or with the pack): no note.
- [ ] **Using the pack.** Install the pack from the Hub, restart, open Settings: the heavy pack says it runs on the
  NVIDIA graphics card, with the pack's version. Transcribe `interview-60.wav` with the heavy pack: Task Manager shows
  the graphics card working, it is much faster than on the processor, and the transcript's provenance names the pack.
  whisper-cli finds `cudart64_12.dll` and `cublas64_12.dll` in the pack (on its PATH); if the pack holds a different
  CUDA major version, whisper.cpp falls back to the processor and says so in its output.
- [ ] **A planted folder.** As a second standard account, make `%ProgramData%\GPU Voice Pack` with a `version.json`
  and a DLL before the pack is installed: the first account's Prism Transcribe does not use it (the note shows, and
  the heavy pack runs on the processor).
- [ ] **Without the pack.** Uninstall it: the heavy pack runs on the processor again, with no error.

## Security fixes after alpha 3 (2026-11-24)

Checked by tests (`crates/engine/tests/shared_projects.rs`) and in the built window. These need a person:

- [ ] **Open a project made with an earlier alpha.** The recordings list asks once whether to use its recordings; "Use
      these recordings" links them, and it does not ask again.
- [ ] **A recording on a mapped network drive** (Z:, say): Import links it with its drive letter and it plays. From a
      `\\server\share` address without a letter, Import says to copy it in, and Copy media into project works.
- [ ] **Uninstall** with "Delete the application data" ticked: `%APPDATA%\Prism Transcribe` is gone, and projects, key
      files and the shared speech models are still there. Unticked, and on an update, it stays. (The hook was only tried
      on its own, in a scratch folder.)
- [ ] **The next release build:** set `SHERPA_ONNX_ARCHIVE_DIR` to a folder holding the checked archive (docs/MODELS.md);
      the build stops without it.

## Fixes from the alpha 2 manual (2026-11-22)

The manual written on alpha 2 found 21 faults; they are fixed in the source and checked by tests and by driving the
built window. These need a person:

- [ ] **Keys, by hand.** In the editor, Keys, change Play or pause to F9, Save: "Keys saved." shows, F9 plays, the
      play button's label says F9, and Help lists F9. Set the rewind to 3 seconds and hear it on resume.
- [ ] **A screen reader (NVDA) on the recording cards:** each Transcribe, Export, Edit and Remove button says which
      recording it is for. In Speakers, after Find speakers again, the focus is back on its button and Escape closes
      the window.
- [ ] **400 percent zoom** (Windows' display scaling, not the window's own zoom): nothing needs scrolling sideways,
      in the recordings list and in the editor.
- [ ] **A de-identified package in PrismQDA.** Export a .qdpx marked de-identified, once with "Put the recordings in
      the file" ticked and once without, and import both. With it, the recording plays after the import; without it,
      it is linked as `relative://F001.wav` (its id) and PrismQDA says it could not be found.
- [ ] **The two web view connections** to Microsoft addresses (port 443) seen once during the model download in the
      manual's test: check them on a real installation with a network monitor (Resource Monitor, Network tab). The page
      made no request of its own; they are probably the web view's own housekeeping.

## Phase 5

- [ ] **Help.** Press F1 (or Help) on each screen: the steps read right, the keys listed are the ones set in the editor
  (change one with the Keys button and look again), and Print gives a clean page. NVDA should read the steps and the table.
- [ ] **Check for updates, end to end** (docs/UPDATES.md), possible since 0.1.0-alpha.3 was published on 2026-11-24:
  with 0.1.0-alpha.2 installed, Check for updates: 0.1.0-alpha.3 and its notes show,
  Install saves an open transcript, the installer runs without administrator rights, and the program opens at the new
  version. Also: with Offline on, the button is not offered; during a transcription, Install is refused. Tested by the
  build session only against a feed on this computer.

The build session drove the queue and the export dialog through the real window: three files queued, one moved up
with its button and one dragged to the top, one held and released, Pause during a transcription and Resume, the app
killed in the middle of a file and reopened (the queue said it had stopped and Resume finished it), and the summary
at the end. Every export format was written, Word refused for several files at once, and the three-recording
`.qdpx` was read by PrismQDA's own importer (`import_qdpx`): 3 transcripts, one timed unit per turn, the recordings
linked and found, and 8 cases each holding its speaker's turns. The XLSX opened in openpyxl.

- [ ] **The phase's own test: a transcript in PrismQDA with click-to-play.** Export a transcript as a REFI-QDA project
  (.qdpx), import it in PrismQDA (Project > Import), code a passage and play it from there. Checked only through
  PrismQDA's importer code, not its window. The .prismtx package waits for PrismQDA's reader (docs/RELEASING.md).
- [ ] **The installer.** After the release steps (docs/RELEASING.md), install the signed setup on a computer with no
  development tools, as a normal user: it should install without asking for administrator rights, run, find the
  speech models (or offer to download them), and the heavy pack should work if whisper-cli went in (`-Whisper`).
  Then install it through Prism Hub, and update it from one version to the next.
- [ ] **The Windows notification** when the queue finishes. The build session could not see it (it is outside the
  window); the in-app summary was seen. In an installed copy the notification shows the app's name and icon.
- [ ] **Keeping awake.** Start a long queue on a laptop set to sleep after a few minutes, unplugged from mains if
  allowed: it should not sleep until the queue ends, and sleep normally afterwards.
- [ ] **Captions in a player.** Load the .srt and .vtt beside the recording in VLC or a browser `<track>`: lines no
  longer than 42 characters, two lines at most, in time, speaker names where chosen.
- [ ] **The table in a spreadsheet program.** Open the .xlsx in one: the header frozen, start and end shown as times, the text
  wrapped, the filter working. Open the .csv too, checking that accented letters come through.
- [ ] **Screen reader (NVDA) on the queue and the export dialog:** the queue's list, its move, hold and remove
  buttons, drag and drop by keyboard, and the format choices. The spec's NVDA pass over the whole app belongs here.
- [ ] **Two files at once on a graphics card** (T8) is not built: the queue runs one file at a time. It waits for a
  graphics-card build of whisper-cli to be timed (phase 3).

## Phase 4

The build session drove the whole flow through the real window on the heavy pack's transcript of the two-speaker
fixture: a key file outside the project; a pasted roster (Maria Delgado = P07, Riverside College = [College]);
names replaced with the snapshot "Before de-identification" kept; the email address and phone number flagged and
accepted; with only Riverside College on the list, "Delgado" suggested as likely a name and "Maria" as possibly one;
the final check passing; Mark as de-identified; the log (4 changes, accepted by the Windows user); a de-identified
export with none of the names in it; password protection on (transcript and key file sealed, no readable words);
Lock, a wrong password refused, the right one accepted, the editor showing P07. The checks below need a person.

- [ ] **The phase's own test, on a real project.** De-identify a real set of interviews end to end (paste the
  roster from the spreadsheet you keep, then Personal details, Possible names, Final check) and export one marked
  de-identified. It should pass the final check with zero names from the list left. Judge whether the replacements
  read naturally ("P07's", "[College]") and whether word times still line up when you click a replaced word.
- [ ] **How noisy the two review lists are.** On a real hour-long interview, count how many Personal details and
  Possible names are false alarms (ordinary dates and numbers; capitalised words at the start of sentences) and how
  many real names or details each one missed. The rules are in `crates/core/src/deid.rs`; a local named-entity model
  is open decision 8, after the first release.
- [ ] **The key file on a removable drive.** Save the key file to a USB stick, close the app, unplug it, reopen: De-
  identify should say the key file is not there; plug it back in and press Try again. Also try a key file saved
  inside the project folder: the app should warn.
- [ ] **Password protection over days.** Turn it on for a real project, close and reopen the app, unlock, edit,
  change the password, turn it off. With several dozen transcripts, note how long turning it on takes. The
  transcripts are lost if the password is: that is by design, and the app says so before it seals anything.
- [ ] **The data handling statement.** Save it as Word from Privacy and read it as an ethics board would: is it
  true, plain and complete for your protocol? It is written from the project's and the computer's actual set-up.
- [ ] **Offline, with a network monitor.** With Offline on, use Resource Monitor's Network tab (or Wireshark) while
  importing, transcribing, de-identifying and exporting: prism-transcribe.exe and its WebView2 processes should open
  no connection. The build session checked the code paths, not the wire.
- [ ] **Screen reader (NVDA) on De-identify:** the tabs, the names table, the review lists and their Accept and Skip
  buttons, the unlock screen and the password fields.
- [ ] **Another language's dictionary.** On a non-English project, Possible names uses Windows' dictionary for the
  project's language if that language pack is installed (Settings > Time & language > Language); otherwise capital
  letters alone decide. Check what it says ("Using Windows' ... dictionary") and how useful the list is.
- [ ] **What is not covered, to decide:** text typed over by hand in the editor is not logged (only the De-identify
  passes are); snapshots keep the words from before (never exported, but in the project folder); the temporary audio
  and job files of a running transcription are not sealed by the password; and the editor's spell-check underline
  still comes from WebView2, which cannot take the project word list.

## Phase 3

- [ ] **Speakers, by hand.** In a transcript: open Speakers (Ctrl+Shift+P), name a speaker and give a role and an
  attribute (site, age band); merge two speakers; in a turn, press Alt+1 or Alt+2 to give it to a speaker, select
  some words and press Alt+2 to give just those; press Enter to split a turn and Backspace at a turn's start to join
  it to the one above; use each turn's speaker menu ("New speaker..."). Undo (Ctrl+Z) after each. The build session
  drove all of these through the debugging port on the two-speaker fixture and they worked; a person should judge
  whether they feel right.
- [ ] **Find the speakers again** on a real focus group where the first pass found the wrong number: set the count
  in Speakers and press Find speakers again. Your typed corrections should survive; names start again (Undo brings
  them back).
- [ ] **A real two-microphone recording.** Transcribe a recording with one microphone per person (a two-lavalier
  recorder writing left and right, or a file with one track per person) with Details > Advanced > "One channel per
  person". Check that nobody's words appear twice (each microphone hears the others; the app silences each one
  outside its own speaker) and that [crosstalk] marks real overlaps and not ordinary turn changes. Tested only on a
  made-up file (`tools/make_tracks_fixture.py`: two voices, the other voice 18 dB down, one planted overlap), where
  the result was right. Microphones whose levels differ a lot, and room echo, are the risk.
- [ ] **Separate audio tracks in one file** (Details > Advanced > "One audio track per person"). Built and unit tested
  for decoding, but no multi-track test file was at hand; an MKV or MP4 from a recorder that writes one track per
  person is needed. Files symphonia cannot read go through FFmpeg (`-map 0:a:N`).
- [ ] **The heavy pack on the graphics card, and its speed.** Phase 3 runs Whisper through a whisper-cli build for
  the processor (`tools/build-whisper.bat`, whisper.cpp v1.9.5). On this computer's processor it took 1.1 minutes for
  the one-minute fixture with the model loaded per batch; a 60-minute file was not timed. A Vulkan build
  (`tools/build-whisper.bat <src> <out> vulkan`, needs the Vulkan SDK) should be timed on `interview-60.wav`; the
  spec's target is under 10 minutes with a 6 GB card. Until then, Settings warns that the processor alone can take
  longer than the recording.
- [ ] **The heavy pack on another language.** Import a recording in a language the light pack does not cover (Details
  > Language, for example ja), Transcribe, and check that the heavy pack is used and the words are right. Not tested:
  no non-English recording was at hand. Whisper's word times are looser than Parakeet's (the editor says so).
- [ ] **Screen reader on the speakers panel and each turn's speaker menu (NVDA).**

## Phase 2

- [ ] **The phase's own test: correct a whole transcript with the keyboard only.** Open a transcribed recording (Edit),
  and without the mouse:
  - Play and pause with F4, skip with F3 and F5, and change speed with F6 and F7.
  - Move between turns with Ctrl+Up and Ctrl+Down, and type corrections.
  - Insert notation with Ctrl+K and timestamps with Ctrl+T.
  - Mark progress with Ctrl+M, save a snapshot with Ctrl+Shift+S, find with Ctrl+F, and save with Ctrl+S.

  The build session drove these keys through the debugging port on the four-person fixture. Playback, speed,
  rewind on resume, typing, notation, the checked marker, snapshot, find, save, undo and redo all worked, and the saved
  file kept word times in order. A person doing a real correction pass is the real test.
- [ ] **A foot pedal.** If you have a USB transcription pedal that types keys, set it up in Keys (press Change, then the
  pedal). Pedals that present as a game controller are a later phase.
- [ ] **Volume boost.** Choose 2× while a quiet recording plays: it should get louder. (Not checked by ear; the
  browser plays the recording through Web Audio once the boost is on.)
- [ ] **Screen reader in the editor (NVDA).** Each turn is announced as the speaker and time, and its text reads as
  plain text. Check that the playing-word highlight is not read out, and that the dialogs (Notation, Snapshots, Keys,
  Find) read sensibly.
- [ ] **Video in the editor.** An MP4 shows its picture above the waveform. A file the browser cannot play (WMA, AVI,
  MKV) plays from a sound-only copy, with a note saying so.
- [ ] **Spell check.** Words are underlined by Windows' own spell checker. The *project word list* exists since phase 4
  (De-identify > Possible names, where it stops words being suggested as names), but the editor's underline still
  comes from WebView2, which cannot take a custom list; underlining from our own checker with the word list is
  still to do.

## Phase 1

Build the app first (README, "Building"); it is `target\release\prism-transcribe.exe`.

- [ ] **The phase's own test: a 60-minute interview to Word with the network unplugged.** Unplug the cable or turn
  off Wi-Fi, start the app, New project, Import a real 60-minute interview (Expected speakers: 2), Transcribe, then
  Export to Word. The build session did this with the command line (`prism-transcribe-cli run`, 8.4 minutes, Word
  opened the result) but with the network connected; the transcription code has no network code in it, which is
  what this checks for real.
- [ ] **The window by hand.** The session drove the window through its debugging port (project, import, Transcribe
  button, progress, transcript, export), so the native parts were not tried: the folder and file pickers, the Save
  dialogs, Cancel during a transcription and then Transcribe again (it should carry on, not start over), and closing
  the app mid-transcription then transcribing again (the same).
- [ ] **Model download in the window.** On a computer without the models (or after renaming
  `%LOCALAPPDATA%\OpenStage\shared-models\speech`): the Speech models panel, Download (about 514 MB), the progress bar,
  and Import from an offline zip (`prism-transcribe-cli models export-zip light-pack.zip` makes one). With Settings,
  Offline on, Download should be greyed and the status bar should show the padlock.
- [ ] **Keyboard and screen reader.** Tab through the window and every dialog, and listen with NVDA: buttons, the
  progress bar's text, the transcript as plain text. Phase 2 makes the editor fully keyboard-driven; this is the
  first look.
- [ ] **A video file.** Import an MP4 or MKV. This computer has an FFmpeg (a GPL build from winget) on the PATH, which
  the app found. For 1.0 the app ships none and guides the person to install it (the FFmpeg section above).

## Phase 0

- [ ] **Run bench.exe on a laptop with no graphics card** (the spec's 4-core laptop target: a 60-minute file in
  under 20 minutes, speakers included). Copy `target\release\bench.exe` and the light pack folder
  (`%LOCALAPPDATA%\OpenStage\shared-models\speech\`: the files listed in docs/MODELS.md, about 0.7 GB) to the laptop,
  into the same place, plus the benchmark's `interview-60.wav` (docs/PHASE0-RESULTS.md) and its `.truth.json`, then run:
  `bench.exe interview-60.wav --truth interview-60.truth.json --speakers 2 --verify --json laptop.json`.
  Send back `laptop.json`. The build machine's 4-thread run is only a stand-in: its cores are much faster.
- [ ] **A real recording.** Every phase 0 figure comes from computer voices reading a script. Run bench.exe on one
  real interview or focus group you have consent to use (WAV, 16-bit, any length) with
  `--transcript out.txt` (add `--speakers N` if you know the count). Without a truth file it reports speed only; read
  the transcript and judge the words and the speaker turns. Phase 0's speaker results are an upper bound.
- [ ] **The light pack's licences, read by a person.** docs/MODELS.md records each model's licence and the texts are in
  docs/licences/. Two are CC BY 4.0 and need credit in the About box and the docs: Parakeet (NVIDIA) and the WeSpeaker
  ResNet34-LM embedding (WeSpeaker, VoxCeleb). The embedding file is changed by us (mean subtraction added); CC BY 4.0
  allows that with a note of the change. Decide whether phase 1 hosts the changed file or changes it on the computer
  after download (docs/MODELS.md, "The change to the embedding model").
- [ ] **FFmpeg.** OpenStage Author's ADR 0002 says "OpenStage has a rule against shipping FFmpeg"; this spec plans an
  LGPL-only FFmpeg as a separate program for video and unusual audio. Settle which holds before phase 1 builds import.
  For 1.0 (2026-12-01) Jason chose neither: the app guides the person to install FFmpeg themselves. Whether a later
  version ships an LGPL build, or a shared media pack through the Hubs, is still open.
- [ ] **Graphics-card build of whisper.cpp.** CUDA 12.8 on this computer refuses Visual Studio 2026's compiler, so
  the heavy pack's whisper.cpp was not built for the GPU. Either install the Vulkan SDK (whisper.cpp's Vulkan build
  works with any recent compiler) or a CUDA release that supports Visual Studio 2026; then a build session can run
  `tools\build-whisper-cuda.bat` (or a Vulkan equivalent) and time it on `interview-60.wav`.
- [ ] **Look at the app shell.** `cargo build -p prism-transcribe-app`, then run `target\debug\prism-transcribe.exe`:
  a window titled Prism Transcribe with the waveform icon should open and say whether the light pack is installed.
