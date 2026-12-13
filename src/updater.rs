use serde::Deserialize;
use std::path::{Path, PathBuf};

const RELEASES_LATEST_URL: &str =
    "https://api.github.com/repos/moeyui1/wireless-battery-monitor/releases/latest";
const EXPECTED_EXE_ASSET: &str = "wireless-battery-monitor.exe";
const EXPECTED_SHA256_ASSET: &str = "SHA256SUMS.txt";

#[derive(Debug, Clone)]
pub struct ReleaseInfo {
    pub tag_name: String,
    pub html_url: String,
    pub exe_download_url: Option<String>,
    pub sha256_url: Option<String>,
    pub notes_preview: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApplyOutcome {
    Restarting,
    OpenedReleasePage,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    html_url: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
}

pub fn check_latest_release() -> Result<Option<ReleaseInfo>, String> {
    let bytes = http::get_https(RELEASES_LATEST_URL, 1024 * 1024, true)?;
    let release: GhRelease =
        serde_json::from_slice(&bytes).map_err(|err| format!("parse release json: {err}"))?;
    if release.draft || release.prerelease {
        return Ok(None);
    }
    let current = env!("CARGO_PKG_VERSION");
    if !is_newer(&release.tag_name, current) {
        return Ok(None);
    }

    let exe_download_url = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(EXPECTED_EXE_ASSET))
        .map(|asset| asset.browser_download_url.clone());
    let sha256_url = release
        .assets
        .iter()
        .find(|asset| asset.name.eq_ignore_ascii_case(EXPECTED_SHA256_ASSET))
        .map(|asset| asset.browser_download_url.clone());

    let notes_preview = summarize_notes(release.body.as_deref().unwrap_or(""));

    Ok(Some(ReleaseInfo {
        tag_name: release.tag_name,
        html_url: release.html_url,
        exe_download_url,
        sha256_url,
        notes_preview,
    }))
}

pub fn apply_update(release: &ReleaseInfo) -> Result<ApplyOutcome, String> {
    let Some(download_url) = &release.exe_download_url else {
        open_url(&release.html_url);
        return Ok(ApplyOutcome::OpenedReleasePage);
    };

    let current_exe = std::env::current_exe().map_err(|err| err.to_string())?;
    let parent = current_exe
        .parent()
        .ok_or_else(|| "cannot resolve executable directory".to_string())?;

    if !is_dir_writable(parent) {
        open_url(&release.html_url);
        return Ok(ApplyOutcome::OpenedReleasePage);
    }

    let exe_bytes = http::get_https(download_url, 20 * 1024 * 1024, false)?;
    if exe_bytes.len() < 64 * 1024 || &exe_bytes[..2] != b"MZ" {
        return Err("downloaded file is not a valid Windows executable".to_string());
    }

    if let Some(sha_url) = &release.sha256_url {
        let sha_bytes = http::get_https(sha_url, 64 * 1024, false)?;
        let sha_text = String::from_utf8_lossy(&sha_bytes);
        if let Some(expected) = parse_expected_sha256(&sha_text, EXPECTED_EXE_ASSET) {
            let actual = sha256_hex(&exe_bytes);
            if !actual.eq_ignore_ascii_case(&expected) {
                return Err(format!(
                    "SHA-256 mismatch (expected {expected}, got {actual})"
                ));
            }
        }
    }

    let new_path = sibling_path(&current_exe, "new");
    let old_path = sibling_path(&current_exe, "old");
    std::fs::write(&new_path, &exe_bytes).map_err(|err| format!("write staged exe: {err}"))?;

    if let Err(err) = replace_and_spawn(&current_exe, &new_path, &old_path) {
        let _ = std::fs::remove_file(&new_path);
        return Err(err);
    }
    Ok(ApplyOutcome::Restarting)
}

pub fn cleanup_old_binary_if_present() {
    let Ok(current_exe) = std::env::current_exe() else {
        return;
    };
    let old_path = sibling_path(&current_exe, "old");
    if !old_path.exists() {
        return;
    }
    std::thread::spawn(move || {
        for _ in 0..12 {
            if std::fs::remove_file(&old_path).is_ok() || !old_path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(150));
        }
    });
}

fn sibling_path(exe: &Path, suffix: &str) -> PathBuf {
    let mut os = exe.as_os_str().to_os_string();
    os.push(".");
    os.push(suffix);
    PathBuf::from(os)
}

fn is_dir_writable(dir: &Path) -> bool {
    let probe = dir.join(format!(".wbm-write-test-{}", std::process::id()));
    match std::fs::write(&probe, b"ok") {
        Ok(()) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

fn summarize_notes(body: &str) -> String {
    let lines: Vec<&str> = body
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with("<!--"))
        .take(5)
        .collect();
    let joined = lines.join("\n");
    if joined.chars().count() > 260 {
        let head: String = joined.chars().take(257).collect();
        format!("{head}…")
    } else {
        joined
    }
}

pub fn parse_semver(version: &str) -> Option<(u32, u32, u32)> {
    let trimmed = version.trim().trim_start_matches(['v', 'V']);
    let core = trimmed.split(['-', '+']).next()?;
    let mut parts = core.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next().unwrap_or("0").parse().ok()?;
    let patch = parts.next().unwrap_or("0").parse().ok()?;
    Some((major, minor, patch))
}

pub fn is_newer(remote_tag: &str, current_version: &str) -> bool {
    match (parse_semver(remote_tag), parse_semver(current_version)) {
        (Some(remote), Some(current)) => remote > current,
        _ => false,
    }
}

pub fn parse_expected_sha256(sums: &str, filename: &str) -> Option<String> {
    for line in sums.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut parts = trimmed.split_whitespace();
        let hash = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        if name.eq_ignore_ascii_case(filename)
            && hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

pub fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while (msg.len() % 64) != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in msg.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for (idx, &word) in chunk.as_chunks::<4>().0.iter().enumerate() {
            w[idx] = u32::from_be_bytes(word);
        }
        for idx in 16..64 {
            let s0 =
                w[idx - 15].rotate_right(7) ^ w[idx - 15].rotate_right(18) ^ (w[idx - 15] >> 3);
            let s1 = w[idx - 2].rotate_right(17) ^ w[idx - 2].rotate_right(19) ^ (w[idx - 2] >> 10);
            w[idx] = w[idx - 16]
                .wrapping_add(s0)
                .wrapping_add(w[idx - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for idx in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[idx])
                .wrapping_add(w[idx]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

#[cfg(windows)]
fn replace_and_spawn(current_exe: &Path, new_path: &Path, old_path: &Path) -> Result<(), String> {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Storage::FileSystem::{MoveFileExW, MOVEFILE_REPLACE_EXISTING};

    let to_wide = |path: &Path| -> Vec<u16> {
        OsStr::new(path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    };

    let cur_w = to_wide(current_exe);
    let new_w = to_wide(new_path);
    let old_w = to_wide(old_path);

    unsafe {
        if MoveFileExW(cur_w.as_ptr(), old_w.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 {
            return Err(format!("rename running exe failed ({})", GetLastError()));
        }
        if MoveFileExW(new_w.as_ptr(), cur_w.as_ptr(), MOVEFILE_REPLACE_EXISTING) == 0 {
            let err = GetLastError();
            let _ = MoveFileExW(old_w.as_ptr(), cur_w.as_ptr(), MOVEFILE_REPLACE_EXISTING);
            return Err(format!("promote new exe failed ({err})"));
        }
    }

    std::process::Command::new(current_exe)
        .arg("--cleanup-old")
        .spawn()
        .map_err(|err| format!("spawn updated exe failed: {err}"))?;
    Ok(())
}

#[cfg(not(windows))]
fn replace_and_spawn(
    _current_exe: &Path,
    _new_path: &Path,
    _old_path: &Path,
) -> Result<(), String> {
    Err("self-update is only supported on Windows".to_string())
}

#[cfg(windows)]
pub fn open_url(url: &str) {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let op: Vec<u16> = OsStr::new("open").encode_wide().chain(Some(0)).collect();
    let target: Vec<u16> = OsStr::new(url).encode_wide().chain(Some(0)).collect();
    unsafe {
        ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

#[cfg(not(windows))]
pub fn open_url(_url: &str) {}

#[cfg(windows)]
mod http {
    use std::ffi::{c_void, OsStr};
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest, WinHttpQueryHeaders,
        WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
        WinHttpSetTimeouts, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_FLAG_SECURE, WINHTTP_OPTION_REDIRECT_POLICY,
        WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE,
    };

    struct HInternet(*mut c_void);
    impl Drop for HInternet {
        fn drop(&mut self) {
            unsafe {
                if !self.0.is_null() {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn to_wide(value: &str) -> Vec<u16> {
        OsStr::new(value)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect()
    }

    fn split_https_url(url: &str) -> Result<(&str, u16, &str), String> {
        let rest = url
            .strip_prefix("https://")
            .ok_or_else(|| "only https:// URLs are permitted".to_string())?;
        let (authority, path) = match rest.find('/') {
            Some(idx) => (&rest[..idx], &rest[idx..]),
            None => (rest, "/"),
        };
        let (host, port) = match authority.rsplit_once(':') {
            Some((h, p)) => (
                h,
                p.parse::<u16>()
                    .map_err(|_| "invalid port in URL".to_string())?,
            ),
            None => (authority, INTERNET_DEFAULT_HTTPS_PORT),
        };
        if host.is_empty() {
            return Err("empty host in URL".to_string());
        }
        Ok((host, port, path))
    }

    pub fn get_https(url: &str, max_bytes: usize, github_api: bool) -> Result<Vec<u8>, String> {
        let (host, port, path) = split_https_url(url)?;
        let agent = to_wide(&format!(
            "wireless-battery-monitor/{}",
            env!("CARGO_PKG_VERSION")
        ));
        let host_w = to_wide(host);
        let verb_w = to_wide("GET");
        let path_w = to_wide(path);
        let headers_w = if github_api {
            Some(to_wide(
                "Accept: application/vnd.github+json\r\nX-GitHub-Api-Version: 2022-11-28\r\n",
            ))
        } else {
            None
        };

        unsafe {
            let session = HInternet(WinHttpOpen(
                agent.as_ptr(),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                null(),
                null(),
                0,
            ));
            if session.0.is_null() {
                return Err(format!("WinHttpOpen failed ({})", GetLastError()));
            }
            WinHttpSetTimeouts(session.0, 5000, 8000, 10000, 20000);

            let connect = HInternet(WinHttpConnect(session.0, host_w.as_ptr(), port, 0));
            if connect.0.is_null() {
                return Err(format!("WinHttpConnect failed ({})", GetLastError()));
            }

            let request = HInternet(WinHttpOpenRequest(
                connect.0,
                verb_w.as_ptr(),
                path_w.as_ptr(),
                null(),
                null(),
                null(),
                WINHTTP_FLAG_SECURE,
            ));
            if request.0.is_null() {
                return Err(format!("WinHttpOpenRequest failed ({})", GetLastError()));
            }

            let redirect_policy = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            WinHttpSetOption(
                request.0,
                WINHTTP_OPTION_REDIRECT_POLICY,
                (&redirect_policy as *const u32) as *const c_void,
                size_of::<u32>() as u32,
            );

            let (hdr_ptr, hdr_len) = match &headers_w {
                Some(w) => (w.as_ptr(), (w.len() - 1) as u32),
                None => (null(), 0),
            };
            if WinHttpSendRequest(request.0, hdr_ptr, hdr_len, null(), 0, 0, 0) == 0 {
                return Err(format!("WinHttpSendRequest failed ({})", GetLastError()));
            }
            if WinHttpReceiveResponse(request.0, null_mut()) == 0 {
                return Err(format!(
                    "WinHttpReceiveResponse failed ({})",
                    GetLastError()
                ));
            }

            let mut status_code = 0u32;
            let mut status_len = size_of::<u32>() as u32;
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                null(),
                (&mut status_code as *mut u32) as *mut c_void,
                &mut status_len,
                null_mut(),
            ) == 0
            {
                return Err(format!("WinHttpQueryHeaders failed ({})", GetLastError()));
            }
            if status_code != 200 {
                return Err(format!("HTTP {status_code}"));
            }

            let mut out = Vec::new();
            let mut chunk = [0u8; 16384];
            loop {
                let mut read = 0u32;
                if WinHttpReadData(
                    request.0,
                    chunk.as_mut_ptr() as *mut c_void,
                    chunk.len() as u32,
                    &mut read,
                ) == 0
                {
                    return Err(format!("WinHttpReadData failed ({})", GetLastError()));
                }
                if read == 0 {
                    break;
                }
                if out.len() + read as usize > max_bytes {
                    return Err("response exceeds size limit".to_string());
                }
                out.extend_from_slice(&chunk[..read as usize]);
            }
            Ok(out)
        }
    }
}

#[cfg(not(windows))]
mod http {
    pub fn get_https(_url: &str, _max_bytes: usize, _github_api: bool) -> Result<Vec<u8>, String> {
        Err("WinHTTP is only supported on Windows".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_prefixes_and_multidigit() {
        assert!(is_newer("v0.2.0", "0.1.0"));
        assert!(is_newer("v0.10.0", "0.2.0"));
        assert!(is_newer("1.0.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("v0.0.9", "0.1.0"));
    }

    #[test]
    fn sha256_matches_nist_vectors() {
        assert_eq!(
            sha256_hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
    }

    #[test]
    fn parses_sha256sums_manifest() {
        let sums = "A3F1B2C4D5E6F708192A3B4C5D6E7F8091A2B3C4D5E6F708192A3B4C5D6E7F80  wireless-battery-monitor.exe\n1111111111111111111111111111111111111111111111111111111111111111  other.zip\n";
        assert_eq!(
            parse_expected_sha256(sums, "wireless-battery-monitor.exe").as_deref(),
            Some("a3f1b2c4d5e6f708192a3b4c5d6e7f8091a2b3c4d5e6f708192a3b4c5d6e7f80")
        );
    }
}
