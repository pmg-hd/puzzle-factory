//! What happened until the game ended, also when it ended badly.
//!
//! Everything goes through SDL's log: to logcat on Android, and on a PC to
//! `log.txt` in the save folder and to the console.

use sdl3::log::{Category, Priority};
use std::fs::File;
use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

static FILE: OnceLock<(Mutex<File>, Instant)> = OnceLock::new();

/// Folder for settings, progress and the log.
pub fn folder() -> Option<PathBuf> {
    sdl3::filesystem::get_pref_path("PuzzleFactory", "puzzle-factory").ok()
}

/// Forwards the `log` crate to SDL.
struct Bridge;

impl log::Log for Bridge {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        let own = metadata.target().starts_with("pf_") || metadata.target().starts_with("main");
        let most = if own {
            log::Level::Info
        } else {
            log::Level::Warn
        };
        metadata.level() <= most
    }

    fn log(&self, record: &log::Record) {
        if self.enabled(record.metadata()) {
            let text = match record.level() {
                log::Level::Error => format!("error: {}", record.args()),
                log::Level::Warn => format!("warning: {}", record.args()),
                _ => record.args().to_string(),
            };
            // SDL takes C strings.
            sdl3::log::log(&text.replace('\0', " "));
        }
    }

    fn flush(&self) {}
}

/// Starts logging. The log of the last time stays as `log-previous.txt`.
pub fn open(to_file: bool) {
    if log::set_logger(&Bridge).is_ok() {
        log::set_max_level(log::LevelFilter::Info);
    }
    if cfg!(target_os = "android") {
        // Panics would otherwise vanish: Android discards stderr.
        std::panic::set_hook(Box::new(|panic| log::error!("fatal: {panic}")));
        return;
    }
    if to_file && let Some(path) = folder().map(|f| f.join("log.txt")) {
        let _ = std::fs::rename(&path, path.with_file_name("log-previous.txt"));
        if let Ok(file) = File::create(&path) {
            let _ = FILE.set((Mutex::new(file), Instant::now()));
        }
    }
    sdl3::log::set_output_function(|_: Priority, _: Category, text: &str| note(text));
    std::panic::set_hook(Box::new(|panic| {
        let trace = std::backtrace::Backtrace::force_capture();
        note(&format!("fatal: {panic}\n{trace}"));
    }));
    #[cfg(windows)]
    native::watch();
}

fn note(text: &str) {
    // Without a console there is nowhere to print to, which must not matter.
    let _ = writeln!(std::io::stderr(), "{text}");
    let Some((file, start)) = FILE.get() else {
        return;
    };
    // A crash while another thread writes must not wait for it.
    if let Ok(mut file) = file.try_lock() {
        let _ = writeln!(file, "{:9.3} {text}", start.elapsed().as_secs_f32());
    }
}

/// Crashes outside of Rust, as in a graphics driver.
#[cfg(windows)]
mod native {
    use std::ffi::c_void;

    #[repr(C)]
    struct Record {
        code: u32,
        flags: u32,
        next: *const Record,
        address: *const c_void,
    }

    #[repr(C)]
    struct Pointers {
        record: *const Record,
        context: *const c_void,
    }

    type Filter = unsafe extern "system" fn(*const Pointers) -> i32;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetUnhandledExceptionFilter(filter: Option<Filter>) -> *const c_void;
        fn GetModuleHandleExW(
            flags: u32,
            address: *const c_void,
            module: *mut *const c_void,
        ) -> i32;
        fn GetModuleFileNameW(module: *const c_void, name: *mut u16, size: u32) -> u32;
    }

    pub fn watch() {
        // SAFETY: the filter is a function that lives as long as the process.
        unsafe { SetUnhandledExceptionFilter(Some(tell)) };
    }

    /// Notes the code and which library it was in, then leaves the rest to
    /// Windows.
    unsafe extern "system" fn tell(pointers: *const Pointers) -> i32 {
        const BY_ADDRESS: u32 = 4;
        const NO_COUNT: u32 = 2;
        const GO_ON: i32 = 0;
        let (mut module, mut name) = (std::ptr::null(), [0u16; 260]);
        // SAFETY: Windows passes a valid record; the buffers outlive the calls.
        let (record, length) = unsafe {
            let record = &*(*pointers).record;
            GetModuleHandleExW(BY_ADDRESS | NO_COUNT, record.address, &mut module);
            let length = GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32);
            (record, length)
        };
        let offset = (record.address as usize).wrapping_sub(module as usize);
        super::note(&format!(
            "fatal: exception {:#x} in {} at {offset:#x}",
            record.code,
            String::from_utf16_lossy(&name[..length as usize])
        ));
        GO_ON
    }
}
