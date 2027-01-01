//! The few Windows calls that the standard library does not cover.

use std::fs::File;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command};

use anyhow::{Result, bail};
use windows_sys::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation, SetLastError,
    WAIT_OBJECT_0,
};
use windows_sys::Win32::Globalization::GetUserDefaultLocaleName;
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ, RegCloseKey,
    RegCreateKeyExW, RegDeleteKeyW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};
use windows_sys::Win32::System::Threading::{
    CREATE_NEW_CONSOLE, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CreateEventW, CreateMutexW, INFINITE, SetEvent,
    WaitForSingleObject,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, QueryFullProcessImageNameW,
};

/// The name of a program file: `php-cgi.exe` here, `php-cgi` on Linux and macOS.
pub fn exe(name: &str) -> String {
    format!("{name}.exe")
}

/// The PHP program that answers Nginx. PHP-FPM does not exist on Windows.
pub const PHP_SERVER: &str = "php-cgi";

/// The part of the names of release files that says which system and processor they are for.
pub const PLATFORM: &str = "windows-x86_64";

/// A program of ZeeZou runs without a console window.
pub fn hide_window(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NO_WINDOW)
}

/// The background process has no window and lives on after the program that started it ends.
pub fn background(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP)
}

/// A program with a console window of its own, such as a terminal for the person.
pub fn new_console(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NEW_CONSOLE)
}

/// A program that goes on after this one ends, in a group of its own.
pub fn new_group(command: &mut Command) -> &mut Command {
    command.creation_flags(CREATE_NEW_PROCESS_GROUP)
}

/// Windows has no signal that asks a program to stop.
pub fn ask_to_stop(_child: &Child) -> bool {
    false
}

/// Ends a service at once. Helpers that it started end too, by themselves or with the job.
pub fn end(child: &mut Child) {
    let _ = child.kill();
    let _ = child.wait();
}

/// Takes the lock on a file, or returns `None` when another process holds it. The file is opened without sharing.
pub fn lock_file(path: &Path) -> Option<File> {
    File::options().create(true).write(true).truncate(false).share_mode(0).open(path).ok()
}

/// A Job Object that ends every process in it when this one exits, however it exits.
pub struct Job(HANDLE);

impl Job {
    /// A new job that ends every process in it when the job is closed, however that happens.
    pub fn new() -> Result<Job> {
        unsafe {
            let job = CreateJobObjectW(std::ptr::null(), std::ptr::null());
            if job.is_null() {
                bail!("cannot create a job object: {}", std::io::Error::last_os_error());
            }
            let mut info: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = std::mem::zeroed();
            info.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
            let ok = SetInformationJobObject(
                job,
                JobObjectExtendedLimitInformation,
                (&raw const info).cast(),
                size_of_val(&info) as u32,
            );
            if ok == 0 {
                CloseHandle(job);
                bail!("cannot set up the job object: {}", std::io::Error::last_os_error());
            }
            Ok(Job(job))
        }
    }

    /// Puts the current process in a new job. Processes started afterwards join it.
    /// This is for a process that ends its own children when it ends: the background process of ZeeZou.
    pub fn enclose_self() -> Result<Job> {
        let job = Job::new()?;
        if unsafe { AssignProcessToJobObject(job.0, GetCurrentProcess()) } == 0 {
            bail!("cannot set up the job object: {}", std::io::Error::last_os_error());
        }
        Ok(job)
    }

    /// Puts a process that this one started in the job, and the processes that it starts later.
    pub fn assign(&self, child: &std::process::Child) -> Result<()> {
        use std::os::windows::io::AsRawHandle;
        if unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle().cast()) } == 0 {
            bail!("cannot put the process in the job object: {}", std::io::Error::last_os_error());
        }
        Ok(())
    }

    pub fn contains(&self, pid: u32) -> bool {
        unsafe {
            let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if process.is_null() {
                return false;
            }
            let mut inside = 0;
            let ok = IsProcessInJob(process, self.0, &mut inside);
            CloseHandle(process);
            ok != 0 && inside != 0
        }
    }
}

impl Drop for Job {
    /// Closing the job ends what is still in it.
    fn drop(&mut self) {
        unsafe { CloseHandle(self.0) };
    }
}

pub fn process_name(pid: u32) -> String {
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if process.is_null() {
            return "unknown program".into();
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(process);
        if ok == 0 {
            return "unknown program".into();
        }
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

fn tcp_table(family: u16) -> Vec<u32> {
    let mut size = 0u32;
    // u32 storage keeps the rows correctly aligned.
    let mut buf: Vec<u32> = Vec::new();
    for _ in 0..5 {
        let ptr = if buf.is_empty() { std::ptr::null_mut() } else { buf.as_mut_ptr().cast() };
        let code = unsafe { GetExtendedTcpTable(ptr, &mut size, 0, family as u32, TCP_TABLE_OWNER_PID_LISTENER, 0) };
        if code == 0 && !buf.is_empty() {
            return buf;
        }
        buf = vec![0u32; (size as usize).div_ceil(4) + 64];
        size = (buf.len() * 4) as u32;
    }
    Vec::new()
}

fn rows<T: Copy>(table: &[u32]) -> Vec<T> {
    let Some(&count) = table.first() else { return Vec::new() };
    let first = unsafe { table.as_ptr().add(1).cast::<T>() };
    (0..count as usize).map(|i| unsafe { first.add(i).read_unaligned() }).collect()
}

/// Every `(port, pid)` that listens on this computer, on any address.
pub fn listeners() -> Vec<(u16, u32)> {
    let port = |raw: u32| u16::from_be(raw as u16);
    let v4 = rows::<MIB_TCPROW_OWNER_PID>(&tcp_table(AF_INET));
    let v6 = rows::<MIB_TCP6ROW_OWNER_PID>(&tcp_table(AF_INET6));
    v4.iter()
        .map(|r| (port(r.dwLocalPort), r.dwOwningPid))
        .chain(v6.iter().map(|r| (port(r.dwLocalPort), r.dwOwningPid)))
        .collect()
}

/// The first port from `start` upward that nothing listens on and that is not in `avoid`.
pub fn free_port(start: u16, avoid: &[u16]) -> Option<u16> {
    let used: Vec<u16> = listeners().iter().map(|(port, _)| *port).collect();
    (start..=u16::MAX).find(|port| !used.contains(port) && !avoid.contains(port))
}

/// Holds the right to be the one ZeeZou of a folder. The handles live as long as the process.
pub struct Guard {
    event: usize,
}

pub enum Start {
    /// This process is the first. It keeps the guard.
    First(Guard),
    /// Another ZeeZou of this folder runs, and it was told to show its window.
    Running,
}

/// A name that is the same for every program that uses the same folder, and different for another folder.
pub fn instance_key(root: &Path) -> String {
    // FNV-1a over the path in lower case, because Windows paths do not care about case.
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in root.to_string_lossy().to_lowercase().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    format!("Zeezou-{hash:016x}")
}

/// Only one window of the app per folder. A second start tells the first to show itself, and ends.
pub fn single_instance(key: &str) -> Result<Start> {
    unsafe {
        // Both programs open the same named event, so no start is lost, whoever is first.
        let event = CreateEventW(std::ptr::null(), 0, 0, wide(&format!("Local\\{key}-show")).as_ptr());
        if event.is_null() {
            bail!("cannot create an event: {}", std::io::Error::last_os_error());
        }
        SetLastError(0);
        let mutex = CreateMutexW(std::ptr::null(), 0, wide(&format!("Local\\{key}")).as_ptr());
        if mutex.is_null() {
            bail!("cannot create a mutex: {}", std::io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            SetEvent(event);
            CloseHandle(mutex);
            CloseHandle(event);
            return Ok(Start::Running);
        }
        Ok(Start::First(Guard { event: event as usize }))
    }
}

impl Guard {
    /// Runs `wake` on another thread each time a second start asks this one to show itself.
    pub fn on_second_start(&self, wake: impl Fn() + Send + 'static) {
        let event = self.event;
        std::thread::spawn(move || {
            while unsafe { WaitForSingleObject(event as HANDLE, INFINITE) } == WAIT_OBJECT_0 {
                wake();
            }
        });
    }
}

/// Waits until the process ends, for at most `milliseconds`. A process that is not there counts as ended.
pub fn wait_for_exit(pid: u32, milliseconds: u32) -> bool {
    unsafe {
        let process = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if process.is_null() {
            return true;
        }
        let ended = WaitForSingleObject(process, milliseconds) == WAIT_OBJECT_0;
        CloseHandle(process);
        ended
    }
}

/// The language of the user in Windows, such as id-ID. Empty when it is not known.
pub fn system_language() -> String {
    // LOCALE_NAME_MAX_LENGTH is 85.
    let mut buffer = [0u16; 85];
    let length = unsafe { GetUserDefaultLocaleName(buffer.as_mut_ptr(), buffer.len() as i32) };
    if length <= 1 {
        return String::new();
    }
    String::from_utf16_lossy(&buffer[..length as usize - 1])
}

/// The key of the programs that start when the user signs in.
pub const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(Some(0)).collect()
}

fn os_error(code: u32) -> anyhow::Error {
    std::io::Error::from_raw_os_error(code as i32).into()
}

/// A text value under HKEY_CURRENT_USER, or `None` when there is none.
pub fn registry_get(subkey: &str, name: &str) -> Option<String> {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, wide(subkey).as_ptr(), 0, KEY_QUERY_VALUE, &mut key) != 0 {
            return None;
        }
        let name = wide(name);
        let (mut kind, mut size) = (0u32, 0u32);
        let found = RegQueryValueExW(key, name.as_ptr(), std::ptr::null(), &mut kind, std::ptr::null_mut(), &mut size);
        let mut text = None;
        if found == 0 && kind == REG_SZ && size >= 2 {
            let mut buffer = vec![0u16; (size as usize).div_ceil(2)];
            let mut length = (buffer.len() * 2) as u32;
            let read = RegQueryValueExW(
                key,
                name.as_ptr(),
                std::ptr::null(),
                &mut kind,
                buffer.as_mut_ptr().cast(),
                &mut length,
            );
            if read == 0 {
                text =
                    Some(String::from_utf16_lossy(&buffer[..length as usize / 2]).trim_end_matches('\0').to_string());
            }
        }
        RegCloseKey(key);
        text
    }
}

/// Sets a text value under HKEY_CURRENT_USER, and makes the key when it is missing. `None` removes the value.
pub fn registry_set(subkey: &str, name: &str, value: Option<&str>) -> Result<()> {
    unsafe {
        let mut key: HKEY = std::ptr::null_mut();
        let (subkey, name) = (wide(subkey), wide(name));
        let opened = match value {
            Some(_) => RegCreateKeyExW(
                HKEY_CURRENT_USER,
                subkey.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                std::ptr::null(),
                &mut key,
                std::ptr::null_mut(),
            ),
            None => RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_SET_VALUE, &mut key),
        };
        if opened != 0 {
            // A value that cannot be removed because its key is not there is already gone.
            return if value.is_none() { Ok(()) } else { Err(os_error(opened)) };
        }
        let code = match value {
            Some(text) => {
                let data = wide(text);
                RegSetValueExW(key, name.as_ptr(), 0, REG_SZ, data.as_ptr().cast(), (data.len() * 2) as u32)
            }
            None => match RegDeleteValueW(key, name.as_ptr()) {
                2 => 0, // ERROR_FILE_NOT_FOUND: there was no such value
                other => other,
            },
        };
        RegCloseKey(key);
        if code == 0 { Ok(()) } else { Err(os_error(code)) }
    }
}

/// Removes a key that has no keys under it.
pub fn registry_delete_key(subkey: &str) -> Result<()> {
    match unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, wide(subkey).as_ptr()) } {
        0 | 2 => Ok(()),
        code => Err(os_error(code)),
    }
}

/// Stops a background child from holding the caller's pipes open.
pub fn keep_std_handles_private() {
    for handle in
        [std::io::stdin().as_raw_handle(), std::io::stdout().as_raw_handle(), std::io::stderr().as_raw_handle()]
    {
        unsafe { SetHandleInformation(handle.cast(), HANDLE_FLAG_INHERIT, 0) };
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{Start, instance_key, single_instance};

    #[test]
    fn a_job_ends_its_process_and_leaves_the_caller_alone() {
        use std::os::windows::process::CommandExt;
        let mut child = std::process::Command::new("ping.exe")
            .args(["-n", "60", "127.0.0.1"])
            .creation_flags(0x0800_0000)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        let job = super::Job::new().unwrap();
        job.assign(&child).unwrap();
        assert!(job.contains(child.id()));
        assert!(!job.contains(std::process::id()), "this process must not be in the job");
        drop(job);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
        while child.try_wait().unwrap().is_none() && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        let ended = child.try_wait().unwrap().is_some();
        let _ = child.kill();
        assert!(ended, "closing the job must end the process in it");
    }

    /// Uses a key of its own, never the one that Windows reads at sign-in.
    #[test]
    fn a_text_value_can_be_written_read_and_removed() {
        let key = format!(r"Software\ZeezouTest\{}", std::process::id());
        assert_eq!(super::registry_get(&key, "Zeezou"), None);
        super::registry_set(&key, "Zeezou", Some(r#""C:\Program Files\Zeezou\zeezou.exe""#)).unwrap();
        assert_eq!(super::registry_get(&key, "Zeezou").as_deref(), Some(r#""C:\Program Files\Zeezou\zeezou.exe""#));
        super::registry_set(&key, "Zeezou", Some("changed")).unwrap();
        assert_eq!(super::registry_get(&key, "Zeezou").as_deref(), Some("changed"));
        super::registry_set(&key, "Zeezou", None).unwrap();
        assert_eq!(super::registry_get(&key, "Zeezou"), None);
        // Removing what is not there is no error.
        super::registry_set(&key, "Zeezou", None).unwrap();
        super::registry_set(r"Software\ZeezouTest\never-made", "x", None).unwrap();
        super::registry_delete_key(&key).unwrap();
        super::registry_delete_key(r"Software\ZeezouTest").unwrap();
        assert_eq!(super::registry_get(&key, "Zeezou"), None);
    }

    #[test]
    fn the_second_start_is_told_to_show_the_first() {
        use std::sync::mpsc::channel;
        let key = format!("ZeezouTest-{}", std::process::id());
        let Start::First(guard) = single_instance(&key).unwrap() else { panic!("the first start must be first") };
        let (tx, rx) = channel();
        guard.on_second_start(move || {
            let _ = tx.send(());
        });
        assert!(matches!(single_instance(&key).unwrap(), Start::Running));
        rx.recv_timeout(std::time::Duration::from_secs(5)).expect("the first start was not woken");
        // Another folder is another ZeeZou.
        let other = format!("ZeezouTest-{}-other", std::process::id());
        assert!(matches!(single_instance(&other).unwrap(), Start::First(_)));
    }

    #[test]
    fn a_folder_has_one_key_that_ignores_case() {
        let a = instance_key(Path::new(r"D:\Zeezou"));
        assert_eq!(a, instance_key(Path::new(r"d:\zeezou")));
        assert_ne!(a, instance_key(Path::new(r"D:\Other")));
        assert!(a.starts_with("Zeezou-") && a.len() == 7 + 16);
    }

    #[test]
    fn the_language_of_windows_is_a_locale_name() {
        let name = super::system_language();
        // Such as en-US or id-ID. A machine with no answer gives an empty text, which is also allowed.
        assert!(
            name.is_empty() || (name.len() >= 2 && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')),
            "{name}"
        );
    }

    #[test]
    fn finds_a_port_nobody_uses() {
        let port = super::free_port(40000, &[40000]).unwrap();
        assert!(port > 40000);
        assert!(!super::listeners().iter().any(|(p, _)| *p == port));
    }

    #[test]
    fn sees_own_listener() {
        let socket = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = socket.local_addr().unwrap().port();
        assert!(super::listeners().contains(&(port, std::process::id())));
    }
}
