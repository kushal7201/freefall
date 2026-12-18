//! What this computer is and has: the user's variables, folders, memory and
//! disk space, the version of Windows.

use std::ffi::OsString;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::ERROR_SUCCESS;
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetLogicalDrives};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_ROUTINE_FLAGS, RRF_RT_REG_DWORD, RRF_RT_REG_EXPAND_SZ,
    RRF_RT_REG_SZ, RegGetValueW,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::core::{HSTRING, PCWSTR};

/// A variable of this process, else of the user's environment in the registry:
/// what was set after the app started (a fresh Ollama puts itself on PATH) is
/// only there.
pub fn user_variable(name: &str) -> Option<OsString> {
    std::env::var_os(name)
        .filter(|v| !v.is_empty())
        .or_else(|| saved_variable(name))
}

/// The same, only from the registry.
pub fn saved_variable(name: &str) -> Option<OsString> {
    registry_text(HKEY_CURRENT_USER, "Environment", name)
}

/// A text value; Windows fills in the `%NAMES%` in it.
fn registry_text(root: HKEY, key: &str, name: &str) -> Option<OsString> {
    let bytes = registry(root, key, name, RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ)?;
    let wide: Vec<u16> = bytes
        .chunks(2)
        .map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)]))
        .collect();
    let end = wide.iter().position(|c| *c == 0).unwrap_or(wide.len());
    (end > 0).then(|| OsString::from_wide(&wide[..end]))
}

fn registry(root: HKEY, key: &str, name: &str, kinds: REG_ROUTINE_FLAGS) -> Option<Vec<u8>> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut size = 0u32;
    // SAFETY: both strings outlive the calls, and the second call writes at
    // most `size` bytes into a buffer of that size.
    unsafe {
        let asked = RegGetValueW(root, &key, &name, kinds, None, None, Some(&mut size));
        if asked != ERROR_SUCCESS || size == 0 || size > 1 << 20 {
            return None;
        }
        // Expanded, the text can be longer than Windows said at first.
        let mut value = vec![0u8; size as usize + 4096];
        size = value.len() as u32;
        let read = RegGetValueW(
            root,
            &key,
            &name,
            kinds,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        );
        if read != ERROR_SUCCESS {
            return None;
        }
        value.truncate(size as usize);
        Some(value)
    }
}

/// One folder for everything the app keeps, for tests (Log.cs reads it too).
fn test_folder() -> Option<PathBuf> {
    std::env::var_os("FREEFALL_APP_DATA")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

fn own_folder(variable: &str) -> PathBuf {
    test_folder().unwrap_or_else(|| {
        std::env::var_os(variable)
            .filter(|v| !v.is_empty())
            .map_or_else(std::env::temp_dir, PathBuf::from)
            .join("Freefall")
    })
}

/// `%LOCALAPPDATA%\Freefall`: logs and nothing a person would miss.
pub fn local_folder() -> PathBuf {
    own_folder("LOCALAPPDATA")
}

/// `%APPDATA%\Freefall`: settings, memory and history.
pub fn data_folder() -> PathBuf {
    own_folder("APPDATA")
}

/// The folder Python calls home.
pub fn home() -> PathBuf {
    std::env::var_os("USERPROFILE")
        .filter(|v| !v.is_empty())
        .map_or_else(std::env::temp_dir, PathBuf::from)
}

/// The disks that are built in: `C:\\`, `H:\\`. Never a network drive, whose
/// first answer can take half a minute, nor a stick that may be gone.
pub fn fixed_drives() -> Vec<PathBuf> {
    const DRIVE_FIXED: u32 = 3;
    // SAFETY: plain queries; the name outlives the call.
    let there = unsafe { GetLogicalDrives() };
    ('A'..='Z')
        .enumerate()
        .filter(|(i, _)| there >> i & 1 == 1)
        .map(|(_, letter)| format!("{letter}:\\"))
        .filter(|root| unsafe { GetDriveTypeW(&HSTRING::from(root.as_str())) } == DRIVE_FIXED)
        .map(PathBuf::from)
        .collect()
}

/// Bytes this user may still write where `folder` is or would be.
pub fn free_space(folder: &Path) -> Option<u64> {
    let there = folder.ancestors().find(|f| f.is_dir())?;
    let wide: Vec<u16> = there.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0u64;
    // SAFETY: a string with its zero, and a place for the answer.
    unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None) }.ok()?;
    Some(free)
}

/// (all, free) memory in bytes.
pub fn memory() -> Option<(u64, u64)> {
    let mut status = MEMORYSTATUSEX {
        dwLength: size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: a struct that says its own size.
    unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
    Some((status.ullTotalPhys, status.ullAvailPhys))
}

/// "Windows 10 Pro 22H2, build 19045.5737".
pub fn windows() -> String {
    const KEY: &str = "SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion";
    let text = |name| {
        registry_text(HKEY_LOCAL_MACHINE, KEY, name)
            .map(|v| v.to_string_lossy().into_owned())
            .unwrap_or_default()
    };
    let build = text("CurrentBuildNumber");
    let mut name = text("ProductName");
    // Windows 11 still calls itself Windows 10 there.
    if build.parse::<u32>().is_ok_and(|b| b >= 22000) {
        name = name.replace("Windows 10", "Windows 11");
    }
    let patch = registry(HKEY_LOCAL_MACHINE, KEY, "UBR", RRF_RT_REG_DWORD)
        .and_then(|b| b.try_into().ok())
        .map(|b| format!(".{}", u32::from_le_bytes(b)))
        .unwrap_or_default();
    format!("{name} {}, build {build}{patch}", text("DisplayVersion"))
}

/// "Intel(R) Core(TM) i3-6006U CPU @ 2.00GHz, 4 threads".
pub fn processor() -> String {
    let key = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0";
    let name = registry_text(HKEY_LOCAL_MACHINE, key, "ProcessorNameString");
    let name = name.map_or_else(|| "unknown".into(), |n| n.to_string_lossy().trim().to_string());
    let threads = std::thread::available_parallelism().map_or(0, |n| n.get());
    format!("{name}, {threads} threads")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_computer_has_a_name_memory_and_a_disk() {
        let (all, free) = memory().unwrap();
        assert!(all > 1 << 30 && free > 0 && free < all, "{free} of {all}");
        assert!(
            windows().starts_with("Windows ") && windows().contains("build "),
            "{}",
            windows()
        );
        assert!(processor().ends_with("threads"), "{}", processor());
        let temp = std::env::temp_dir();
        assert!(free_space(&temp).unwrap() > 0);
        assert_eq!(
            free_space(&temp.join("no").join("such")),
            free_space(&temp),
            "the folder it would be in"
        );
        assert_eq!(free_space(Path::new("Q:\\no\\such\\drive")), None);
    }

    #[test]
    fn variables_come_from_the_process_first_and_the_registry_fills_names_in() {
        assert!(user_variable("SystemRoot").is_some());
        assert_eq!(user_variable("FREEFALL_NO_SUCH_VARIABLE"), None);
        // On every Windows: REG_EXPAND_SZ "%SystemRoot%\\TEMP" for the system.
        let key = "SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment";
        let temp = registry_text(HKEY_LOCAL_MACHINE, key, "TEMP").unwrap();
        assert!(
            !temp.to_string_lossy().contains('%') && Path::new(&temp).is_absolute(),
            "{temp:?}"
        );
    }
}
