//! "Start with Windows" via the per-user Run key, respecting Task Manager's on/off switch
//! (`Explorer\StartupApproved\Run`).

use jackflip::logic::{run_command, run_points_to, startup_approved};
use windows::Win32::System::Registry::{
    HKEY_CURRENT_USER, REG_BINARY, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
    RegGetValueW, RegSetKeyValueW,
};
use windows::core::{HSTRING, PCWSTR, w};

const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");
const NAME: PCWSTR = w!("jackflip");

fn read_raw(
    key: PCWSTR,
    flags: windows::Win32::System::Registry::REG_ROUTINE_FLAGS,
) -> Option<Vec<u8>> {
    unsafe {
        let mut cb: u32 = 0;
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            NAME,
            flags,
            None,
            None,
            Some(&mut cb),
        )
        .ok()
        .ok()?;
        let mut buf = vec![0u8; cb as usize];
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            NAME,
            flags,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut cb),
        )
        .ok()
        .ok()?;
        buf.truncate(cb as usize);
        Some(buf)
    }
}

fn run_value() -> Option<String> {
    let bytes = read_raw(RUN, RRF_RT_REG_SZ)?;
    let (units, _) = bytes.as_chunks::<2>();
    let wide: Vec<u16> = units
        .iter()
        .map(|&c| u16::from_le_bytes(c))
        .take_while(|&u| u != 0)
        .collect();
    Some(String::from_utf16_lossy(&wide))
}

fn approved() -> bool {
    startup_approved(read_raw(APPROVED, RRF_RT_REG_BINARY).as_deref())
}

pub fn exe_path() -> Option<String> {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.to_str().map(str::to_owned))
}

pub fn is_enabled() -> bool {
    run_value().is_some() && approved()
}

fn write_run(exe: &str) -> bool {
    let data = HSTRING::from(run_command(exe));
    let bytes = (data.len() + 1) * 2;
    unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            RUN,
            NAME,
            REG_SZ.0,
            Some(data.as_ptr().cast()),
            bytes as u32,
        )
        .is_ok()
    }
}

/// Explicit "on" from the user. If Task Manager had it switched off, this is the user
/// switching it back on, so the approval flag is reset to enabled as well.
pub fn enable() -> bool {
    let Some(exe) = exe_path() else { return false };
    let ok = write_run(&exe);
    if ok && !approved() {
        let enabled: [u8; 12] = [0x02, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        unsafe {
            let _ = RegSetKeyValueW(
                HKEY_CURRENT_USER,
                APPROVED,
                NAME,
                REG_BINARY.0,
                Some(enabled.as_ptr().cast()),
                enabled.len() as u32,
            );
        }
    }
    ok
}

pub fn disable() {
    unsafe {
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME);
        let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME);
    }
}

/// If the exe was moved or a new version lives elsewhere, point the existing entry at it.
/// Never creates an entry and never touches Task Manager's on/off choice.
pub fn repair_path() {
    let (Some(cmd), Some(exe)) = (run_value(), exe_path()) else {
        return;
    };
    if !run_points_to(&cmd, &exe) {
        write_run(&exe);
    }
}
