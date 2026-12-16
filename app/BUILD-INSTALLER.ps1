# Builds the interface, the desktop app and the Windows installer, then writes the installer's SHA-256 beside it.
# Adapted from Prism Survey's app\BUILD-INSTALLER.ps1.
#
#   powershell -ExecutionPolicy Bypass -File app\BUILD-INSTALLER.ps1                         an unsigned installer
#   powershell -ExecutionPolicy Bypass -File app\BUILD-INSTALLER.ps1 -Sign                   signed and timestamped
#   powershell -ExecutionPolicy Bypass -File app\BUILD-INSTALLER.ps1 -Whisper <folder> ...   with the heavy pack's program
#
# BUILD PRISM TRANSCRIBE INSTALLER.bat in the project folder runs the first form.
#
# It builds only from a tagged commit with nothing uncommitted (CLAUDE.md, "Releases"), so each release tag points at the
# exact commit its build came from; it stops otherwise. The result is target\release\bundle\nsis\
# Prism Transcribe_<version>_x64-setup.exe, with a .sha256.txt and a .source.txt (the tag and commit) beside it.
#
# -Whisper names a folder holding whisper.cpp's whisper-cli.exe and its DLLs (tools\build-whisper.bat makes one). They
# go into the installer's "whisper" folder, where the app looks first, so the heavy pack works without setup. Without
# it, the installer has no whisper-cli and Settings asks for one when the heavy pack is used.
#
# -Sign uses the suite's signing scripts, copied fresh into this build's work folder each time so that two builds signing
# at once never share their settings file. OPENSTAGE_SIGN_TOOLS names the folder that holds
# sign_windows.py and check_signatures.py (as in the PrismQDA and OpenStage repositories); their header says which
# settings and sign-in they need (OPENSTAGE_SIGN_* and az login). Tauri is given sign_windows.py as its signCommand
# through a temporary configuration, so no signing setting goes into tauri.conf.json or the repository. whisper-cli and
# its DLLs are signed before they go in. check_signatures.py then checks the setup and every program inside it before
# the SHA-256 is written, so the hash is the signed file's. The build stops if anything is unsigned or untimestamped.
#
# The native speech library comes from SHERPA_ONNX_ARCHIVE_DIR, a folder holding the archive named below, whose SHA-256
# is checked first (docs\MODELS.md). The unpacked copy from earlier builds is thrown away, so what is linked is always
# what was checked, and the build never fetches it.
#
# -Updates makes the setup something the program's Check for updates button accepts (docs\UPDATES.md): after the code
# signature, it is signed with the update key (TAURI_SIGNING_PRIVATE_KEY_PATH names the key tools\make-update-key.ps1
# made, TAURI_SIGNING_PRIVATE_KEY_PASSWORD its password), and target\release-assets\latest.json is written, with
# docs\release-notes\<version>.txt as the notes (-NotesFile names another file). It stops if PUBKEY in app\src-tauri\src\updates.rs is empty or is not that key's public
# half: such a program would refuse every update.

param([switch]$Sign, [string]$Whisper, [switch]$Updates, [string]$NotesFile = '')

$ErrorActionPreference = 'Stop'
if ([Environment]::ProcessorCount -ge 32) {
    # The sibling builds' rule: CPUs 16 to 31, the efficiency cores, because long builds are unstable on the others.
    [System.Diagnostics.Process]::GetCurrentProcess().ProcessorAffinity = [IntPtr]4294901760
}

$app = Split-Path -Parent $MyInvocation.MyCommand.Path
$root = Split-Path -Parent $app
# Paths given on the command line are read from where the build was started; the build moves between folders later.
if ($NotesFile) { $NotesFile = (Resolve-Path $NotesFile).Path }
if ($Whisper) { $Whisper = (Resolve-Path $Whisper).Path }

Push-Location $root
$pending = git status --porcelain
if ($LASTEXITCODE) { Pop-Location; throw 'git is needed to check what the build is made from' }
if ($pending) { Pop-Location; throw "There are changes not committed. Commit everything and tag the commit before building:`n$($pending -join "`n")" }
$tag = git describe --exact-match --tags HEAD 2>$null
if ($LASTEXITCODE -or -not $tag) { Pop-Location; throw 'This commit has no tag. Tag it (for example v0.1.0-alpha.1) before building, so the release tag points at this build.' }
$commit = git rev-parse HEAD
$version = (Get-Content (Join-Path $app 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
if ($tag -ne "v$version") { Pop-Location; throw "The tag is $tag but the app's version is $version; they must match (v$version)." }
Pop-Location
"Building Prism Transcribe $version from tag $tag (commit $commit)"

# Third-party licences: THIRD-PARTY.md must be current and every licence accepted.
python (Join-Path $root 'tools\third_party.py')
if ($LASTEXITCODE) { throw 'tools\third_party.py found a licence that is not accepted (see above)' }
Push-Location $root
$changed = git status --porcelain THIRD-PARTY.md
Pop-Location
if ($changed) { throw 'THIRD-PARTY.md changed: commit it, tag again, and build again' }

# The native speech library: only the checked archive, unpacked afresh.
$archive = 'sherpa-onnx-v2.0.1-win-x64-static-MT-Release-lib.tar.bz2'
$archiveHash = '23e7b986b197eda0bbc47ff3d7d5c87afd6ef2b9077214ba26b0f1ec52ef0e66'
if ($env:SHERPA_ONNX_LIB_DIR) { throw 'SHERPA_ONNX_LIB_DIR is set: it would replace the checked speech library. Clear it and build again' }
if (-not $env:SHERPA_ONNX_ARCHIVE_DIR) { throw "SHERPA_ONNX_ARCHIVE_DIR must name the folder that holds $archive (docs\MODELS.md)" }
$archiveFile = Join-Path $env:SHERPA_ONNX_ARCHIVE_DIR $archive
if (-not (Test-Path $archiveFile)) { throw "$archiveFile is not there" }
if ((Get-FileHash $archiveFile -Algorithm SHA256).Hash.ToLower() -ne $archiveHash) { throw "$archiveFile is not the file docs\MODELS.md names (its SHA-256 differs)" }
$unpacked = Join-Path $root 'target\sherpa-onnx-prebuilt'
$archiveFull = (Resolve-Path $archiveFile).Path
if ($archiveFull.StartsWith($unpacked, [StringComparison]::OrdinalIgnoreCase)) { throw "SHERPA_ONNX_ARCHIVE_DIR must not be $unpacked, which is emptied" }
if (Test-Path $unpacked) { Remove-Item -Recurse -Force $unpacked }
Push-Location $root
cargo clean --release -p sherpa-onnx-sys
if ($LASTEXITCODE) { Pop-Location; throw 'the earlier speech library build could not be cleared' }
Pop-Location
"Native speech library: $archive, checked"

# Leaves the builder's folders out of the program (Rust writes source paths into error messages).
$remap = @("--remap-path-prefix=$env:USERPROFILE=/user", "--remap-path-prefix=$root=/prismtranscribe")
$env:CARGO_ENCODED_RUSTFLAGS = (@($env:CARGO_ENCODED_RUSTFLAGS) + $remap | Where-Object { $_ }) -join [string][char]31

$dryRun = ($env:OPENSTAGE_SIGN_DRY_RUN -eq '1')
$python = (Get-Command python -ErrorAction SilentlyContinue).Source
if ($Sign) {
    $tools = $env:OPENSTAGE_SIGN_TOOLS
    if (-not $tools -or -not (Test-Path (Join-Path $tools 'sign_windows.py'))) {
        throw 'OPENSTAGE_SIGN_TOOLS must name the folder that holds the suite''s sign_windows.py and check_signatures.py'
    }
    if (-not $python) { throw 'python was not found, and signing needs it' }
    if (-not $env:OPENSTAGE_SIGN_PUBLISHER) { throw 'OPENSTAGE_SIGN_PUBLISHER is not set: it names the signer the build must see on every file' }
    # The suite's scripts write their settings file (metadata.json) beside the repository they sit in, so two builds
    # signing at once through the same folder overwrite each other's file and one fails. This build runs a copy taken
    # from that folder now, in its own work folder: the scripts are still the suite's, the settings still the user's.
    $signTools = Join-Path $root 'target\installer-work\sign\tools'
    New-Item -ItemType Directory -Force $signTools | Out-Null
    Copy-Item (Join-Path $tools 'sign_windows.py'), (Join-Path $tools 'check_signatures.py') $signTools -Force
    if (-not $dryRun) {
        & $python (Join-Path $signTools 'sign_windows.py') --ready
        if ($LASTEXITCODE) { throw 'signing cannot start: see what is missing above' }
    }
}
$updateKey = $null
if ($Updates) {
    $updateKey = $env:TAURI_SIGNING_PRIVATE_KEY_PATH
    if (-not $updateKey -or -not (Test-Path $updateKey)) { throw 'TAURI_SIGNING_PRIVATE_KEY_PATH must name the update key file (tools\make-update-key.ps1 makes it)' }
    if (-not (Test-Path "$updateKey.pub")) { throw "the public half of the update key is not beside it ($updateKey.pub)" }
    $source = Get-Content (Join-Path $app 'src-tauri\src\updates.rs') -Raw
    if ($source -notmatch 'pub const PUBKEY: &str = "([^"]*)";') { throw 'PUBKEY was not found in updates.rs' }
    $built = $Matches[1]
    if (-not $built) { throw 'PUBKEY in app\src-tauri\src\updates.rs is empty, so the program would not check for updates at all (tools\make-update-key.ps1 puts it there)' }
    if ($built -ne (Get-Content "$updateKey.pub" -Raw).Trim()) { throw 'PUBKEY in updates.rs is not the public half of the update key; a program built like that would refuse every update' }
    if ($NotesFile -and -not (Test-Path $NotesFile)) { throw "the notes file $NotesFile is not there" }
    if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
        # Asked here, hidden, and kept only in this build's process: a password typed on a command line can be read by
        # other programs.
        $secure = Read-Host -AsSecureString 'Password of the update key'
        $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD = [System.Net.NetworkCredential]::new('', $secure).Password
        if (-not $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) { throw 'no password was given for the update key' }
    }
    # Try the key and password now, on a scratch file, rather than after the whole build.
    $probe = Join-Path ([System.IO.Path]::GetTempPath()) ("prism-transcribe-keycheck-" + [guid]::NewGuid().ToString('N') + '.txt')
    'key check' | Out-File -Encoding ascii $probe
    node (Join-Path $app 'ui\node_modules\@tauri-apps\cli\tauri.js') signer sign -f $updateKey $probe *> $null
    $ok = ($LASTEXITCODE -eq 0) -and (Test-Path "$probe.sig")
    Remove-Item -Force -ErrorAction SilentlyContinue $probe, "$probe.sig"
    if (-not $ok) { throw 'the update key could not sign with that password (wrong password?); nothing was built' }
    'Update key and password: ok'
}

$work = Join-Path $root 'target\installer-work'
New-Item -ItemType Directory -Force $work | Out-Null
$config = @{ bundle = @{ windows = @{} } }
if ($Sign) {
    $config.bundle.windows.signCommand = @{ cmd = $python; args = @((Join-Path $signTools 'sign_windows.py'), '--description', 'Prism Transcribe', '%1') }
}
if ($Whisper) {
    if (-not (Test-Path (Join-Path $Whisper 'whisper-cli.exe'))) { throw "$Whisper has no whisper-cli.exe" }
    # NVIDIA's own files (the CUDA runtime, cuBLAS, cuDNN and the rest) never go in this installer: they come only in
    # the GPU Voice Pack, an add-on the Hubs install (crates\speech\src\gpu_pack.rs). whisper.cpp's ggml-cuda.dll is
    # whisper.cpp's own and may come along; it loads NVIDIA's files from the pack, or does nothing without it.
    $nvidia = Get-ChildItem (Join-Path $Whisper '*') -Include '*.exe', '*.dll' | Where-Object {
        $_.Name -match '^(cudart|cublas|cublasLt|cudnn|cufft|curand|cusolver|cusparse|nvrtc|nvJitLink|nvblas|nppc|npp|nvcuda|nvml|cupti|nvToolsExt)' -or
        $_.VersionInfo.CompanyName -match 'NVIDIA'
    }
    if ($nvidia) { throw "$Whisper holds NVIDIA's own files ($(($nvidia | ForEach-Object Name) -join ', ')). They belong in the GPU Voice Pack, not in this installer: take them out of the folder" }
    $stage = Join-Path $work 'whisper'
    # The staged copies are kept, signed, while the files they came from are unchanged (names and SHA-256 in
    # whisper.source.txt), so a second build does not sign them all again; files already signed are left as they are.
    $stamp = (Get-ChildItem (Join-Path $Whisper '*') -Include '*.exe', '*.dll' | Sort-Object Name | ForEach-Object { "$($_.Name) $((Get-FileHash $_.FullName -Algorithm SHA256).Hash)" }) -join "`n"
    $stampFile = Join-Path $work 'whisper.source.txt'
    $same = (Test-Path $stage) -and (Test-Path $stampFile) -and ((Get-Content $stampFile -Raw).Trim() -eq $stamp.Trim())
    if (-not $same) {
        if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
        New-Item -ItemType Directory -Force $stage | Out-Null
        Copy-Item (Join-Path $Whisper '*.exe'), (Join-Path $Whisper '*.dll') $stage
        [System.IO.File]::WriteAllText($stampFile, $stamp)
    }
    if ($Sign -and -not $dryRun) {
        foreach ($f in Get-ChildItem $stage -File) {
            & $python (Join-Path $signTools 'sign_windows.py') --description 'whisper.cpp (for Prism Transcribe)' $f.FullName
            if ($LASTEXITCODE) { throw "could not sign $($f.Name)" }
        }
    }
    $res = [ordered]@{ '../../LICENSE' = 'LICENSE'; '../../NOTICE' = 'NOTICE'; '../../THIRD-PARTY.md' = 'THIRD-PARTY.md' }
    foreach ($f in Get-ChildItem $stage -File) { $res[$f.FullName.Replace('\', '/')] = "whisper/$($f.Name)" }
    $config.bundle.resources = $res
}
$configFile = Join-Path $work 'tauri.release.conf.json'
$config | ConvertTo-Json -Depth 8 | Out-File -Encoding ascii $configFile

Set-Location (Join-Path $app 'ui')
if (-not (Test-Path 'node_modules')) { npm ci --no-audit --no-fund; if ($LASTEXITCODE) { throw 'npm ci failed' } }
npm run build
if ($LASTEXITCODE) { throw 'the interface did not build' }

Set-Location $app
node ui\node_modules\@tauri-apps\cli\tauri.js build --ci --config $configFile
if ($LASTEXITCODE) { throw 'the app did not build' }

$installer = Get-ChildItem (Join-Path $root 'target\release\bundle\nsis') -Filter '*-setup.exe' | Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($Sign -and -not $dryRun) {
    & $python (Join-Path $signTools 'check_signatures.py') $installer.FullName
    if ($LASTEXITCODE) { throw 'the setup was built, but it is not signed as it should be (see above)' }
}
$hash = (Get-FileHash $installer.FullName -Algorithm SHA256).Hash.ToLower()
"$hash  $($installer.Name)" | Out-File -Encoding ascii "$($installer.FullName).sha256.txt"
"Built from tag $tag, commit $commit" | Out-File -Encoding ascii "$($installer.FullName).source.txt"
# The files to upload: GitHub turns spaces in asset names into dots, so the release carries the same setup with a hyphen
# (Prism Hub's setupPattern matches this name).
$assets = Join-Path $root 'target\release-assets'
New-Item -ItemType Directory -Force $assets | Out-Null
$upload = $installer.Name.Replace(' ', '-')
Copy-Item $installer.FullName (Join-Path $assets $upload) -Force
"$hash  $upload" | Out-File -Encoding ascii (Join-Path $assets "$upload.sha256.txt")
if ($Updates) {
    # After the code signature, because the update signature covers the exact bytes people download.
    # The version is written into the signature too, so a program refuses it under any other version.
    $version = (Get-Content (Join-Path $app 'src-tauri\tauri.conf.json') -Raw | ConvertFrom-Json).version
    node (Join-Path $app 'ui\node_modules\@tauri-apps\cli\tauri.js') signer sign -f $updateKey --app-version $version (Join-Path $assets $upload)
    if ($LASTEXITCODE) { throw 'the update signature could not be made' }
    $sigFile = Join-Path $assets "$upload.sig"
    if (-not (Test-Path $sigFile)) { throw 'the update signature file was not written' }
    # Without -NotesFile, this version's notes in the tagged commit are used, so the button shows what was released.
    if (-not $NotesFile) {
        $kept = Join-Path $root "docs\release-notes\$version.txt"
        if (Test-Path $kept) { $NotesFile = $kept }
    }
    $notes = if ($NotesFile) { (Get-Content $NotesFile -Raw -Encoding UTF8).Trim() } else { "See the release notes for version $version." }
    $manifest = [ordered]@{
        version   = $version
        notes     = $notes
        pub_date  = (Get-Date).ToUniversalTime().ToString('yyyy-MM-ddTHH:mm:ssZ')
        platforms = [ordered]@{ 'windows-x86_64' = [ordered]@{ signature = (Get-Content $sigFile -Raw).Trim(); url = "https://github.com/jasonswrench-beep/prism_transcription/releases/download/v$version/$upload" } }
    }
    [System.IO.File]::WriteAllText((Join-Path $assets 'latest.json'), ($manifest | ConvertTo-Json -Depth 6), (New-Object System.Text.UTF8Encoding $false))
    "Wrote $(Join-Path $assets 'latest.json'): after the release is published, upload it to the update-feed release (docs\UPDATES.md)"
}
"Built $($installer.FullName) from tag $tag"
"To upload: $(Join-Path $assets $upload) and its .sha256.txt"
"SHA-256 $hash"
