#![windows_subsystem = "windows"]

mod api;
mod discovery;
mod initiator;
mod ui;

use std::{os::windows::ffi::OsStrExt, ptr::null};
use windows_sys::Win32::UI::{
    Shell::{IsUserAnAdmin, ShellExecuteW},
    WindowsAndMessaging::SW_SHOWNORMAL,
};

fn main() {
    // Cargo builds still carry GPUI's asInvoker manifest until packaging.
    if unsafe { IsUserAnAdmin() } != 0 {
        ui::run();
        return;
    }
    if std::env::args_os().len() != 1 {
        return;
    }
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let path: Vec<_> = exe.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: only the current executable and a fixed retry marker are passed.
    unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            windows_sys::w!("runas"),
            path.as_ptr(),
            windows_sys::w!("--elevated"),
            null(),
            SW_SHOWNORMAL,
        );
    }
}
