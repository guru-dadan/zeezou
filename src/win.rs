//! The few Windows calls that the standard library does not cover.

use std::os::windows::io::AsRawHandle;

use anyhow::{Result, bail};
use windows_sys::Win32::Foundation::{CloseHandle, HANDLE, HANDLE_FLAG_INHERIT, SetHandleInformation};
use windows_sys::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_LISTENER,
};
use windows_sys::Win32::Networking::WinSock::{AF_INET, AF_INET6};
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, IsProcessInJob, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation, SetInformationJobObject,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};

/// A Job Object that ends every process in it when this one exits, however it exits.
pub struct Job(HANDLE);

impl Job {
    /// Puts the current process in a new job. Processes started afterwards join it.
    pub fn enclose_self() -> Result<Job> {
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
            if ok == 0 || AssignProcessToJobObject(job, GetCurrentProcess()) == 0 {
                bail!("cannot set up the job object: {}", std::io::Error::last_os_error());
            }
            Ok(Job(job))
        }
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
