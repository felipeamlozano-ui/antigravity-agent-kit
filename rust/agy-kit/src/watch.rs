use crate::hud;
use crate::util::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::Duration;

#[cfg(windows)]
fn acquire_singleton() -> Res<std::fs::File> {
    use std::io::Write;
    use std::os::windows::fs::OpenOptionsExt;
    let p = temp_dir().join("agy-watch.lock");
    let mut f = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .share_mode(0)
        .open(&p)
        .map_err(|_| KitError::Msg("agy-kit watch já está em execução".into()))?;
    let _ = write!(f, "{}", std::process::id());
    Ok(f)
}

#[cfg(windows)]
fn is_process_running(target: &str) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::System::Diagnostics::ToolHelp::{
        CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
    };

    let t_low = target.to_lowercase();
    let snap = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snap == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    let mut found = false;
    if unsafe { Process32FirstW(snap, &mut entry) } != 0 {
        loop {
            let len = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]).to_lowercase();
            if name == t_low {
                found = true;
                break;
            }
            if unsafe { Process32NextW(snap, &mut entry) } == 0 {
                break;
            }
        }
    }
    unsafe { CloseHandle(snap) };
    found
}

#[cfg(not(windows))]
fn is_process_running(_target: &str) -> bool {
    false
}

pub fn run(process_name: &str, port: u16) -> Res<()> {
    #[cfg(windows)]
    let _lock = acquire_singleton()?;

    let mut active = false;
    let mut stop_flag: Option<Arc<AtomicBool>> = None;
    let mut closed_flag: Option<Arc<AtomicBool>> = None;
    let mut srv_thread: Option<JoinHandle<()>> = None;

    loop {
        let running = is_process_running(process_name);
        if running && !active {
            let stop = Arc::new(AtomicBool::new(false));
            let closed = Arc::new(AtomicBool::new(false));
            let s2 = stop.clone();
            let c2 = closed.clone();
            srv_thread = Some(std::thread::spawn(move || {
                let _ = hud::serve(port, s2, c2);
            }));
            std::thread::sleep(Duration::from_millis(120));
            hud::open_app_window(port);
            stop_flag = Some(stop);
            closed_flag = Some(closed);
            active = true;
        } else if !running && active {
            if let Some(c) = closed_flag.take() {
                c.store(true, Ordering::Relaxed);
            }
            std::thread::sleep(Duration::from_secs(4));
            if let Some(s) = stop_flag.take() {
                s.store(true, Ordering::Relaxed);
            }
            if let Some(h) = srv_thread.take() {
                let _ = h.join();
            }
            active = false;
        }
        std::thread::sleep(Duration::from_millis(2500));
    }
}
