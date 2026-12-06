//! "Start with Windows" (spec 16.5) as a Task Scheduler logon task; the definition is in
//! `crate::startup_xml`.
//!
//! Registering a task that runs with the highest privileges needs an elevated process, which clip4
//! is. A `CLIP4_PROFILE` sandbox has no startup task: a task cannot carry the environment variable,
//! so it would start the real clip4.

use super::reg::Key;
use super::util::profile;
use crate::startup_xml::{run_entry_names, task_name, task_xml};
use windows::core::{Result, BSTR, HRESULT, PWSTR};
use windows::Win32::Foundation::{CloseHandle, LocalFree, ERROR_FILE_NOT_FOUND, HANDLE, HLOCAL};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED};
use windows::Win32::System::TaskScheduler::*;
use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
use windows::Win32::System::Variant::VARIANT;

/// Where versions before the task wrote their entry.
const RUN_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VALUE: &str = "clip4";
/// Task Manager's on/off switch for `Run` entries: the first byte is odd when switched off.
const APPROVED_PATH: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\StartupApproved\\Run";

/// True when this user's startup task exists and is enabled.
pub fn startup_enabled() -> bool {
    if profile().is_some() {
        return false;
    }
    let found = current_user_sid().and_then(|sid| with_root_folder(|root| task_enabled(root, &task_name(&sid))));
    found.unwrap_or_else(|e| {
        crate::log_warn!("startup task query failed: {e}");
        false
    })
}

/// Creates or removes the startup task. The error text is for the user.
pub fn set_startup(on: bool) -> std::result::Result<(), String> {
    if profile().is_some() {
        return if on { Err("Start with Windows is not available in a CLIP4_PROFILE sandbox.".into()) } else { Ok(()) };
    }
    let done = if on { register_current_exe() } else { current_user_sid().and_then(|sid| with_root_folder(|root| delete_task(root, &task_name(&sid)))) };
    match done {
        Ok(()) => {
            // The old entry never starts an elevated clip4; do not leave it behind.
            if let Some(k) = Key::open(RUN_PATH, true) {
                k.delete_value(RUN_VALUE);
            }
            Ok(())
        }
        Err(e) => {
            crate::log_err!("startup task could not be {}: {e}", if on { "created" } else { "removed" });
            Err(format!("Start with Windows could not be turned {}: {}", if on { "on" } else { "off" }, e.message()))
        }
    }
}

/// Turns the `Run` entry of an earlier version into the task. Only when it names this exe (see
/// [`run_entry_names`]) and was not switched off in Task Manager; otherwise it is left alone.
pub fn migrate_run_entry() {
    if profile().is_some() {
        return;
    }
    let Some(old) = Key::open(RUN_PATH, false).and_then(|k| k.string(RUN_VALUE)) else { return };
    let Ok(exe) = std::env::current_exe() else { return };
    if !run_entry_names(&old, &exe.to_string_lossy()) {
        crate::log_warn!("the Run entry names another clip4.exe; left as it is (tick Start with Windows to use this one)");
        return;
    }
    if Key::open(APPROVED_PATH, false).and_then(|k| k.first_byte(RUN_VALUE)).is_some_and(|b| b & 1 == 1) {
        return;
    }
    if set_startup(true).is_ok() {
        crate::log_info!("Start with Windows moved from the Run key to a scheduled task");
    }
}

fn register_current_exe() -> Result<()> {
    let exe = std::env::current_exe()?;
    let sid = current_user_sid()?;
    let xml = task_xml(&sid, &exe.to_string_lossy());
    with_root_folder(|root| register(root, &task_name(&sid), &xml, TASK_CREATE_OR_UPDATE.0))
}

// ---------------------------------------------------------------- Task Scheduler

/// Runs `f` on the Task Scheduler's root folder, on a thread of its own: the caller is the UI
/// thread, which has no COM apartment and must not pump messages here.
fn with_root_folder<T: Send>(f: impl FnOnce(&ITaskFolder) -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|s| {
        let worker = std::thread::Builder::new().name("startup-task".into()).spawn_scoped(s, move || {
            // SAFETY: balanced by CoUninitialize below on this same thread.
            unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.ok()?;
            let result = connect().and_then(|root| f(&root));
            // SAFETY: every interface obtained above has been released.
            unsafe { CoUninitialize() };
            result
        })?;
        worker.join().unwrap_or_else(|_| Err(windows::Win32::Foundation::E_FAIL.into()))
    })
}

fn connect() -> Result<ITaskFolder> {
    let empty = VARIANT::default();
    // SAFETY: standard Task Scheduler 2.0 connection to the local service as the current user.
    unsafe {
        let service: ITaskService = CoCreateInstance(&TaskScheduler, None, CLSCTX_INPROC_SERVER)?;
        service.Connect(&empty, &empty, &empty, &empty)?;
        service.GetFolder(&BSTR::from("\\"))
    }
}

fn register(root: &ITaskFolder, name: &str, xml: &str, flags: i32) -> Result<()> {
    let empty = VARIANT::default();
    // SAFETY: valid BSTRs and empty variants; the returned task is released at once.
    let r = unsafe { root.RegisterTask(&BSTR::from(name), &BSTR::from(xml), flags, &empty, &empty, TASK_LOGON_INTERACTIVE_TOKEN, &empty) };
    match r {
        Ok(_) => Ok(()),
        // TASK_VALIDATE_ONLY succeeds without handing back a task.
        Err(e) if e.code() == HRESULT(0) => Ok(()),
        Err(e) => Err(e),
    }
}

fn is_not_found(e: &windows::core::Error) -> bool {
    e.code() == ERROR_FILE_NOT_FOUND.to_hresult()
}

fn task_enabled(root: &ITaskFolder, name: &str) -> Result<bool> {
    // SAFETY: valid BSTR; calls on the returned live task.
    match unsafe { root.GetTask(&BSTR::from(name)) } {
        Ok(task) => Ok(unsafe { task.Enabled() }?.as_bool()),
        Err(e) if is_not_found(&e) => Ok(false),
        Err(e) => Err(e),
    }
}

/// Deleting a task that is not there succeeds.
fn delete_task(root: &ITaskFolder, name: &str) -> Result<()> {
    // SAFETY: valid BSTR.
    match unsafe { root.DeleteTask(&BSTR::from(name), 0) } {
        Err(e) if !is_not_found(&e) => Err(e),
        _ => Ok(()),
    }
}

/// The SID of the user clip4 runs as, in `S-1-...` form.
fn current_user_sid() -> Result<String> {
    // SAFETY: the token is closed on every path; the buffer is u64-aligned and sized by the first
    // call, and the SID string is freed with LocalFree as documented.
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token)?;
        let mut len = 0u32;
        let _ = GetTokenInformation(token, TokenUser, None, 0, &mut len);
        let mut buf = vec![0u64; (len as usize).div_ceil(8).max(std::mem::size_of::<TOKEN_USER>().div_ceil(8))];
        let got = GetTokenInformation(token, TokenUser, Some(buf.as_mut_ptr().cast()), (buf.len() * 8) as u32, &mut len);
        let _ = CloseHandle(token);
        got?;
        let user = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut text = PWSTR::null();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let sid = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        sid.map_err(|_| windows::Win32::Foundation::E_FAIL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn exe() -> String {
        std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Task Scheduler parses the definition and registers nothing.
    #[test]
    fn the_task_scheduler_accepts_the_definition() {
        let sid = current_user_sid().expect("sid");
        assert!(sid.starts_with("S-1-"), "{sid}");
        let xml = task_xml(&sid, &exe());
        with_root_folder(|root| register(root, "clip4 validation only", &xml, TASK_VALIDATE_ONLY.0)).expect("valid task XML");
        let broken = xml.replace("HighestAvailable", "NoSuchLevel");
        assert!(with_root_folder(|root| register(root, "clip4 validation only", &broken, TASK_VALIDATE_ONLY.0)).is_err());
    }

    #[test]
    fn a_missing_task_is_not_enabled_and_deleting_it_succeeds() {
        let name = format!("clip4 test absent {}", std::process::id());
        assert!(!with_root_folder(|root| task_enabled(root, &name)).expect("query"));
        with_root_folder(|root| delete_task(root, &name)).expect("delete");
    }

    /// Registers a real task under a test name and removes it again.
    #[test]
    #[ignore = "needs an elevated shell; creates and deletes a scheduled task"]
    fn a_task_can_be_created_found_and_removed() {
        let sid = current_user_sid().expect("sid");
        let name = format!("clip4 test {}", std::process::id());
        let xml = task_xml(&sid, &exe());
        with_root_folder(|root| register(root, &name, &xml, TASK_CREATE_OR_UPDATE.0)).expect("register (is the shell elevated?)");
        let enabled = with_root_folder(|root| task_enabled(root, &name));
        with_root_folder(|root| delete_task(root, &name)).expect("delete");
        assert!(enabled.expect("query"));
        assert!(!with_root_folder(|root| task_enabled(root, &name)).expect("query"));
    }
}
