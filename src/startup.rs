use crate::win::{wide, Handle};
use std::{io, os::windows::ffi::OsStrExt, ptr};

pub const ARG: &str = "--inicializacao";
const CURRENT_USER: Handle = -2147483647;
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const VALUE: &str = "StatsBar";
const FILE_NOT_FOUND: i32 = 2;

#[link(name = "advapi32")]
unsafe extern "system" {
    fn RegGetValueW(key: Handle, subkey: *const u16, name: *const u16, flags: u32,
        kind: *mut u32, data: *mut u8, size: *mut u32) -> i32;
    fn RegSetKeyValueW(key: Handle, subkey: *const u16, name: *const u16,
        kind: u32, data: *const u8, size: u32) -> i32;
    fn RegDeleteKeyValueW(key: Handle, subkey: *const u16, name: *const u16) -> i32;
}

pub fn enabled() -> io::Result<bool> {
    let mut size = 0;
    let status = unsafe {
        RegGetValueW(CURRENT_USER, wide(RUN_KEY).as_ptr(), wide(VALUE).as_ptr(),
            0xffff, ptr::null_mut(), ptr::null_mut(), &mut size)
    };
    match status {
        0 => Ok(true),
        FILE_NOT_FOUND => Ok(false),
        error => Err(io::Error::from_raw_os_error(error)),
    }
}

pub fn set_enabled(enabled: bool) -> io::Result<()> {
    let key = wide(RUN_KEY);
    let name = wide(VALUE);
    let status = if enabled {
        let exe = std::env::current_exe()?;
        let mut command = vec![u16::from(b'"')];
        command.extend(exe.as_os_str().encode_wide());
        command.extend(format!("\" {ARG}").encode_utf16());
        if command.len() >= 260 {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "Startup command too long"));
        }
        command.push(0);
        unsafe {
            RegSetKeyValueW(CURRENT_USER, key.as_ptr(), name.as_ptr(), 1,
                command.as_ptr().cast(), (command.len() * 2) as u32)
        }
    } else {
        let status = unsafe { RegDeleteKeyValueW(CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        if status == FILE_NOT_FOUND { return Ok(()); }
        status
    };
    if status == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(status)) }
}
