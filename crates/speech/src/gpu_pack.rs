//! The GPU Voice Pack: an optional add-on, shared by both suites and made in the PrismQDA repository, that holds
//! NVIDIA's CUDA runtime files. No app's own installer carries them, and every app works on the CPU without it.
//! People install it from Prism Hub or OpenStage Hub, which offer it only on a computer with an NVIDIA graphics card.
//!
//! It installs to `%ProgramData%\GPU Voice Pack` and writes `version.json` there (`{"version": "1.0.0"}`) last.
//! Prism Transcribe uses it for the heavy pack: whisper-cli is started with the pack's folder on its `PATH`, so
//! whisper.cpp's own CUDA backend (`ggml-cuda.dll`, beside whisper-cli, part of whisper.cpp and not an NVIDIA file)
//! can load NVIDIA's runtime from the pack. Without the pack, or without that backend, whisper.cpp runs on the CPU.
//! The light pack's speech library is linked into the program for the CPU and does not use the pack.
//!
//! **Trust.** Any account can make folders under `%ProgramData%`, and by default add files to a folder there, so
//! another account on the computer could make the folder first and plant DLLs that whisper-cli would load. The pack
//! is used only when the folder, its `version.json`, every DLL folder and every DLL in them are kept to this
//! person, the system and the administrators, the same test Prism Hub makes before it trusts the folder
//! (OpenStage-Hub docs/how-it-works.md, "Add-ons"). A link anywhere in it is refused.

use std::path::{Path, PathBuf};

/// The pack's folder under `%ProgramData%` (the Hub catalog's `programDataFolder`).
pub const FOLDER: &str = "GPU Voice Pack";
/// NVIDIA's PCI vendor number (the Hub catalog's `requiresGpuVendor`).
pub const NVIDIA: u32 = 0x10DE;
/// whisper.cpp's CUDA backend, which whisper-cli loads from its own folder when it is there.
pub const WHISPER_CUDA_BACKEND: &str = "ggml-cuda.dll";
/// The note shown once when an NVIDIA graphics card is found and the pack is not installed.
pub const INSTALL_NOTE: &str = "For faster speech-to-text, install the GPU Voice Pack from the Hub.";

/// A larger version.json is not the pack's.
const MOST_VERSION_FILE_BYTES: u64 = 4096;

/// An installed pack that passed every check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GpuPack {
    pub folder: PathBuf,
    /// The release the pack's version.json names.
    pub version: String,
    /// The folders whose DLLs a program using the pack may load: the pack's folder, and its `bin` when there is one.
    pub dll_dirs: Vec<PathBuf>,
}

/// Whether this computer has an NVIDIA graphics adapter (asked of Windows once per run; software adapters do not count).
pub fn has_nvidia_gpu() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| os::gpu_vendors().contains(&NVIDIA))
}

/// The pack's folder on this computer (`%ProgramData%\GPU Voice Pack`), whether or not it is installed.
pub fn folder() -> Option<PathBuf> {
    os::program_data().map(|p| p.join(FOLDER))
}

/// The installed pack, when it is installed and safe to use.
pub fn find() -> Option<GpuPack> {
    find_in(&folder()?)
}

/// The pack in `folder`, when its version.json names a release and nothing in it can be changed by another account.
pub fn find_in(folder: &Path) -> Option<GpuPack> {
    if !is_plain_dir(folder) || !os::kept_to_me_or_system(folder) {
        return None;
    }
    let file = folder.join("version.json");
    if !is_plain_file(&file) || !os::kept_to_me_or_system(&file) {
        return None;
    }
    let version = read_version(&std::fs::read(&file).ok()?)?;
    let mut dll_dirs = vec![folder.to_path_buf()];
    let bin = folder.join("bin");
    if bin.exists() {
        if !is_plain_dir(&bin) || !os::kept_to_me_or_system(&bin) {
            return None;
        }
        dll_dirs.push(bin);
    }
    for dir in &dll_dirs {
        for entry in std::fs::read_dir(dir).ok()? {
            let path = entry.ok()?.path();
            let is_dll = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dll"));
            if is_dll && !(is_plain_file(&path) && os::kept_to_me_or_system(&path)) {
                return None;
            }
        }
    }
    Some(GpuPack { folder: folder.to_path_buf(), version, dll_dirs })
}

/// The release a version.json names: a small JSON object whose `version` is a plain version ("1.0.0", "1.0.0-beta.2").
pub fn read_version(bytes: &[u8]) -> Option<String> {
    if bytes.len() as u64 > MOST_VERSION_FILE_BYTES {
        return None;
    }
    let value: serde_json::Value = serde_json::from_slice(bytes).ok()?;
    let version = value.as_object()?.get("version")?.as_str()?.trim().trim_start_matches('v');
    let plain = !version.is_empty()
        && version.len() <= 64
        && version.starts_with(|c: char| c.is_ascii_digit())
        && version.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '+');
    plain.then(|| version.to_string())
}

/// Whether this whisper-cli can use the pack: whisper.cpp's CUDA backend is in its folder.
pub fn whisper_can_use(program: &Path) -> bool {
    program.parent().is_some_and(|d| d.join(WHISPER_CUDA_BACKEND).is_file())
}

/// A `PATH` for a program that uses the pack: the pack's DLL folders first, then this program's own `PATH`.
pub fn path_with(pack: &GpuPack) -> Option<std::ffi::OsString> {
    let mut dirs = pack.dll_dirs.clone();
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    std::env::join_paths(dirs).ok()
}

/// A real folder, not a link or a junction.
fn is_plain_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir() && !os::is_reparse_point(&m))
}

/// A real file, not a link.
fn is_plain_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file() && !os::is_reparse_point(&m))
}

#[cfg(windows)]
mod os {
    use std::path::{Path, PathBuf};

    pub fn gpu_vendors() -> Vec<u32> {
        use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
        let mut out = Vec::new();
        let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else { return out };
        for index in 0.. {
            let Ok(adapter) = (unsafe { factory.EnumAdapters1(index) }) else { break };
            if let Ok(desc) = unsafe { adapter.GetDesc1() } {
                if desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) == 0 && !out.contains(&desc.VendorId) {
                    out.push(desc.VendorId);
                }
            }
        }
        out
    }

    pub fn program_data() -> Option<PathBuf> {
        use windows::Win32::System::Com::CoTaskMemFree;
        use windows::Win32::UI::Shell::{FOLDERID_ProgramData, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_ProgramData, KF_FLAG_DEFAULT, None).ok()?;
            let text = path.to_string().ok();
            CoTaskMemFree(Some(path.0 as *const _));
            text.filter(|t| !t.is_empty()).map(PathBuf::from)
        }
    }

    pub fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
        use std::os::windows::fs::MetadataExt;
        meta.file_attributes() & 0x400 != 0 // FILE_ATTRIBUTE_REPARSE_POINT
    }

    /// The rights that let an account change a file or folder, or what is in a folder: write or append data (add a
    /// file or a subfolder), delete what is in it, delete it, change its permissions or owner, and generic write and all.
    const CHANGE_RIGHTS: u32 = 0x0002 | 0x0004 | 0x0040 | 0x0001_0000 | 0x0004_0000 | 0x0008_0000 | 0x4000_0000 | 0x1000_0000;

    /// Whether a file or folder is kept to the person running the program, Windows itself (SYSTEM) and the
    /// Administrators group: one of them owns it, and its permissions let no one else change it or add to it. A
    /// permission that passes only to things made inside it later (CREATOR OWNER's) is not counted. Any other kind of
    /// allowing permission, or none at all (anyone may change it), is refused. The same test as Prism Hub's.
    pub fn kept_to_me_or_system(path: &Path) -> bool {
        use std::ffi::c_void;
        use windows::core::HSTRING;
        use windows::Win32::Foundation::{CloseHandle, LocalFree, HANDLE, HLOCAL};
        use windows::Win32::Security::Authorization::{GetNamedSecurityInfoW, SE_FILE_OBJECT};
        use windows::Win32::Security::*;
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        unsafe {
            let mut user_buffer = Vec::<u8>::new();
            let mut token = HANDLE::default();
            if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).is_err() {
                return false;
            }
            let mut size = 0u32;
            let _ = GetTokenInformation(token, TokenUser, None, 0, &mut size);
            user_buffer.resize(size as usize, 0);
            let got_user = size > 0 && GetTokenInformation(token, TokenUser, Some(user_buffer.as_mut_ptr() as *mut _), size, &mut size).is_ok();
            let _ = CloseHandle(token);
            if !got_user {
                return false;
            }
            let me = (*(user_buffer.as_ptr() as *const TOKEN_USER)).User.Sid;
            let trusted = |sid: PSID| {
                IsWellKnownSid(sid, WinLocalSystemSid).as_bool() || IsWellKnownSid(sid, WinBuiltinAdministratorsSid).as_bool() || EqualSid(sid, me).is_ok()
            };

            let mut owner = PSID::default();
            let mut dacl: *mut ACL = std::ptr::null_mut();
            let mut descriptor = PSECURITY_DESCRIPTOR::default();
            let name = HSTRING::from(path.as_os_str());
            let wanted = OWNER_SECURITY_INFORMATION | DACL_SECURITY_INFORMATION;
            if GetNamedSecurityInfoW(&name, SE_FILE_OBJECT, wanted, Some(&mut owner), None, Some(&mut dacl), None, &mut descriptor).is_err() {
                return false;
            }
            let mut kept = trusted(owner) && !dacl.is_null();
            if kept {
                let mut info = ACL_SIZE_INFORMATION::default();
                kept = GetAclInformation(dacl, &mut info as *mut _ as *mut c_void, std::mem::size_of::<ACL_SIZE_INFORMATION>() as u32, AclSizeInformation).is_ok();
                for index in 0..info.AceCount {
                    if !kept {
                        break;
                    }
                    let mut ace: *mut c_void = std::ptr::null_mut();
                    if GetAce(dacl, index, &mut ace).is_err() || ace.is_null() {
                        kept = false;
                        break;
                    }
                    let header = &*(ace as *const ACE_HEADER);
                    // 0x08: inherit-only, so it does not apply to this file or folder itself.
                    if header.AceFlags & 0x08 != 0 {
                        continue;
                    }
                    match header.AceType {
                        0 => {
                            let allowed = &*(ace as *const ACCESS_ALLOWED_ACE);
                            let sid = PSID(&allowed.SidStart as *const u32 as *mut c_void);
                            if allowed.Mask & CHANGE_RIGHTS != 0 && !trusted(sid) {
                                kept = false;
                            }
                        }
                        // Other kinds of allowing permission (object, callback, compound) are not expected on a file: refused.
                        4 | 5 | 9 | 11 => kept = false,
                        // Denying and auditing permissions take nothing away from what is checked here.
                        _ => {}
                    }
                }
            }
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
            kept
        }
    }
}

#[cfg(not(windows))]
mod os {
    use std::path::{Path, PathBuf};
    pub fn gpu_vendors() -> Vec<u32> {
        Vec::new()
    }
    pub fn program_data() -> Option<PathBuf> {
        None
    }
    pub fn is_reparse_point(meta: &std::fs::Metadata) -> bool {
        meta.file_type().is_symlink()
    }
    pub fn kept_to_me_or_system(_path: &Path) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_version_file_names_a_plain_release() {
        assert_eq!(read_version(br#"{"version": "1.0.0"}"#).as_deref(), Some("1.0.0"));
        assert_eq!(read_version(br#"{"version": "v1.2.0-beta.2", "other": 1}"#).as_deref(), Some("1.2.0-beta.2"));
        for bad in [&br#"{"version": ""}"#[..], br#"{"version": 1}"#, br#"["1.0.0"]"#, br#"{"version": "..\\x"}"#, br#"{"version": "beta"}"#, b"not json"] {
            assert_eq!(read_version(bad), None, "{}", String::from_utf8_lossy(bad));
        }
        let big = format!(r#"{{"version": "1.0.0", "pad": "{}"}}"#, "x".repeat(5000));
        assert_eq!(read_version(big.as_bytes()), None);
    }

    #[test]
    fn whisper_uses_the_pack_only_with_its_cuda_backend_beside_it() {
        let d = tempfile::tempdir().unwrap();
        let program = d.path().join("whisper-cli.exe");
        std::fs::write(&program, b"").unwrap();
        assert!(!whisper_can_use(&program));
        std::fs::write(d.path().join(WHISPER_CUDA_BACKEND), b"").unwrap();
        assert!(whisper_can_use(&program));
    }

    #[cfg(windows)]
    #[test]
    fn the_pack_folder_comes_first_on_the_path() {
        let pack = GpuPack { folder: "C:\\P".into(), version: "1.0.0".into(), dll_dirs: vec!["C:\\P".into(), "C:\\P\\bin".into()] };
        let path: Vec<PathBuf> = std::env::split_paths(&path_with(&pack).unwrap()).collect();
        assert_eq!(&path[..2], &[PathBuf::from("C:\\P"), PathBuf::from("C:\\P\\bin")]);
    }

    /// A folder under this person's temp folder is kept to them, the system and the administrators, as the pack's
    /// installer keeps its own; letting the Users group write to the folder, or to one DLL, makes the pack unusable.
    #[cfg(windows)]
    #[test]
    fn the_pack_is_used_only_while_no_other_account_can_change_it() {
        let d = tempfile::tempdir().unwrap();
        let pack = d.path().join(FOLDER);
        std::fs::create_dir(&pack).unwrap();
        assert_eq!(find_in(&pack), None, "no version.json: not installed");
        std::fs::write(pack.join("version.json"), br#"{"version": "1.0.0"}"#).unwrap();
        std::fs::create_dir(pack.join("bin")).unwrap();
        std::fs::write(pack.join("bin").join("cudart64_12.dll"), b"").unwrap();
        let found = find_in(&pack).expect("a kept folder is used");
        assert_eq!(found.version, "1.0.0");
        assert_eq!(found.dll_dirs, vec![pack.clone(), pack.join("bin")]);

        let grant = |path: &Path, flags: &str| {
            let ok = std::process::Command::new("icacls").arg(path).args(["/grant", &format!("*S-1-5-32-545:{flags}"), "/Q"]).status().unwrap().success();
            assert!(ok, "icacls");
        };
        let dll = pack.join("bin").join("cudart64_12.dll");
        grant(&dll, "(W)");
        assert_eq!(find_in(&pack), None, "a DLL another account can change");
        std::process::Command::new("icacls").arg(&dll).args(["/remove:g", "*S-1-5-32-545", "/Q"]).status().unwrap();
        assert!(find_in(&pack).is_some());
        grant(&pack, "(AD)");
        assert_eq!(find_in(&pack), None, "a folder another account can add to");
    }

    #[test]
    fn a_missing_folder_is_no_pack() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(find_in(&d.path().join(FOLDER)), None);
    }
}
