//! API keys in Windows Credential Manager, as generic credentials named
//! `Freefall:NAME` (`Freefall:OPENAI_API_KEY`). The app writes them, the
//! engine reads the one it needs. Nothing else in Credential Manager is ever
//! listed or read, no value is logged, and the memory a value passed through
//! here is wiped.

use windows::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredEnumerateW, CredFree, CredReadW};
use windows::core::{HSTRING, w};

const PREFIX: &str = "Freefall:";

/// The value saved under `name`. None: there is none, or it is empty or not text.
pub fn read(name: &str) -> Option<String> {
    let saved = Saved::open(name)?;
    text(saved.blob())
}

/// A key is saved under `name`.
pub fn exists(name: &str) -> bool {
    Saved::open(name).is_some_and(|s| !s.blob().is_empty())
}

/// The names of the saved keys, without `Freefall:`, in order. Never their values.
pub fn names() -> Vec<String> {
    let (mut list, mut count) = (std::ptr::null_mut::<*mut CREDENTIALW>(), 0u32);
    // SAFETY: valid out pointers. The list has `count` entries until CredFree;
    // Windows hands the values over with it, so they are wiped first.
    unsafe {
        if CredEnumerateW(w!("Freefall:*"), None, &mut count, &mut list).is_err() {
            return Vec::new(); // none saved
        }
        let mut names: Vec<String> = std::slice::from_raw_parts(list, count as usize)
            .iter()
            .filter_map(|c| {
                wipe((**c).CredentialBlob, (**c).CredentialBlobSize);
                let name = (**c).TargetName.to_string().ok()?;
                ((**c).Type == CRED_TYPE_GENERIC).then(|| name.strip_prefix(PREFIX).map(str::to_string))?
            })
            .collect();
        CredFree(list.cast());
        names.sort();
        names
    }
}

/// `Freefall:NAME` for a name that can be an environment variable's.
fn target(name: &str) -> Option<HSTRING> {
    let ok = !name.is_empty() && name.len() <= 128 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_');
    ok.then(|| HSTRING::from(format!("{PREFIX}{name}")))
}

/// One credential in Windows' own buffer, wiped and freed when dropped.
struct Saved(*mut CREDENTIALW);

impl Saved {
    fn open(name: &str) -> Option<Saved> {
        let mut found = std::ptr::null_mut();
        // SAFETY: valid out pointer; the buffer is owned by Saved.
        unsafe { CredReadW(&target(name)?, CRED_TYPE_GENERIC, None, &mut found) }.ok()?;
        (!found.is_null()).then_some(Saved(found))
    }

    fn blob(&self) -> &[u8] {
        // SAFETY: the buffer lives as long as self; the size is the blob's.
        unsafe {
            let c = &*self.0;
            match c.CredentialBlob.is_null() {
                true => &[],
                false => std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize),
            }
        }
    }
}

impl Drop for Saved {
    fn drop(&mut self) {
        // SAFETY: allocated by CredReadW, freed once.
        unsafe {
            wipe((*self.0).CredentialBlob, (*self.0).CredentialBlobSize);
            CredFree(self.0.cast());
        }
    }
}

/// Overwrite `size` bytes, also when nobody reads them again.
///
/// # Safety
/// `at` is null or valid for writing `size` bytes.
unsafe fn wipe(at: *mut u8, size: u32) {
    if !at.is_null() {
        for i in 0..size as usize {
            // SAFETY: inside the block the caller gave.
            unsafe { at.add(i).write_volatile(0) };
        }
    }
}

/// The app and `cmdkey` write UTF-16, other tools UTF-8. No text holds a zero
/// byte in UTF-8, and a key in UTF-16 always does.
fn text(blob: &[u8]) -> Option<String> {
    let mut value = if blob.contains(&0) {
        let mut units: Vec<u16> = blob.chunks_exact(2).map(|p| u16::from_le_bytes([p[0], p[1]])).collect();
        let value = String::from_utf16(&units);
        // SAFETY: the vector's own memory.
        unsafe { wipe(units.as_mut_ptr().cast(), units.len() as u32 * 2) };
        value.ok()?
    } else {
        String::from_utf8(blob.to_vec()).ok()?
    };
    let plain = value.trim_matches(|c: char| c == '\0' || c == '\u{feff}' || c.is_whitespace());
    if plain.len() < value.len() {
        let kept = plain.to_string();
        // SAFETY: the string's own memory; it is dropped right after.
        unsafe { wipe(value.as_mut_ptr(), value.len() as u32) };
        value = kept;
    }
    (!value.is_empty()).then_some(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::Security::Credentials::{CRED_PERSIST_SESSION, CredDeleteW, CredWriteW};
    use windows::core::PWSTR;

    const NAME: &str = "SELFTEST_KEY";

    fn save(blob: &mut [u8]) {
        let mut name: Vec<u16> = format!("{PREFIX}{NAME}").encode_utf16().chain([0]).collect();
        let credential = CREDENTIALW {
            Type: CRED_TYPE_GENERIC,
            TargetName: PWSTR(name.as_mut_ptr()),
            CredentialBlobSize: blob.len() as u32,
            CredentialBlob: blob.as_mut_ptr(),
            Persist: CRED_PERSIST_SESSION,
            ..Default::default()
        };
        // SAFETY: every pointer lives until the call returns.
        unsafe { CredWriteW(&credential, 0) }.unwrap();
    }

    /// Deletes the test's own credential, also when an assertion fails.
    struct Cleanup;
    impl Drop for Cleanup {
        fn drop(&mut self) {
            // SAFETY: names the test's own credential.
            let _ = unsafe { CredDeleteW(&target(NAME).unwrap(), CRED_TYPE_GENERIC, None) };
        }
    }

    #[test]
    fn a_key_is_read_back_however_it_was_written() {
        let cleanup = Cleanup;
        let utf16 = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
        for mut blob in [
            utf16("dummy-Value_1"),
            b"dummy-Value_1".to_vec(),
            utf16("dummy-Value_1\r\n\0"),
        ] {
            save(&mut blob);
            assert_eq!(read(NAME).as_deref(), Some("dummy-Value_1"));
            assert!(exists(NAME) && names().contains(&NAME.to_string()));
        }
        drop(cleanup);
        assert!(read(NAME).is_none() && !exists(NAME) && !names().contains(&NAME.to_string()));
    }

    #[test]
    fn only_text_under_a_plain_name_is_a_key() {
        assert_eq!(text(b""), None);
        assert_eq!(text(b" \r\n"), None);
        assert_eq!(text(&[0xFF, 0xFE, b'a', 0]).as_deref(), Some("a"), "a byte order mark");
        assert_eq!(text(&[0xC3, 0x28]), None, "neither");
        for name in ["", "*", "A*", "A:B", "A B", "..", "Ä"] {
            assert!(target(name).is_none(), "{name}");
        }
    }
}
