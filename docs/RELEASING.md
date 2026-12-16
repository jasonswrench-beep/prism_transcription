# Releasing Prism Transcribe through Prism Hub

The first release is 0.1.0-alpha.1. With a pre-release suffix it is shown in Prism Hub as a preview; a plain version
(0.1.0) is shown as stable. Everything below that leaves this repository waits for the maintainer's go-ahead.

**Done for 0.1.0-alpha.1 (2026-11-17):** licences accepted, commit `2e10a80` tagged and built signed, the repository
made public, and the release published as a pre-release, tag `v0.1.0-alpha.1` (setup 13,095,256 bytes,
SHA-256 `cf695b844d0e642ac59072eecd5709c5458e19ab282e2df43a1c1991c8a2c797`).

**Done for 0.1.0-alpha.2 (2026-11-18):** commit `8c0ee05` tagged and built signed with `-Updates` (update key
`4DB2DDFC6F5A6279`), published as a pre-release, tag `v0.1.0-alpha.2` (setup 13,602,976 bytes, SHA-256
`47732b62c6ea8aca679c312e01e388b835f3dd8d15a2ad5b226cd2d5051f2e71`), and the `update-feed` release made, holding its
`latest.json`. The first version Check for updates can update from.

**Done for 0.1.0-alpha.3 (2026-11-24):** commit `2c1a06d` tagged and built signed with `-Updates`, published as a
pre-release, tag `v0.1.0-alpha.3` (setup 13,616,344
bytes, SHA-256 `72b7d82966677353ff8057c03ab129d953250d972ddcdb8fe9a7e484c5ef910e`), and its `latest.json` put in
`update-feed`: the first update Check for updates can offer.

**Done for 1.0.0 (2026-12-01), the first stable release:** commit `818f1e9` tagged and built signed with `-Updates`
(by double-clicking `BUILD SIGNED TRANSCRIBE RELEASE.bat` on the maintainer's desktop), published as a normal release
marked latest: https://github.com/jasonswrench-beep/prism_transcription/releases/tag/v1.0.0 (setup 13,658,000 bytes,
SHA-256 `eaf9f6cf5fadf3e2041660b3c37209112043feb7c931ba76c7850e73486b029a`), and its `latest.json` put in
`update-feed`, so alpha 2 and alpha 3 are offered it. No FFmpeg is shipped; the app guides the person to install it.

**Alpha release pages removed (2026-12-01):** the GitHub release pages for 0.1.0-alpha.1, alpha.2 and alpha.3, with
their setup files, were deleted, so 1.0.0 is the only download. Their tags are kept and never move, so each alpha's
commit can still be found; the sizes and SHA-256 above identify the setups people downloaded. The `update-feed`
release is unchanged and offers 1.0.0.

The Prism Hub entry (step 6) is done: the Hub offers Prism Transcribe. **Still to do:** the PrismQDA item (step 7).

## In this repository

1. **Licences.** `python tools/third_party.py --check` must pass. Every licence is permissive except two MPL-2.0
   groups, used unchanged and accepted by name on 2026-11-17, as for Prism Survey: the five crates Tauri's window
   needs (cssparser, cssparser-macros, dtoa-short, option-ext, selectors) and symphonia, the audio decoder. A new
   non-permissive licence stops the build until it is decided.
2. **Commit and tag.** Commit everything, then tag that commit `v0.1.0-alpha.1` (the version in Cargo.toml,
   tauri.conf.json and app/ui/package.json). A pushed tag never moves; a rebuilt release takes a new version.
3. **Build.** `app\BUILD-INSTALLER.ps1 -Sign -Whisper <whisper-cli folder>` on the maintainer's computer, after signing
   in to the code-signing service, and with `OPENSTAGE_SIGN_TOOLS` and the `OPENSTAGE_SIGN_*` settings set (the suite's
   signing scripts; the same code-signing account as PrismQDA). `SHERPA_ONNX_ARCHIVE_DIR` names the folder that holds
   the native speech library's archive, whose SHA-256 is checked (docs/MODELS.md). It refuses an untagged or dirty
   tree, a tag that does not match the version, and an unaccepted licence. The result is `target\release\bundle\nsis\Prism Transcribe_<version>_x64-
   setup.exe` with its `.sha256.txt` and `.source.txt`, and the files to upload in `target\release-assets\`:
   the same setup named `Prism-Transcribe_<version>_x64-setup.exe` (GitHub turns spaces in asset names into dots)
   with its `.sha256.txt`. `-Whisper` puts whisper.cpp's whisper-cli (built by
   `tools\build-whisper.bat`) inside, signed, so the heavy pack needs no setup.
4. **Try it.** Install on a computer without the development tools (TESTING-TODO, phase 5).

## On GitHub

5. **A public repository with a release.** Prism Hub downloads only from a public repository's releases. The
   repository (`jasonswrench-beep/prism_transcription`) is public since 2026-11-17. Publish a release for the tag,
   marked as a pre-release for an alpha or beta, with the two files from `target\release-assets\`, titled "Prism Transcribe 0.1.0 alpha 1", the body in plain words with a "Download" list
   (each file's name, size and SHA-256) and a note that it is an alpha, as PrismQDA's betas do.

## In Prism Hub (the OpenStage-Hub repository, under its own CLAUDE.md)

6. **The catalog entry**, in `brands\prism\apps.json` under `apps`, with an icon in `brands\prism\icons\` (an SVG of at
   most 32 KB; `assets\icon.svg` here, checked for size):

   ```json
   {
     "id": "prism-transcribe",
     "name": "Prism Transcribe",
     "mark": { "letters": "tr", "color": "#4B3FD8", "icon": "icons/prism-transcribe.svg" },
     "description": "Transcribe interviews and focus groups on your own computer and send them to PrismQDA",
     "repository": "jasonswrench-beep/prism_transcription",
     "installedAs": "Prism Transcribe",
     "programFile": "prism-transcribe.exe",
     "quietSwitch": ["/P"],
     "expectedSigner": "Jason Wrench",
     "setupPattern": "^Prism-Transcribe_.*_x64-setup\\.exe$",
     "comingSoonUntilReleased": true
   }
   ```

   The description is the spec's ("How it appears in Prism Hub"). `comingSoonUntilReleased` lists it under Coming
   soon until the repository is public and has a release. Then `Update Prism Catalog.bat` signs and publishes the
   catalog (it needs `gh` signed in and the catalog key's password).

## In PrismQDA (the prismqda repository, under its own CLAUDE.md)

7. **The matching development item** (the spec's phase 5 note), for `TODO.md` under the development list:

   > - [ ] **7. Read Prism Transcribe's .prismtx.** Import a `.prismtx` package (docs/PRISMTX.md in
   >   prism_transcription) as transcript sources: one `speaker_turn` unit per turn with `time_start_ms` and
   >   `time_end_ms`, interviewer turns `excluded`, one case per speaker holding that speaker's turns with its
   >   attributes, and the recording linked by path or, failing that, by fingerprint. Refuse an unknown major version.
   >   Open `.prismtx` from the command line and register it as a file type, so Prism Transcribe's "Open in PrismQDA"
   >   can hand it over. Until then, Prism Transcribe's `.qdpx` export imports with the same turns, times and cases
   >   (checked against `import_qdpx` on 2026-11-17).

   A request for the suite's core to own the format, as PSTAT-1 and the family exchange are, would go in
   PrismQDA's `CORE-REQUESTS.md` as R7.

## Updates (from the next release)

8. **The update key, once:** `tools\make-update-key.ps1` (it asks the maintainer for a password and puts the public half in
   `app\src-tauri\src\updates.rs`; commit that). Back up the key folder and the password. **Done 2026-11-18:** minisign
   key `4DB2DDFC6F5A6279`, its public half in `updates.rs`; the private key is in `PrismTranscribe-update-key` in
   the maintainer's profile folder, outside the repository. Programs built from this commit on accept only updates it signed.
9. **Each release:** write `docs/release-notes/<version>.txt`, build with `-Updates` as well, publish the release, then upload
   `target\release-assets\latest.json` to the `update-feed` release (a pre-release made once, titled "Update feed: not a
   download"). The steps are in [UPDATES.md](UPDATES.md). 0.1.0-alpha.1 has no key built in, so its Check for updates
   says it is not set up; people move from it to the next version through Prism Hub or by installing the new setup.

## After the release

- "Open in PrismQDA" today opens PrismQDA (found at `%LOCALAPPDATA%\PrismQDA`) and says to import the `.qdpx`; once
  PrismQDA reads `.prismtx` from the command line, it can open the package directly.
- Without PrismQDA, the app opens Prism Hub. Hub has no "install this app" link yet; that would be a Hub feature.
