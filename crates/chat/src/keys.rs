//! Keeps the keys of AI services where the system keeps passwords, never in a
//! file of ours. Where that does not work, they last until the app closes.

use std::{collections::HashMap, sync::Mutex};

pub trait Keys: Send + Sync {
    fn get(&self, id: &str) -> Option<String>;
    /// False if the key is forgotten when the app closes.
    fn set(&self, id: &str, key: &str) -> bool;
    fn remove(&self, id: &str);
}

/// Forgets everything when the app closes.
#[derive(Default)]
pub struct Memory(Mutex<HashMap<String, String>>);

impl Memory {
    fn all(&self) -> std::sync::MutexGuard<'_, HashMap<String, String>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
}

impl Keys for Memory {
    fn get(&self, id: &str) -> Option<String> {
        self.all().get(id).cloned()
    }

    fn set(&self, id: &str, key: &str) -> bool {
        self.all().insert(id.into(), key.into());
        false
    }

    fn remove(&self, id: &str) {
        self.all().remove(id);
    }
}

/// The keychain of macOS, the credentials of Windows, the keyring of Linux.
#[derive(Default)]
pub struct System {
    // Also spares asking the system again for every message.
    here: Memory,
}

impl Keys for System {
    fn get(&self, id: &str) -> Option<String> {
        let key = self.here.get(id).or_else(|| system::get(NAME, id)).or_else(|| system::get(OLD_NAME, id))?;
        self.here.set(id, &key);
        Some(key)
    }

    fn set(&self, id: &str, key: &str) -> bool {
        self.here.set(id, key);
        system::remove(NAME, id);
        system::remove(OLD_NAME, id);
        system::set(id, key)
    }

    fn remove(&self, id: &str) {
        self.here.remove(id);
        system::remove(NAME, id);
        system::remove(OLD_NAME, id);
    }
}

const NAME: &str = "Lichtpult";
/// Until 0.2.0. Its keys are still found, and go when they are changed or removed.
const OLD_NAME: &str = "Lichtwerk";

#[cfg(target_os = "macos")]
mod system {
    use super::NAME;
    use std::{ffi::c_void, ptr::{null, null_mut}};

    #[link(name = "Security", kind = "framework")]
    extern "C" {
        fn SecKeychainAddGenericPassword(chain: *const c_void, service_len: u32, service: *const u8, account_len: u32, account: *const u8, len: u32, data: *const u8, item: *mut *mut c_void) -> i32;
        fn SecKeychainFindGenericPassword(chain: *const c_void, service_len: u32, service: *const u8, account_len: u32, account: *const u8, len: *mut u32, data: *mut *mut c_void, item: *mut *mut c_void) -> i32;
        fn SecKeychainItemFreeContent(attributes: *const c_void, data: *mut c_void) -> i32;
        fn SecKeychainItemDelete(item: *mut c_void) -> i32;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(thing: *const c_void);
    }

    pub fn get(app: &str, id: &str) -> Option<String> {
        let (mut len, mut data) = (0u32, null_mut());
        // SAFETY: the texts live through the call; the system fills `len` and `data`.
        let code = unsafe { SecKeychainFindGenericPassword(null(), app.len() as u32, app.as_ptr(), id.len() as u32, id.as_ptr(), &mut len, &mut data, null_mut()) };
        if code != 0 || data.is_null() {
            return None;
        }
        // SAFETY: `data` holds `len` bytes until it is freed here, once.
        unsafe {
            let key = std::slice::from_raw_parts(data as *const u8, len as usize).to_vec();
            SecKeychainItemFreeContent(null(), data);
            String::from_utf8(key).ok()
        }
    }

    pub fn set(id: &str, key: &str) -> bool {
        // SAFETY: the texts live through the call, and nothing is given back.
        unsafe { SecKeychainAddGenericPassword(null(), NAME.len() as u32, NAME.as_ptr(), id.len() as u32, id.as_ptr(), key.len() as u32, key.as_ptr(), null_mut()) == 0 }
    }

    pub fn remove(app: &str, id: &str) {
        let mut item = null_mut();
        // SAFETY: as above; `item` is ours to release if it was found.
        unsafe {
            if SecKeychainFindGenericPassword(null(), app.len() as u32, app.as_ptr(), id.len() as u32, id.as_ptr(), null_mut(), null_mut(), &mut item) == 0 && !item.is_null() {
                SecKeychainItemDelete(item);
                CFRelease(item);
            }
        }
    }
}

#[cfg(windows)]
mod system {
    use super::NAME;
    use std::{ffi::c_void, ptr::{null, null_mut}};

    #[repr(C)]
    struct Credential {
        flags: u32,
        kind: u32,
        target: *const u16,
        comment: *const u16,
        written: [u32; 2],
        size: u32,
        blob: *const u8,
        persist: u32,
        attribute_count: u32,
        attributes: *const c_void,
        alias: *const u16,
        user: *const u16,
    }

    const GENERIC: u32 = 1;
    const THIS_COMPUTER: u32 = 2;

    #[link(name = "advapi32")]
    extern "system" {
        fn CredWriteW(credential: *const Credential, flags: u32) -> i32;
        fn CredReadW(target: *const u16, kind: u32, flags: u32, credential: *mut *mut Credential) -> i32;
        fn CredDeleteW(target: *const u16, kind: u32, flags: u32) -> i32;
        fn CredFree(buffer: *const c_void);
    }

    fn target(app: &str, id: &str) -> Vec<u16> {
        format!("{app}/{id}").encode_utf16().chain([0]).collect()
    }

    pub fn get(app: &str, id: &str) -> Option<String> {
        let (name, mut found) = (target(app, id), null_mut::<Credential>());
        // SAFETY: `name` ends with a zero; a found credential is read before it is freed, once.
        unsafe {
            if CredReadW(name.as_ptr(), GENERIC, 0, &mut found) == 0 || found.is_null() {
                return None;
            }
            let c = &*found;
            let key = if c.blob.is_null() { vec![] } else { std::slice::from_raw_parts(c.blob, c.size as usize).to_vec() };
            CredFree(found as *const c_void);
            String::from_utf8(key).ok()
        }
    }

    pub fn set(id: &str, key: &str) -> bool {
        let (name, user) = (target(NAME, id), target(NAME, id));
        let c = Credential {
            flags: 0, kind: GENERIC, target: name.as_ptr(), comment: null(), written: [0; 2], size: key.len() as u32, blob: key.as_ptr(),
            persist: THIS_COMPUTER, attribute_count: 0, attributes: null(), alias: null(), user: user.as_ptr(),
        };
        // SAFETY: everything `c` points to lives through the call.
        unsafe { CredWriteW(&c, 0) != 0 }
    }

    pub fn remove(app: &str, id: &str) {
        let name = target(app, id);
        // SAFETY: `name` ends with a zero.
        unsafe { CredDeleteW(name.as_ptr(), GENERIC, 0) };
    }
}

/// `secret-tool` belongs to the keyring of GNOME, and also works with KDE's.
#[cfg(not(any(target_os = "macos", windows)))]
mod system {
    use super::NAME;
    use std::{io::Write, process::{Command, Stdio}};

    fn tool(what: &str, app: &str, id: &str) -> Command {
        let mut c = Command::new("secret-tool");
        c.arg(what);
        if what == "store" {
            c.arg(format!("--label={app} ({id})"));
        }
        c.args(["application", &app.to_lowercase(), "service", id]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        c
    }

    pub fn get(app: &str, id: &str) -> Option<String> {
        let out = tool("lookup", app, id).stdout(Stdio::piped()).output().ok().filter(|o| o.status.success())?;
        String::from_utf8(out.stdout).ok().filter(|k| !k.is_empty())
    }

    pub fn set(id: &str, key: &str) -> bool {
        // The key goes through a pipe, as others can see the words of a command.
        let Ok(mut child) = tool("store", NAME, id).stdin(Stdio::piped()).spawn() else { return false };
        let sent = child.stdin.take().is_some_and(|mut i| i.write_all(key.as_bytes()).is_ok());
        child.wait().is_ok_and(|s| s.success()) && sent
    }

    pub fn remove(app: &str, id: &str) {
        let _ = tool("clear", app, id).status();
    }
}

/// Uses the real place for passwords, so only when asked to.
#[cfg(test)]
#[test]
fn system_keeps_keys() {
    if std::env::var("LICHTPULT_KEYS").is_err() {
        return;
    }
    let id = format!("test-{}", uuid::Uuid::new_v4());
    assert!(System::default().set(&id, "one"));
    assert!(System::default().set(&id, "two"));
    assert_eq!(System::default().get(&id).as_deref(), Some("two"));
    System::default().remove(&id);
    assert_eq!(System::default().get(&id), None);
}
