//! SnipFix: the Snipping Tool sometimes opens the clipboard and never closes it, and then no program can
//! copy. When it has held the clipboard for 3 seconds, this writes down where it hangs (`SnipFix.dmp`,
//! the last one only, for a debugger), ends it, plays a sound and puts the screenshot into the clipboard
//! if the tool had saved it. It touches no other program.
//!
//! Build: `cargo build --release`.
#![windows_subsystem = "windows"]

use std::ffi::{OsStr, c_void};
use std::io::Write;
use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;
use std::time::{Duration, Instant, SystemTime};

type Handle = *mut c_void;

#[link(name = "user32")]
unsafe extern "system" {
    fn GetOpenClipboardWindow() -> Handle;
    fn GetWindowThreadProcessId(window: Handle, process: *mut u32) -> u32;
    fn OpenClipboard(owner: Handle) -> i32;
    fn EmptyClipboard() -> i32;
    fn CloseClipboard() -> i32;
    fn SetClipboardData(format: u32, data: Handle) -> Handle;
    fn RegisterClipboardFormatW(name: *const u16) -> u32;
    fn GetClipboardOwner() -> Handle;
    fn MessageBeep(kind: u32) -> i32;
    fn CopyImage(image: Handle, kind: u32, w: i32, h: i32, flags: u32) -> Handle;
}
#[link(name = "kernel32")]
unsafe extern "system" {
    fn OpenProcess(access: u32, inherit: i32, id: u32) -> Handle;
    fn QueryFullProcessImageNameW(
        process: Handle,
        flags: u32,
        name: *mut u16,
        len: *mut u32,
    ) -> i32;
    fn TerminateProcess(process: Handle, code: u32) -> i32;
    fn WaitForSingleObject(handle: Handle, ms: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
    fn CreateMutexW(security: Handle, own: i32, name: *const u16) -> Handle;
    fn GetLastError() -> u32;
    fn GlobalAlloc(flags: u32, len: usize) -> Handle;
    fn GlobalLock(memory: Handle) -> *mut u8;
    fn GlobalUnlock(memory: Handle) -> i32;
}
// These two are loaded only by short-lived copies of this program.
#[link(name = "dbghelp", kind = "raw-dylib")]
unsafe extern "system" {
    fn MiniDumpWriteDump(
        p: Handle,
        id: u32,
        file: Handle,
        kind: u32,
        e: Handle,
        u: Handle,
        c: Handle,
    ) -> i32;
}
#[link(name = "gdiplus", kind = "raw-dylib")]
unsafe extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const StartupInput, output: Handle) -> i32;
    fn GdipCreateBitmapFromFile(file: *const u16, bitmap: *mut Handle) -> i32;
    fn GdipCreateHBITMAPFromBitmap(bitmap: Handle, out: *mut Handle, background: u32) -> i32;
}
#[repr(C)]
struct StartupInput {
    version: u32,
    callback: Handle,
    no_thread: i32,
    no_codecs: i32,
}

const STUCK: Duration = Duration::from_secs(3);
/// Query its name, end it, wait for its end.
const ACCESS: u32 = 0x1000 | 0x0001 | 0x0010_0000;

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

fn log(line: &str) {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let path = exe.with_extension("log");
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 100_000) {
        let _ = std::fs::remove_file(&path);
    }
    let now = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    let (h, m, s) = (now / 3600 % 24, now / 60 % 60, now % 60);
    if let Ok(mut f) = std::fs::File::options()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(f, "{now} ({h:02}:{m:02}:{s:02} UTC) {line}");
    }
}

/// The program behind a window: its process id and file name.
fn program(window: Handle) -> String {
    let mut id = 0;
    // SAFETY: plain queries on a window handle that may be stale; the buffer is ours and the handle is
    // closed.
    unsafe {
        if window.is_null() || GetWindowThreadProcessId(window, &mut id) == 0 {
            return "nobody".into();
        }
        let process = OpenProcess(0x1000, 0, id);
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        if process.is_null()
            || QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) == 0
        {
            len = 0;
        }
        CloseHandle(process);
        let name = String::from_utf16_lossy(&name[..len as usize]);
        format!("{} ({id})", name.rsplit('\\').next().unwrap_or_default())
    }
}

/// Threads, their stacks and the modules of process `id`, for a debugger.
fn dump(id: u32) -> Result<(), &'static str> {
    use std::os::windows::io::AsRawHandle;
    let path = std::env::current_exe()
        .map_err(|_| "no path")?
        .with_extension("dmp");
    let file = std::fs::File::create(path).map_err(|_| "cannot write the dump")?;
    // SAFETY: the process handle and the file are open for the call; the other pointers may be null.
    unsafe {
        let process = OpenProcess(0x0400 | 0x0010 | 0x0040, 0, id);
        let kind = 0x1000 | 0x0004 | 0x0040; // thread info, handles, memory the stacks point at
        let null = null_mut();
        match MiniDumpWriteDump(process, id, file.as_raw_handle(), kind, null, null, null) {
            0 => Err("cannot dump the Snipping Tool"),
            _ => Ok(()),
        }
    }
}

/// Runs this program again for one job, so that what the job loads does not stay in memory.
fn job(name: &str, value: impl AsRef<OsStr>) {
    if let Ok(me) = std::env::current_exe() {
        let _ = std::process::Command::new(me).arg(name).arg(value).status();
    }
}

/// The Snipping Tool, opened, if it is what has the clipboard open.
fn holder() -> Option<(u32, Handle)> {
    // SAFETY: plain queries; the buffer and its length are ours, and the handle is closed on every
    // path that does not return it.
    unsafe {
        let window = GetOpenClipboardWindow();
        let mut id = 0;
        if window.is_null() || GetWindowThreadProcessId(window, &mut id) == 0 {
            return None;
        }
        let process = OpenProcess(ACCESS, 0, id);
        if process.is_null() {
            return None;
        }
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        let ok = QueryFullProcessImageNameW(process, 0, name.as_mut_ptr(), &mut len) != 0;
        let name = String::from_utf16_lossy(&name[..len as usize]).to_lowercase();
        if ok && name.ends_with("\\snippingtool.exe") {
            return Some((id, process));
        }
        CloseHandle(process);
        None
    }
}

/// The newest screenshot made since `since`: in the tool's own temporary folder, or in the one of
/// its automatic saving.
fn last_shot(since: SystemTime) -> Option<PathBuf> {
    let var = |name: &str| {
        std::env::var_os(name)
            .map(PathBuf::from)
            .unwrap_or_default()
    };
    let folders = [
        var("LOCALAPPDATA").join(r"Packages\Microsoft.ScreenSketch_8wekyb3d8bbwe\TempState\Snips"),
        var("USERPROFILE").join(r"Pictures\Screenshots"),
        var("SNIPFIX_TEST"),
    ];
    let files = folders
        .iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten();
    files
        .map(|f| f.path())
        .filter(|p| p.extension().is_some_and(|e| e == "png"))
        .filter_map(|p| Some((p.metadata().ok()?.modified().ok()?, p)))
        .filter(|(made, _)| *made >= since)
        .max()
        .map(|(_, p)| p)
}

/// Puts the picture into the clipboard, as PNG and as a bitmap.
fn copy(path: &Path) -> Result<(), &'static str> {
    let png = std::fs::read(path).map_err(|_| "cannot read the screenshot")?;
    let input = StartupInput {
        version: 1,
        callback: null_mut(),
        no_thread: 0,
        no_codecs: 0,
    };
    let (mut token, mut picture, mut dib) = (0, null_mut(), null_mut());
    // SAFETY: every pointer is to a local that outlives the call; `memory` holds `png.len()` bytes;
    // the clipboard owns the handles it accepted, and the process ends right after.
    unsafe {
        if GdiplusStartup(&mut token, &input, null_mut()) != 0
            || GdipCreateBitmapFromFile(wide(path).as_ptr(), &mut picture) != 0
            || GdipCreateHBITMAPFromBitmap(picture, &mut dib, 0xFF00_0000) != 0
        {
            return Err("cannot decode the screenshot");
        }
        // The clipboard wants a device bitmap, not GDI+'s DIB section.
        let bitmap = CopyImage(dib, 0, 0, 0, 0);
        let memory = GlobalAlloc(2, png.len());
        if bitmap.is_null() || memory.is_null() {
            return Err("out of memory");
        }
        std::ptr::copy_nonoverlapping(png.as_ptr(), GlobalLock(memory), png.len());
        GlobalUnlock(memory);
        for _ in 0..30 {
            if OpenClipboard(null_mut()) != 0 {
                EmptyClipboard();
                SetClipboardData(RegisterClipboardFormatW(wide("PNG").as_ptr()), memory);
                let ok = !SetClipboardData(2, bitmap).is_null();
                CloseClipboard();
                return if ok {
                    Ok(())
                } else {
                    Err("the clipboard refused the picture")
                };
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }
    Err("the clipboard is still busy")
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    if let (Some(name), Some(value)) = (args.next(), args.next()) {
        let (done, good) = match name.to_str() {
            Some("dump") => (
                dump(value.to_string_lossy().parse().unwrap_or(0)),
                "wrote SnipFix.dmp",
            ),
            _ => (
                copy(Path::new(&value)),
                "the screenshot is in the clipboard",
            ),
        };
        return log(done.err().unwrap_or(good));
    }
    // SAFETY: the name outlives the call; the mutex is held until the process ends.
    unsafe {
        CreateMutexW(null_mut(), 0, wide("SnipFix").as_ptr());
        if GetLastError() == 183 {
            return;
        }
    }
    log("started");
    let (mut held, mut since) = (0, Instant::now());
    loop {
        std::thread::sleep(Duration::from_millis(500));
        let Some((id, process)) = holder() else {
            held = 0;
            continue;
        };
        if id != held {
            (held, since) = (id, Instant::now());
        }
        let stuck = since.elapsed() >= STUCK;
        let made = SystemTime::now() - since.elapsed() - Duration::from_secs(5);
        if stuck {
            // SAFETY: no arguments.
            let owner = program(unsafe { GetClipboardOwner() });
            log(&format!(
                "the Snipping Tool ({id}) keeps the clipboard open; its owner is {owner}"
            ));
            job("dump", id.to_string());
        }
        // SAFETY: `process` was opened by `holder` and is closed once.
        let ended = unsafe {
            let ended = stuck
                && TerminateProcess(process, 0) != 0
                && WaitForSingleObject(process, 3000) == 0;
            CloseHandle(process);
            ended
        };
        if ended {
            held = 0;
            log("ended it");
            // SAFETY: plays a system sound.
            unsafe { MessageBeep(0x30) };
            match last_shot(made) {
                Some(shot) => job("copy", shot),
                None => log("it had not saved the screenshot: take it again"),
            }
        }
    }
}
