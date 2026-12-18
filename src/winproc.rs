//! Finding and reading the League client process the way Blitz's native
//! helper module does it (resources/binaries/blitz_core.node, decompiled):
//!
//! * `find_process_id`     – Blitz `util::findProcessId` @ 0x180040be0:
//!   CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS) + Process32FirstW/NextW,
//!   exact (case-sensitive) exe-name comparison, first hit wins, -1 if none.
//! * `process_command_line` – Blitz `getProcessCommandLine` @ 0x180023080 →
//!   0x180023320: OpenProcess(0x410), NtQueryInformationProcess(class 0, 0x30 bytes),
//!   read PEB (0x2c8 bytes) → ProcessParameters at PEB+0x20, read 0x80 bytes →
//!   CommandLine.Length at +0x70, CommandLine.Buffer at +0x78, read Length bytes.
//! * `listening_port`      – Blitz @ 0x1800222b0: GetExtendedTcpTable(AF_INET,
//!   TCP_TABLE_OWNER_PID_LISTENER), first row owned by the PID → ntohs(localPort), else -1.

#![allow(non_snake_case, clippy::upper_case_acronyms)]

use std::ffi::c_void;

type HANDLE = *mut c_void;

#[repr(C)]
struct PROCESSENTRY32W {
    dwSize: u32,
    cntUsage: u32,
    th32ProcessID: u32,
    th32DefaultHeapID: usize,
    th32ModuleID: u32,
    cntThreads: u32,
    th32ParentProcessID: u32,
    pcPriClassBase: i32,
    dwFlags: u32,
    szExeFile: [u16; 260],
}

#[repr(C)]
#[derive(Default)]
struct PROCESS_BASIC_INFORMATION {
    exit_status: isize,
    peb_base_address: usize,
    affinity_mask: usize,
    base_priority: isize,
    unique_process_id: usize,
    inherited_from: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> HANDLE;
    fn Process32FirstW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> i32;
    fn Process32NextW(snap: HANDLE, entry: *mut PROCESSENTRY32W) -> i32;
    fn CloseHandle(h: HANDLE) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
    fn ReadProcessMemory(h: HANDLE, base: *const c_void, buf: *mut c_void, size: usize, read: *mut usize) -> i32;
    fn QueryFullProcessImageNameW(h: HANDLE, flags: u32, name: *mut u16, size: *mut u32) -> i32;
}

#[link(name = "ntdll")]
extern "system" {
    fn NtQueryInformationProcess(h: HANDLE, class: u32, info: *mut c_void, len: u32, ret: *mut u32) -> i32;
}

#[link(name = "iphlpapi")]
extern "system" {
    fn GetExtendedTcpTable(table: *mut c_void, size: *mut u32, order: i32, af: u32, class: u32, reserved: u32) -> u32;
}

const TH32CS_SNAPPROCESS: u32 = 2;
const INVALID_HANDLE: HANDLE = -1isize as HANDLE;
/// PROCESS_QUERY_INFORMATION | PROCESS_VM_READ (Blitz: OpenProcess(0x410, …))
const PROCESS_QUERY_VM_READ: u32 = 0x410;
const PROCESS_QUERY_LIMITED: u32 = 0x1000;
const AF_INET: u32 = 2;
const TCP_TABLE_OWNER_PID_LISTENER: u32 = 3;

/// First process whose exe name equals `name` exactly; Blitz returns -1 when none.
pub fn find_process_id(name: &str) -> Option<u32> {
    let want: Vec<u16> = name.encode_utf16().collect();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == INVALID_HANDLE || snap.is_null() {
            return None;
        }
        let mut e: PROCESSENTRY32W = std::mem::zeroed();
        e.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32; // 0x238 on x64, as in Blitz
        let mut ok = Process32FirstW(snap, &mut e);
        let mut found = None;
        while ok != 0 {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(260);
            if e.szExeFile[..len] == want[..] {
                found = Some(e.th32ProcessID);
                break;
            }
            ok = Process32NextW(snap, &mut e);
        }
        CloseHandle(snap);
        found
    }
}

/// Command line of a process, read from its PEB (empty → None).
pub fn process_command_line(pid: u32) -> Option<String> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_VM_READ, 0, pid);
        if h.is_null() {
            return None;
        }
        let result = (|| {
            let mut pbi = PROCESS_BASIC_INFORMATION::default();
            let st = NtQueryInformationProcess(h, 0, &mut pbi as *mut _ as *mut c_void, 0x30, std::ptr::null_mut());
            if st < 0 || pbi.peb_base_address == 0 {
                return None;
            }
            let mut peb = vec![0u8; 0x2c8];
            let mut read = 0usize;
            if ReadProcessMemory(h, pbi.peb_base_address as *const c_void, peb.as_mut_ptr() as *mut c_void, peb.len(), &mut read) == 0 {
                return None;
            }
            let params = usize::from_le_bytes(peb[0x20..0x28].try_into().ok()?);
            let mut pp = vec![0u8; 0x80];
            if ReadProcessMemory(h, params as *const c_void, pp.as_mut_ptr() as *mut c_void, pp.len(), &mut read) == 0 {
                return None;
            }
            let len = u16::from_le_bytes(pp[0x70..0x72].try_into().ok()?) as usize;
            let buf_ptr = usize::from_le_bytes(pp[0x78..0x80].try_into().ok()?);
            if len == 0 || buf_ptr == 0 {
                return None;
            }
            let mut wide = vec![0u16; len / 2];
            if ReadProcessMemory(h, buf_ptr as *const c_void, wide.as_mut_ptr() as *mut c_void, len, &mut read) == 0 {
                return None;
            }
            Some(String::from_utf16_lossy(&wide))
        })();
        CloseHandle(h);
        result
    }
}

/// Full path of a process' executable.
pub fn process_path(pid: u32) -> Option<std::path::PathBuf> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = vec![0u16; 1024];
        let mut size = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut size);
        CloseHandle(h);
        (ok != 0).then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..size as usize])))
    }
}

/// First IPv4 TCP port the process listens on (Blitz returns -1 when none).
pub fn listening_port(pid: u32) -> Option<u16> {
    unsafe {
        let mut size = 0u32;
        GetExtendedTcpTable(std::ptr::null_mut(), &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_LISTENER, 0);
        if size == 0 {
            return None;
        }
        let mut buf = vec![0u32; (size as usize).div_ceil(4) + 1];
        if GetExtendedTcpTable(buf.as_mut_ptr() as *mut c_void, &mut size, 0, AF_INET, TCP_TABLE_OWNER_PID_LISTENER, 0) != 0 {
            return None;
        }
        let n = (buf[0] as usize).min((buf.len() - 1) / 6);
        // rows: state, localAddr, localPort, remoteAddr, remotePort, owningPid (6 × u32)
        for i in 0..n {
            let row = &buf[1 + i * 6..1 + i * 6 + 6];
            if row[5] == pid {
                return Some(u16::from_be(row[2] as u16));
            }
        }
        None
    }
}

// ---------------------------------------------------------------------------
// Registry and drives (to find the League folder on any computer)

#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(key: isize, sub: *const u16, value: *const u16, flags: u32, ty: *mut u32, data: *mut c_void, len: *mut u32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDrives() -> u32;
    fn GetDriveTypeW(root: *const u16) -> u32;
}

/// A text value from the registry (`machine` = HKEY_LOCAL_MACHINE, else HKEY_CURRENT_USER).
pub fn reg_string(machine: bool, sub: &str, value: &str) -> Option<String> {
    let root: isize = if machine { 0x8000_0002u32 as i32 as isize } else { 0x8000_0001u32 as i32 as isize };
    let w = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let (sub, value) = (w(sub), w(value));
    let mut buf = vec![0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    const RRF_RT_REG_SZ: u32 = 0x2;
    let r = unsafe { RegGetValueW(root, sub.as_ptr(), value.as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) };
    if r != 0 {
        return None;
    }
    let n = (len as usize / 2).saturating_sub(1);
    let s = String::from_utf16_lossy(&buf[..n]);
    (!s.trim().is_empty()).then_some(s)
}

/// Letters of the local fixed drives (C, D, …) present on this computer.
pub fn fixed_drives() -> Vec<char> {
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i as u8) as char)
        .filter(|c| {
            let root: Vec<u16> = format!("{c}:\\").encode_utf16().chain(std::iter::once(0)).collect();
            unsafe { GetDriveTypeW(root.as_ptr()) == 3 } // DRIVE_FIXED
        })
        .collect()
}

#[repr(C)]
struct TIME_ZONE_INFORMATION {
    bias: i32,
    standard_name: [u16; 32],
    standard_date: [u16; 8],
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: [u16; 8],
    daylight_bias: i32,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetTimeZoneInformation(tzi: *mut TIME_ZONE_INFORMATION) -> u32;
}

/// Abstand der Ortszeit zu UTC in Minuten (z.B. +60 im Winter in Deutschland).
pub fn utc_offset_minutes() -> i32 {
    unsafe {
        let mut tzi: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let r = GetTimeZoneInformation(&mut tzi);
        if r == u32::MAX {
            return 0;
        }
        let extra = if r == 2 { tzi.daylight_bias } else { tzi.standard_bias };
        -(tzi.bias + extra)
    }
}

/// Titelleiste des Fensters in LUMAs Farben (Windows 11; ältere Versionen ignorieren es).
#[cfg(windows)]
pub fn color_title_bar(title: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, title: *const u16) -> isize;
        fn GetWindowThreadProcessId(hwnd: isize, pid: *mut u32) -> u32;
    }
    #[link(name = "dwmapi")]
    extern "system" {
        fn DwmSetWindowAttribute(hwnd: isize, attr: u32, value: *const u32, size: u32) -> i32;
    }
    let t: Vec<u16> = title.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let hwnd = FindWindowW(std::ptr::null(), t.as_ptr());
        let mut pid = 0;
        if hwnd == 0 || GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid != std::process::id() {
            return;
        }
        // 20 = dunkel, 35 = Leiste, 36 = Schrift, 34 = Rand (Farben als 0x00BBGGRR)
        for (attr, value) in [(20u32, 1u32), (35, 0x0011_0a07), (36, 0x00dc_c7ba), (34, 0x003f_2b20)] {
            DwmSetWindowAttribute(hwnd, attr, &value, 4);
        }
    }
}
