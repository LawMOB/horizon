//! Native schematic import: pick a file and copy it into the schemas folder.
//!
//! On iOS, UIKit presents Files on the main thread and returns asynchronously.
//! Desktop dialogs use a short-lived worker. Results are collected on a client
//! tick. Only the native OS integration uses platform code: Windows calls
//! `GetOpenFileNameW` and launches `explorer.exe`, macOS uses `osascript` and
//! `open`, and Linux uses `zenity`/`kdialog` and `xdg-open`.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImportOutcome {
    Imported { dest: PathBuf, file_name: String },
    AlreadyPresent { file_name: String },
}

#[cfg(windows)]
mod wide {
    use std::ffi::OsString;
    use std::os::windows::ffi::{OsStrExt, OsStringExt};
    use std::path::Path;

    pub fn with_nul(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn path_with_nul(path: &Path) -> Vec<u16> {
        path.as_os_str().encode_wide().chain(std::iter::once(0)).collect()
    }

    pub fn from_wide_nul(buf: &[u16]) -> OsString {
        let len = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        OsString::from_wide(&buf[..len])
    }
}

#[cfg(windows)]
fn pick_schematic_file(initial_dir: &Path) -> Result<Option<PathBuf>, String> {
    use core::ffi::c_void;

    #[repr(C)]
    struct OpenFileNameW {
        l_struct_size: u32,
        hwnd_owner: *mut c_void,
        h_instance: *mut c_void,
        lpstr_filter: *const u16,
        lpstr_custom_filter: *mut u16,
        n_max_cust_filter: u32,
        n_filter_index: u32,
        lpstr_file: *mut u16,
        n_max_file: u32,
        lpstr_file_title: *mut u16,
        n_max_file_title: u32,
        lpstr_initial_dir: *const u16,
        lpstr_title: *const u16,
        flags: u32,
        n_file_offset: u16,
        n_file_extension: u16,
        lpstr_def_ext: *const u16,
        l_cust_data: isize,
        lpfn_hook: *const c_void,
        lp_template_name: *const u16,
        pv_reserved: *mut c_void,
        dw_reserved: u32,
        flags_ex: u32,
    }

    #[link(name = "comdlg32")]
    extern "system" {
        fn GetOpenFileNameW(ofn: *mut OpenFileNameW) -> i32;
    }

    #[link(name = "user32")]
    extern "system" {
        fn GetForegroundWindow() -> *mut c_void;
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
    }

    const OFN_HIDEREADONLY: u32 = 0x0000_0004;
    const OFN_NOCHANGEDIR: u32 = 0x0000_0008;
    const OFN_PATHMUSTEXIST: u32 = 0x0000_0800;
    const OFN_FILEMUSTEXIST: u32 = 0x0000_1000;
    const OFN_EXPLORER: u32 = 0x0008_0000;

    let filter: Vec<u16> =
        "Schematics (*.litematic;*.schem)\0*.litematic;*.schem\0All files (*.*)\0*.*\0\0"
            .encode_utf16()
            .collect();
    let title = wide::with_nul("Select schematic");
    let def_ext = wide::with_nul("litematic");
    let initial = wide::path_with_nul(initial_dir);
    let mut file_buf = vec![0u16; 32_768];
    let mut ofn = OpenFileNameW {
        l_struct_size: std::mem::size_of::<OpenFileNameW>() as u32,
        hwnd_owner: unsafe { GetForegroundWindow() },
        h_instance: std::ptr::null_mut(),
        lpstr_filter: filter.as_ptr(),
        lpstr_custom_filter: std::ptr::null_mut(),
        n_max_cust_filter: 0,
        n_filter_index: 1,
        lpstr_file: file_buf.as_mut_ptr(),
        n_max_file: file_buf.len() as u32,
        lpstr_file_title: std::ptr::null_mut(),
        n_max_file_title: 0,
        lpstr_initial_dir: if initial_dir.is_dir() {
            initial.as_ptr()
        } else {
            std::ptr::null()
        },
        lpstr_title: title.as_ptr(),
        flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_HIDEREADONLY,
        n_file_offset: 0,
        n_file_extension: 0,
        lpstr_def_ext: def_ext.as_ptr(),
        l_cust_data: 0,
        lpfn_hook: std::ptr::null(),
        lp_template_name: std::ptr::null(),
        pv_reserved: std::ptr::null_mut(),
        dw_reserved: 0,
        flags_ex: 0,
    };
    // Shell-styled common dialogs may use COM; initialize it on this worker
    // thread (apartment-threaded, as the shell expects).
    let com = unsafe { CoInitializeEx(std::ptr::null_mut(), 0x2) };
    let ok = unsafe { GetOpenFileNameW(&mut ofn) };
    if com >= 0 {
        unsafe { CoUninitialize() };
    }
    if ok == 0 {
        return Ok(None);
    }
    let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
    if len == 0 {
        return Ok(None);
    }
    Ok(Some(PathBuf::from(wide::from_wide_nul(&file_buf[..len]))))
}

#[cfg(target_os = "macos")]
fn pick_schematic_file(_initial_dir: &Path) -> Result<Option<PathBuf>, String> {
    use std::process::Command;
    let output = Command::new("osascript")
        .args([
            "-e",
            r#"POSIX path of (choose file with prompt "Select schematic" of type {"litematic", "schem"})"#,
        ])
        .output()
        .map_err(|e| format!("file dialog unavailable: {e}"))?;
    if !output.status.success() {
        return Ok(None);
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        Ok(None)
    } else {
        Ok(Some(PathBuf::from(text)))
    }
}

#[cfg(all(unix, not(any(target_os = "macos", target_os = "ios"))))]
fn pick_schematic_file(initial_dir: &Path) -> Result<Option<PathBuf>, String> {
    use std::process::Command;
    let initial = initial_dir.display().to_string();
    let zenity = Command::new("zenity")
        .args([
            "--file-selection",
            "--title=Select schematic",
            &format!("--filename={initial}/"),
            "--file-filter=Schematics | *.litematic *.schem",
            "--file-filter=All files | *",
        ])
        .output();
    if let Ok(output) = zenity {
        if !output.status.success() {
            return Ok(None);
        }
        let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
        return Ok(if text.is_empty() {
            None
        } else {
            Some(PathBuf::from(text))
        });
    }
    let kdialog = Command::new("kdialog")
        .args([
            "--getopenfilename",
            &initial,
            "*.litematic *.schem|Schematics",
        ])
        .output();
    match kdialog {
        Ok(output) if output.status.success() => {
            let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
            Ok(if text.is_empty() {
                None
            } else {
                Some(PathBuf::from(text))
            })
        }
        Ok(_) => Ok(None),
        Err(e) => Err(format!("file dialog unavailable (install zenity or kdialog): {e}")),
    }
}

#[cfg(not(any(windows, unix)))]
fn pick_schematic_file(_initial_dir: &Path) -> Result<Option<PathBuf>, String> {
    Err("file dialog is not supported on this platform".into())
}

pub(crate) static DIALOG_OPEN: AtomicBool = AtomicBool::new(false);
pub(crate) static DIALOG_RESULT: Mutex<Option<Result<Option<PathBuf>, String>>> = Mutex::new(None);

#[cfg(target_os = "ios")]
pub fn start_pick_dialog(initial_dir: PathBuf) -> bool {
    if DIALOG_OPEN.swap(true, Ordering::SeqCst) {
        return false;
    }
    if let Err(error) = crate::ios_files::present(&initial_dir) {
        if let Ok(mut slot) = DIALOG_RESULT.lock() {
            *slot = Some(Err(error));
        }
        DIALOG_OPEN.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

/// Start the system file dialog on a worker thread. Returns false when one is
/// already open.
#[cfg(not(target_os = "ios"))]
pub fn start_pick_dialog(initial_dir: PathBuf) -> bool {
    if DIALOG_OPEN.swap(true, Ordering::SeqCst) {
        return false;
    }
    let spawned = std::thread::Builder::new()
        .name("rustematica-schema-dialog".into())
        .spawn(move || {
            let result = pick_schematic_file(&initial_dir);
            if let Ok(mut slot) = DIALOG_RESULT.lock() {
                *slot = Some(result);
            }
            DIALOG_OPEN.store(false, Ordering::SeqCst);
        });
    if let Err(error) = spawned {
        if let Ok(mut slot) = DIALOG_RESULT.lock() {
            *slot = Some(Err(format!("could not open dialog: {error}")));
        }
        DIALOG_OPEN.store(false, Ordering::SeqCst);
        return false;
    }
    true
}

/// Result of the file dialog, if it finished since the last call.
pub fn take_pick_result() -> Option<Result<Option<PathBuf>, String>> {
    DIALOG_RESULT.lock().ok().and_then(|mut slot| slot.take())
}

/// Where the picker starts: the user's Downloads folder when it exists,
/// otherwise the schemas folder.
pub fn dialog_initial_dir(schemas_dir: &Path) -> PathBuf {
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let downloads = Path::new(&profile).join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
    }
    if let Ok(home) = std::env::var("HOME") {
        let downloads = Path::new(&home).join("Downloads");
        if downloads.is_dir() {
            return downloads;
        }
    }
    schemas_dir.to_path_buf()
}

/// Present Files at the schemas folder on iOS.
#[cfg(target_os = "ios")]
pub fn open_folder(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|error| format!("create folder: {error}"))?;
    if start_pick_dialog(path.to_path_buf()) {
        Ok(())
    } else {
        Err("the Files picker is already open or could not be presented".into())
    }
}

#[cfg(not(target_os = "ios"))]
/// Open `path` in the desktop's file manager, creating it first when missing.
pub fn open_folder(path: &Path) -> Result<(), String> {
    std::fs::create_dir_all(path).map_err(|e| format!("create folder: {e}"))?;
    let mut command;
    #[cfg(windows)]
    {
        command = std::process::Command::new("explorer.exe");
        command.arg(path);
    }
    #[cfg(target_os = "macos")]
    {
        command = std::process::Command::new("open");
        command.arg(path);
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        command = std::process::Command::new("xdg-open");
        command.arg(path);
    }
    #[cfg(not(any(windows, unix)))]
    {
        return Err("opening folders is not supported on this platform".into());
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("launch file manager: {e}"))
}

fn same_file_contents(a: &Path, b: &Path) -> bool {
    use std::io::Read;
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else {
        return false;
    };
    if ma.len() != mb.len() || !ma.is_file() || !mb.is_file() {
        return false;
    }
    let (Ok(mut fa), Ok(mut fb)) = (std::fs::File::open(a), std::fs::File::open(b)) else {
        return false;
    };
    let mut ba = [0u8; 64 * 1024];
    let mut bb = [0u8; 64 * 1024];
    loop {
        let na = match fa.read(&mut ba) {
            Ok(n) => n,
            Err(_) => return false,
        };
        let nb = match fb.read(&mut bb) {
            Ok(n) => n,
            Err(_) => return false,
        };
        if na != nb {
            return false;
        }
        if na == 0 {
            return true;
        }
        if ba[..na] != bb[..nb] {
            return false;
        }
    }
}

/// Copy `source` into `schemas_dir`, never overwriting an existing file: an
/// identical file counts as already present, a different file with the same
/// name gets a ` (2)` style suffix.
pub fn import_schema_file(source: &Path, schemas_dir: &Path) -> Result<ImportOutcome, String> {
    let meta = std::fs::metadata(source)
        .map_err(|e| format!("cannot read '{}': {e}", source.display()))?;
    if !meta.is_file() {
        return Err(format!("'{}' is not a file", source.display()));
    }
    let extension = source
        .extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.to_ascii_lowercase())
        .unwrap_or_default();
    if extension != "litematic" && extension != "schem" {
        return Err("unsupported file type: choose a .litematic or .schem file".into());
    }
    let Some(source_name) = source.file_name() else {
        return Err("selected file has no name".into());
    };
    let source_name_text = source_name.to_string_lossy().to_string();
    std::fs::create_dir_all(schemas_dir).map_err(|e| format!("create schemas folder: {e}"))?;

    if let (Ok(src_path), Ok(dst_dir)) = (
        std::fs::canonicalize(source),
        std::fs::canonicalize(schemas_dir),
    ) {
        if src_path.parent() == Some(dst_dir.as_path()) {
            return Ok(ImportOutcome::AlreadyPresent {
                file_name: source_name_text,
            });
        }
    }

    let mut dest = schemas_dir.join(source_name);
    if dest.exists() {
        if same_file_contents(source, &dest) {
            return Ok(ImportOutcome::AlreadyPresent {
                file_name: source_name_text,
            });
        }
        let stem = source
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| source_name_text.clone());
        let ext = source
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("litematic");
        let mut chosen = None;
        for index in 2..10_000u32 {
            let candidate_name = format!("{stem} ({index}).{ext}");
            let candidate = schemas_dir.join(&candidate_name);
            if !candidate.exists() {
                chosen = Some((candidate, candidate_name));
                break;
            }
            if same_file_contents(source, &candidate) {
                return Ok(ImportOutcome::AlreadyPresent {
                    file_name: candidate_name,
                });
            }
        }
        let Some((candidate, _)) = chosen else {
            return Err("too many files with the same name in the schemas folder".into());
        };
        dest = candidate;
    }

    std::fs::copy(source, &dest).map_err(|e| {
        let _ = std::fs::remove_file(&dest);
        format!("copy failed: {e}")
    })?;
    let file_name = dest
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .unwrap_or(source_name_text);
    Ok(ImportOutcome::Imported { dest, file_name })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "rustematica_import_{tag}_{}_{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn import_copies_into_schemas_folder() {
        let root = temp_dir("copy");
        let src_dir = root.join("downloads");
        let schemas = root.join("schemas");
        std::fs::create_dir_all(&src_dir).unwrap();
        let src = src_dir.join("house.litematic");
        std::fs::write(&src, b"schema-bytes").unwrap();
        let outcome = import_schema_file(&src, &schemas).unwrap();
        match outcome {
            ImportOutcome::Imported { dest, file_name } => {
                assert_eq!(file_name, "house.litematic");
                assert_eq!(dest, schemas.join("house.litematic"));
                assert_eq!(std::fs::read(&dest).unwrap(), b"schema-bytes");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        // Same file again: already present, no duplicate.
        assert_eq!(
            import_schema_file(&src, &schemas).unwrap(),
            ImportOutcome::AlreadyPresent {
                file_name: "house.litematic".into()
            }
        );
        // Selecting the copy already in the schemas folder: already present.
        assert_eq!(
            import_schema_file(&schemas.join("house.litematic"), &schemas).unwrap(),
            ImportOutcome::AlreadyPresent {
                file_name: "house.litematic".into()
            }
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn import_never_overwrites_a_different_file() {
        let root = temp_dir("collision");
        let downloads = root.join("downloads");
        let schemas = root.join("schemas");
        std::fs::create_dir_all(&downloads).unwrap();
        std::fs::create_dir_all(&schemas).unwrap();
        std::fs::write(schemas.join("house.litematic"), b"old").unwrap();
        let src = downloads.join("house.litematic");
        std::fs::write(&src, b"new").unwrap();
        let outcome = import_schema_file(&src, &schemas).unwrap();
        match outcome {
            ImportOutcome::Imported { dest, file_name } => {
                assert_eq!(file_name, "house (2).litematic");
                assert_eq!(dest, schemas.join("house (2).litematic"));
                assert_eq!(std::fs::read(&dest).unwrap(), b"new");
            }
            other => panic!("unexpected outcome: {other:?}"),
        }
        assert_eq!(
            std::fs::read(schemas.join("house.litematic")).unwrap(),
            b"old"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn import_rejects_other_file_types() {
        let root = temp_dir("reject");
        std::fs::create_dir_all(&root).unwrap();
        let src = root.join("notes.txt");
        std::fs::write(&src, b"text").unwrap();
        assert!(import_schema_file(&src, &root.join("schemas")).is_err());
        let _ = std::fs::remove_dir_all(&root);
    }
}
