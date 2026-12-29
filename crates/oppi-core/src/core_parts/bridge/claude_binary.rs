//! Verify the selected client before giving it access to an account.
use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ClaudeCodeCheck {
    Ready,
    AnyBuddy,
    Approved,
    Review(ClaudeCodeReview),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClaudeCodeReview {
    path: PathBuf,
    sha256: String,
}

impl ClaudeCodeReview {
    pub fn warning(&self) -> String {
        let path = self.path.to_string_lossy();
        let path = path.strip_prefix(r"\\?\").unwrap_or(&path);
        format!(
            "Claude Code signature mismatch. This file can access your login and projects.\nOnly trust a change you recognize. This approval covers all profiles at this path and SHA-256.\n{path}\nSHA-256 {}",
            self.sha256
        )
    }

    fn record(&self) -> Value {
        json!({"path": self.path, "sha256": self.sha256})
    }

    pub fn approve(&self) -> Result<(), String> {
        // Recheck the selection while holding the same write/delete lock used at launch.
        let (_file, check) = inspect(&selected()?)?;
        if !matches!(check, ClaudeCodeCheck::Review(ref current) if current == self) {
            return Err("Claude Code changed during review. Run /login claude check again.".into());
        }
        accounts::set_claude_code_approval(self.record())
    }
}

pub fn forget_claude_code_approval() -> Result<(), String> {
    accounts::set_claude_code_approval(Value::Null)
}

fn selected() -> Result<PathBuf, String> {
    process::program(Client::Claude, None).map(|(path, _)| path)
}

/// Local inspection only. Never invoke the client to find its version or identity.
pub fn check_claude_code() -> Result<ClaudeCodeCheck, String> {
    inspect(&selected()?).map(|(_, check)| check)
}

pub(super) fn verify(path: &Path) -> Result<Option<fs::File>, String> {
    let (guard, check) = inspect(path)?;
    if matches!(check, ClaudeCodeCheck::Review(_)) {
        return Err("Claude Code signature mismatch (HashMismatch). Review this file with /login claude check in the interactive terminal. No client was started.".into());
    }
    Ok(guard)
}

const READ_ERROR: &str =
    "Could not read the selected Claude Code executable. No client was started.";

fn open_locked(path: &Path) -> std::io::Result<fs::File> {
    let mut options = fs::File::options();
    options.read(true);
    // Keep the checked file open through the last spawn. Allow reads, never writes or replacement.
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        use windows_sys::Win32::Storage::FileSystem::FILE_SHARE_READ;
        options.share_mode(FILE_SHARE_READ);
    }
    options.open(path)
}

fn digest(file: &mut fs::File) -> Result<String, String> {
    std::io::Seek::rewind(file).map_err(|_| READ_ERROR)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = [0; 32768];
    loop {
        let n = file.read(&mut buf).map_err(|_| READ_ERROR)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
    }
    std::io::Seek::rewind(file).map_err(|_| READ_ERROR)?;
    Ok(hash
        .finish()
        .as_ref()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect())
}

fn inspect(path: &Path) -> Result<(Option<fs::File>, ClaudeCodeCheck), String> {
    let pin = process::setting("OPPI_CLAUDE_CODE_SHA256");
    if !cfg!(windows) && pin.is_none() {
        return Ok((None, ClaudeCodeCheck::Ready));
    }
    let mut file = open_locked(path).map_err(|_| READ_ERROR)?;
    if let Some(expected) = &pin {
        let invalid = "OPPI_CLAUDE_CODE_SHA256 must match the selected Claude Code release. Check Anthropic's signed manifest.";
        let expected = expected.to_str().ok_or(invalid)?;
        if expected.len() != 64
            || !expected.bytes().all(|b| b.is_ascii_hexdigit())
            || !digest(&mut file)?.eq_ignore_ascii_case(expected)
        {
            return Err(invalid.into());
        }
    }
    #[cfg(windows)]
    if authenticode(path, &file, pin.is_some())? == Signature::Mismatch {
        if any_buddy(path, &mut file) {
            return Ok((Some(file), ClaudeCodeCheck::AnyBuddy));
        }
        if !path.to_str().is_some_and(|p| {
            !p.chars().any(|c| {
                c.is_control() || matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
            })
        }) {
            return Err("Cannot safely display the Claude Code path for review.".into());
        }
        let review = ClaudeCodeReview {
            path: path.to_owned(),
            sha256: digest(&mut file)?,
        };
        let check = if accounts::claude_code_approved(&review.record())? {
            ClaudeCodeCheck::Approved
        } else {
            ClaudeCodeCheck::Review(review)
        };
        return Ok((Some(file), check));
    }
    Ok((Some(file), ClaudeCodeCheck::Ready))
}

#[cfg(windows)]
#[derive(PartialEq, Eq)]
enum Signature {
    Anthropic,
    PinnedUnsigned,
    Mismatch,
}

#[cfg(windows)]
fn authenticode(path: &Path, file: &fs::File, pinned: bool) -> Result<Signature, String> {
    use std::os::windows::{ffi::OsStrExt, io::AsRawHandle};
    use windows_sys::Win32::{
        Foundation::{INVALID_HANDLE_VALUE, TRUST_E_BAD_DIGEST, TRUST_E_NOSIGNATURE},
        Security::{
            Cryptography::{CERT_NAME_ATTR_TYPE, CertGetNameStringW, szOID_ORGANIZATION_NAME},
            WinTrust::*,
        },
    };

    let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: wide.as_ptr(),
        hFile: file.as_raw_handle(),
        pgKnownSubject: std::ptr::null_mut(),
    };
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    let mut data = WINTRUST_DATA {
        cbStruct: size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        fdwRevocationChecks: WTD_REVOKE_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwStateAction: WTD_STATEACTION_VERIFY,
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        // SAFETY: Remaining fields are optional null pointers and zero-valued flags.
        ..unsafe { std::mem::zeroed() }
    };
    // SAFETY: The file, wide path and buffers outlive both calls. Borrow the leaf only
    // from a verified chain and release the provider state on every outcome.
    let (result, anthropic) = unsafe {
        let status = WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast());
        let mut org = [0u16; 128];
        let anthropic = status == 0
            && !data.hWVTStateData.is_null()
            && (|| {
                let provider = WTHelperProvDataFromStateData(data.hWVTStateData).as_mut()?;
                let signer = WTHelperGetProvSignerFromChain(provider, 0, 0, 0).as_mut()?;
                let leaf = WTHelperGetProvCertFromChain(signer, 0)
                    .as_ref()?
                    .pCert
                    .as_ref()?;
                let len = CertGetNameStringW(
                    leaf,
                    CERT_NAME_ATTR_TYPE,
                    0,
                    szOID_ORGANIZATION_NAME.cast(),
                    org.as_mut_ptr(),
                    org.len() as u32,
                );
                Some(
                    org.get(..len as usize)?
                        .iter()
                        .copied()
                        .eq("Anthropic, PBC\0".encode_utf16()),
                )
            })() == Some(true);
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrust(INVALID_HANDLE_VALUE, &mut action, (&raw mut data).cast());
        (status, anthropic)
    };
    match result {
        0 if anthropic => Ok(Signature::Anthropic),
        TRUST_E_NOSIGNATURE if pinned => Ok(Signature::PinnedUnsigned),
        TRUST_E_BAD_DIGEST => Ok(Signature::Mismatch),
        0 => Err("Claude Code signature has an unexpected publisher. Install the official Anthropic client before signing in.".into()),
        _ => Err(format!("Claude Code needs a valid Anthropic signature (Windows {result:#010x}). Check the client with Get-AuthenticodeSignature before signing in.")),
    }
}

// Any Buddy's documented replacement is fixed-width. Never trust a marker or a backup name alone.
#[cfg(windows)]
fn any_buddy(path: &Path, file: &mut fs::File) -> bool {
    let Some(home) = user_home_dir_for_auth().filter(|h| h.is_absolute()) else {
        return false;
    };
    let Ok(config) = process::read_settings(&home.join(".claude-code-any-buddy.json")) else {
        return false;
    };
    let Some(salt) = config["salt"].as_str() else {
        return false;
    };
    if config["appliedTo"]
        .as_str()
        .and_then(|p| fs::canonicalize(p).ok())
        .as_deref()
        != Some(path)
    {
        return false;
    }
    let Ok(size) = file.metadata().map(|m| m.len()) else {
        return false;
    };
    // Any Buddy keeps the first backup even after Claude Code updates.
    let releases = home.join(".local/share/claude/versions");
    let installed = fs::read_dir(releases)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .bytes()
                .all(|c| c.is_ascii_digit() || c == b'.')
        })
        .map(|entry| entry.path());
    std::iter::once(path.with_extension("exe.anybuddy-bak"))
        .chain(installed)
        .filter(|p| {
            p.symlink_metadata()
                .is_ok_and(|m| m.is_file() && m.len() == size && !crate::checkpoints::link(&m))
        })
        .any(|candidate| {
            let Ok(mut original) = open_locked(&candidate) else {
                return false;
            };
            matches!(
                authenticode(&candidate, &original, false),
                Ok(Signature::Anthropic)
            ) && only_buddy_change(&mut original, file, salt.as_bytes()).unwrap_or(false)
        })
}

#[cfg(any(windows, test))]
fn only_buddy_change(
    original: &mut (impl Read + std::io::Seek),
    selected: &mut (impl Read + std::io::Seek),
    salt: &[u8],
) -> std::io::Result<bool> {
    use std::io::SeekFrom;
    const STOCK: &[u8; 15] = b"friend-2026-401";
    if salt.len() != STOCK.len()
        || !salt
            .iter()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return Ok(false);
    }
    let Some(prefix) = STOCK.iter().zip(salt).position(|(a, b)| a != b) else {
        return Ok(false);
    };
    let size = original.seek(SeekFrom::End(0))?;
    if selected.seek(SeekFrom::End(0))? != size {
        return Ok(false);
    }
    let mut a = vec![0; 65536];
    let mut b = vec![0; a.len()];
    let mut offset = 0;
    let mut last_end = 0;
    original.rewind()?;
    selected.rewind()?;
    while offset < size {
        let n = (size - offset).min(a.len() as u64) as usize;
        original.read_exact(&mut a[..n])?;
        selected.read_exact(&mut b[..n])?;
        if a[..n] == b[..n] {
            offset += n as u64;
            continue;
        }
        // A match may straddle two buffers or share a prefix with the original.
        let at = a[..n]
            .iter()
            .zip(&b[..n])
            .position(|(x, y)| x != y)
            .unwrap();
        let Some(start) = (offset + at as u64).checked_sub(prefix as u64) else {
            return Ok(false);
        };
        if start < last_end {
            return Ok(false);
        }
        original.seek(SeekFrom::Start(start))?;
        selected.seek(SeekFrom::Start(start))?;
        original.read_exact(&mut a[..STOCK.len()])?;
        selected.read_exact(&mut b[..salt.len()])?;
        if &a[..STOCK.len()] != STOCK || &b[..salt.len()] != salt {
            return Ok(false);
        }
        offset = start + STOCK.len() as u64;
        last_end = offset;
    }
    Ok(last_end != 0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn buddy_requires_the_exact_saved_change_and_an_identical_rest_of_file() {
        let original = b"friend-2026-401";
        let pet = b"fri9_abcD-12345";
        for start in [0, 64, 65531, 65534, 65536] {
            let mut stock = vec![0; start];
            stock.extend(original);
            stock.extend(b"/after/");
            stock.extend(original);
            let mut patched = stock.clone();
            patched[start..start + 15].copy_from_slice(pet);
            patched[start + 22..].copy_from_slice(pet);
            let check = |bytes: &[u8], salt: &[u8]| {
                only_buddy_change(&mut Cursor::new(&stock), &mut Cursor::new(bytes), salt)
                    .unwrap_or(false)
            };
            assert!(check(&patched, pet));
            assert!(!check(&stock, pet));
            assert!(!check(&patched, original));
            assert!(!check(&patched, b"fri9_abcD-12346"));
            assert!(!check(&patched, b"bad"));
            assert!(!check(&patched[..patched.len() - 1], pet));
            patched.push(0);
            assert!(!check(&patched, pet));
            patched.pop();
            patched[start + 16] ^= 1;
            assert!(!check(&patched, pet));
            patched[start + 16] ^= 1;
            patched[start + 1] = b'"';
            assert!(!check(&patched, b"f\"i9_abcD-12345"));
        }
    }
}
