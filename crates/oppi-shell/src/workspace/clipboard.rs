//! Text is never passed in command-line arguments. Image reads require an explicit gesture.
#[cfg(windows)]
pub(crate) fn image(limit: usize) -> Result<(Vec<u8>, bool), String> {
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW},
        Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        Ole::CF_DIB,
    };
    // SAFETY: The clipboard owns the handles. Copy only the locked allocation and close
    // before decoding so no other application has to wait on our image conversion.
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("Clipboard busy. Try Alt+V again.".into());
        }
        let png = RegisterClipboardFormatW(windows_sys::w!("PNG"));
        let mut handle = if png == 0 {
            std::ptr::null_mut()
        } else {
            GetClipboardData(png)
        };
        let dib = handle.is_null();
        if dib {
            handle = GetClipboardData(CF_DIB.into());
        }
        let result = if handle.is_null() {
            Err("No clipboard image. Copy a screenshot or use /attach <file>.".into())
        } else {
            let size = GlobalSize(handle);
            if size == 0 || size > limit {
                Err("Clipboard image is empty or over 48 MiB.".into())
            } else {
                let data = GlobalLock(handle);
                if data.is_null() {
                    Err("Cannot read this clipboard image. Try /attach <file>.".into())
                } else {
                    let bytes = std::slice::from_raw_parts(data.cast::<u8>(), size).to_vec();
                    GlobalUnlock(handle);
                    Ok((bytes, dib))
                }
            }
        };
        CloseClipboard();
        result
    }
}

#[cfg(not(windows))]
pub(crate) fn image(_: usize) -> Result<(Vec<u8>, bool), String> {
    Err("Use /attach <file> to add an image on this platform.".into())
}

pub(crate) fn copy(text: &str) -> Result<(), String> {
    if text.is_empty() || text.contains('\0') {
        return Err("Choose nonempty text without NUL characters.".into());
    }
    write(text)
}

#[cfg(windows)]
fn write(text: &str) -> Result<(), String> {
    use windows_sys::Win32::System::{
        DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
        Ole::CF_UNICODETEXT,
    };
    prepare(text, |owner, block| {
        // SAFETY: prepare keeps a live owner window and a movable allocation
        // until this callback returns. Only a successful transfer consumes it.
        unsafe {
            // Clipboard managers occasionally hold it for a few milliseconds.
            let mut opened = false;
            for delay in [0, 5, 15, 30, 50] {
                if delay != 0 {
                    std::thread::sleep(std::time::Duration::from_millis(delay));
                }
                if OpenClipboard(owner) != 0 {
                    opened = true;
                    break;
                }
            }
            if !opened {
                return false;
            }
            let sent =
                EmptyClipboard() != 0 && !SetClipboardData(CF_UNICODETEXT.into(), block).is_null();
            CloseClipboard();
            sent
        }
    })
}

/// The receiver owns the allocation precisely when it returns true.
#[cfg(windows)]
fn prepare(
    text: &str,
    transfer: impl FnOnce(
        windows_sys::Win32::Foundation::HWND,
        windows_sys::Win32::Foundation::HGLOBAL,
    ) -> bool,
) -> Result<(), String> {
    use std::ptr::{copy_nonoverlapping, null, null_mut};
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock},
        UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
    };

    let data: Vec<u16> = text
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    // SAFETY: allocate movable storage for all UTF-16 units including the terminator.
    // The invisible message-only window remains valid for the duration of the transfer.
    unsafe {
        let block = GlobalAlloc(GMEM_MOVEABLE, std::mem::size_of_val(data.as_slice()));
        if block.is_null() {
            return Err("Windows could not allocate clipboard memory.".into());
        }
        let dst = GlobalLock(block).cast::<u16>();
        if dst.is_null() {
            GlobalFree(block);
            return Err("Windows could not prepare the clipboard.".into());
        }
        copy_nonoverlapping(data.as_ptr(), dst, data.len());
        GlobalUnlock(block);
        let owner = CreateWindowExW(
            0,
            windows_sys::core::w!("STATIC"),
            null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null(),
        );
        let copied = !owner.is_null() && transfer(owner, block);
        if !owner.is_null() {
            DestroyWindow(owner);
        }
        if !copied {
            GlobalFree(block);
            return Err("Windows clipboard unavailable. Try again or use /export.".into());
        }
    }
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::*;
    use windows_sys::Win32::{
        Foundation::GlobalFree,
        System::Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        UI::WindowsAndMessaging::IsWindow,
    };

    #[test]
    fn windows_payload_has_a_live_owner_and_terminated_unicode_without_accessing_the_clipboard() {
        let mut saved = std::ptr::null_mut();
        prepare("Example 🧩\n  café\r\n", |owner, block| {
            // SAFETY: The fixture takes ownership, just like a successful transfer.
            assert_ne!(unsafe { IsWindow(owner) }, 0);
            saved = block;
            true
        })
        .unwrap();
        // SAFETY: This test exclusively owns the allocation and releases it after reading.
        unsafe {
            let size = GlobalSize(saved);
            let data = GlobalLock(saved).cast::<u16>();
            assert!(!data.is_null());
            let units = std::slice::from_raw_parts(data, size / 2);
            let end = units.iter().position(|v| *v == 0).unwrap();
            assert_eq!(
                String::from_utf16(&units[..end]).unwrap(),
                "Example 🧩\r\n  café\r\n"
            );
            GlobalUnlock(saved);
            assert!(GlobalFree(saved).is_null());
        }
        assert!(
            prepare("declined", |_, _| false)
                .unwrap_err()
                .contains("unavailable")
        );
        assert!(copy("").is_err());
        assert!(copy("a\0b").is_err());
    }
}

#[cfg(not(windows))]
fn write(text: &str) -> Result<(), String> {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let targets: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbcopy", &[])]
    } else {
        &[
            ("wl-copy", &[]),
            ("xclip", &["-selection", "clipboard"]),
            ("xsel", &["--clipboard", "--input"]),
        ]
    };
    for (name, args) in targets {
        let Ok(mut child) = Command::new(name)
            .args(*args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
        else {
            continue;
        };
        let sent = child
            .stdin
            .take()
            .is_some_and(|mut input| input.write_all(text.as_bytes()).is_ok());
        if child.wait().is_ok_and(|s| s.success()) && sent {
            return Ok(());
        }
    }
    Err("No working clipboard. Use /export or install a clipboard helper for this terminal.".into())
}
