//! 비밀 하나를 운영체제 보관함에만 둔다: Windows 자격 증명 관리자(일반 자격 증명) · 맥 로그인 키체인.
//! 웹 계정 PC 열쇠(webacct)가 쓴다. 설정 파일 · 로그에는 열쇠를 쓰지 않는다 (사관님 결정 — 설치판은 보관함에만).
//! 보관함이 없는 곳(리눅스 · 브라우저)은 저장하지 않고 오류를 돌려준다 (평문 대신 쓰지 않음).

/// 보관함 이름 (자료 폴더마다 다르게 — 점검 실행 `--data <임시>` 이 실제 로그인을 건드리지 않게)
pub fn target_for(data_dir: &std::path::Path) -> String {
    use sha2::{Digest, Sha256};
    let h = Sha256::digest(format!("wp-webacct\u{0}{}", data_dir.to_string_lossy()).as_bytes());
    let tag: String = h[..6].iter().map(|b| format!("{b:02x}")).collect();
    format!("WorshipPresenter/web-account/{tag}")
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, GetLastError};
    use windows_sys::Win32::Security::Credentials::{CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW, CredFree, CredReadW, CredWriteW};

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    pub fn set(target: &str, secret: &str) -> Result<(), String> {
        let t = wide(target);
        let user = wide("WorshipPresenter");
        let blob = secret.as_bytes();
        let mut c: CREDENTIALW = unsafe { std::mem::zeroed() };
        c.Type = CRED_TYPE_GENERIC;
        c.TargetName = t.as_ptr() as *mut u16;
        c.UserName = user.as_ptr() as *mut u16;
        c.CredentialBlobSize = blob.len() as u32;
        c.CredentialBlob = blob.as_ptr() as *mut u8;
        c.Persist = CRED_PERSIST_LOCAL_MACHINE; // 이 PC · 이 Windows 사용자만 (로밍 안 함)
        let ok = unsafe { CredWriteW(&c, 0) };
        if ok == 0 { Err(format!("Windows 자격 증명에 넣지 못함 ({})", unsafe { GetLastError() })) } else { Ok(()) }
    }

    pub fn get(target: &str) -> Result<Option<String>, String> {
        let t = wide(target);
        let mut p: *mut CREDENTIALW = std::ptr::null_mut();
        let ok = unsafe { CredReadW(t.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) };
        if ok == 0 {
            let e = unsafe { GetLastError() };
            return if e == ERROR_NOT_FOUND { Ok(None) } else { Err(format!("Windows 자격 증명을 읽지 못함 ({e})")) };
        }
        let out = unsafe {
            let c = &*p;
            let bytes = std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec();
            CredFree(p as *const core::ffi::c_void);
            bytes
        };
        String::from_utf8(out).map(Some).map_err(|_| "자격 증명 모양이 이상함".into())
    }

    pub fn delete(target: &str) -> Result<(), String> {
        let t = wide(target);
        let ok = unsafe { CredDeleteW(t.as_ptr(), CRED_TYPE_GENERIC, 0) };
        if ok == 0 && unsafe { GetLastError() } != ERROR_NOT_FOUND { Err("Windows 자격 증명을 지우지 못함".into()) } else { Ok(()) }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    // dpapi.rs 와 같은 길: /usr/bin/security 를 표준 입력(-i)으로 — 비밀이 명령줄(ps)에 보이지 않게
    use std::io::Write;
    use std::process::{Command, Stdio};
    const SERVICE: &str = "WorshipPresenter-web-account";
    fn acct(target: &str) -> String {
        target.rsplit('/').next().unwrap_or("default").to_string()
    }
    fn hex(d: &[u8]) -> String {
        d.iter().map(|b| format!("{b:02x}")).collect()
    }
    pub fn set(target: &str, secret: &str) -> Result<(), String> {
        let mut ch = Command::new("/usr/bin/security").arg("-i").stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().map_err(|e| e.to_string())?;
        // -X: 16진 — 비밀에 빈칸 · 따옴표가 있어도 그대로
        let ok = ch.stdin.take().is_some_and(|mut s| writeln!(s, "add-generic-password -U -s {SERVICE} -a {} -X {}", acct(target), hex(secret.as_bytes())).is_ok());
        if ok && ch.wait().is_ok_and(|st| st.success()) { Ok(()) } else { Err("맥 키체인에 넣지 못함".into()) }
    }
    pub fn get(target: &str) -> Result<Option<String>, String> {
        let out = Command::new("/usr/bin/security").args(["find-generic-password", "-s", SERVICE, "-a", &acct(target), "-w"]).stderr(Stdio::null()).output().map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Ok(None);
        }
        Ok(Some(String::from_utf8_lossy(&out.stdout).trim_end_matches(['\r', '\n']).to_string()))
    }
    pub fn delete(target: &str) -> Result<(), String> {
        let _ = Command::new("/usr/bin/security").args(["delete-generic-password", "-s", SERVICE, "-a", &acct(target)]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "macos")))]
mod imp {
    pub fn set(_t: &str, _s: &str) -> Result<(), String> {
        Err("이 운영체제에는 비밀 보관함이 없어 웹 계정 로그인을 쓸 수 없습니다.".into())
    }
    pub fn get(_t: &str) -> Result<Option<String>, String> {
        Ok(None)
    }
    pub fn delete(_t: &str) -> Result<(), String> {
        Ok(())
    }
}

pub fn set(target: &str, secret: &str) -> Result<(), String> {
    imp::set(target, secret)
}
pub fn get(target: &str) -> Result<Option<String>, String> {
    imp::get(target)
}
pub fn delete(target: &str) -> Result<(), String> {
    imp::delete(target)
}

#[cfg(all(test, windows))]
mod tests {
    #[test]
    fn windows_credential_roundtrip() {
        let t = format!("WorshipPresenter/web-account/test-{}", std::process::id());
        assert_eq!(super::get(&t).unwrap(), None);
        super::set(&t, "wpd1_AAAAAAAAAA_secret").unwrap();
        assert_eq!(super::get(&t).unwrap().as_deref(), Some("wpd1_AAAAAAAAAA_secret"));
        super::set(&t, "바뀐 값").unwrap();
        assert_eq!(super::get(&t).unwrap().as_deref(), Some("바뀐 값"));
        super::delete(&t).unwrap();
        assert_eq!(super::get(&t).unwrap(), None);
        super::delete(&t).unwrap(); // 없는 것을 지워도 괜찮다
    }

    #[test]
    fn target_differs_per_data_dir() {
        let a = super::target_for(std::path::Path::new("C:/a"));
        assert_ne!(a, super::target_for(std::path::Path::new("C:/b")));
        assert!(a.starts_with("WorshipPresenter/web-account/"));
    }
}
