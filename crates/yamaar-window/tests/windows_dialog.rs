//! The system's file dialogs, answered through their window as a person would. Windows only (run under Wine so far).
#![cfg(windows)]
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::time::{Duration, Instant};
use yamaar_window::win32_dialog::{ask, Ask, Owner};

type Window = *mut c_void;

#[link(name = "user32")]
extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> Window;
    fn EnumChildWindows(
        parent: Window,
        f: unsafe extern "system" fn(Window, isize) -> i32,
        data: isize,
    ) -> i32;
    fn GetClassNameW(h: Window, out: *mut u16, len: i32) -> i32;
    fn IsWindowVisible(h: Window) -> i32;
    fn SendMessageW(h: Window, m: u32, w: usize, l: isize) -> isize;
    fn PostMessageW(h: Window, m: u32, w: usize, l: isize) -> i32;
}

const WM_SETTEXT: u32 = 0x000C;
const WM_COMMAND: u32 = 0x0111;
const OK: usize = 1;
const CANCEL: usize = 2;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Types the text behind `data` into every visible field.
unsafe extern "system" fn type_into(h: Window, data: isize) -> i32 {
    let mut class = [0u16; 16];
    let n = GetClassNameW(h, class.as_mut_ptr(), 16).max(0) as usize;
    if String::from_utf16_lossy(&class[..n]) == "Edit" && IsWindowVisible(h) != 0 {
        SendMessageW(h, WM_SETTEXT, 0, data);
    }
    1
}

/// Answers the dialog called `title` as soon as it is there: types `name` if there is one, presses `button` until it has gone.
fn answer(title: &'static str, name: Option<&str>, button: usize) -> std::thread::JoinHandle<()> {
    let name = name.map(wide);
    std::thread::spawn(move || {
        let end = Instant::now() + Duration::from_secs(30);
        // Wine gives a folder dialog a title of its own
        let titles = [wide(title), wide("Select Folder")];
        let mut seen = false;
        while Instant::now() < end {
            // SAFETY: NUL-terminated strings that outlive the calls; the window may be gone, then the messages go nowhere.
            unsafe {
                let mut h = FindWindowW(std::ptr::null(), titles[0].as_ptr());
                if h.is_null() {
                    h = FindWindowW(std::ptr::null(), titles[1].as_ptr());
                }
                if h.is_null() && seen {
                    return;
                }
                if !h.is_null() {
                    seen = true;
                    std::thread::sleep(Duration::from_millis(400));
                    if let Some(name) = &name {
                        EnumChildWindows(h, type_into, name.as_ptr() as isize);
                    }
                    PostMessageW(h, WM_COMMAND, button, 0);
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        eprintln!(
            "the dialog {title} never {}",
            if seen { "went" } else { "came" }
        );
        std::process::exit(1); // it would wait for ever
    })
}

fn save(file_name: &str) -> Ask<'_> {
    Ask::Save {
        name: "Projects",
        extension: "yamaar",
        file_name,
    }
}

/// One dialog at a time.
static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[test]
fn a_new_file_gets_the_suggested_name_and_a_cancelled_dialog_gives_none() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let t = answer("YamAar save", None, OK);
    let got = ask(Owner::active(), "YamAar save", save("My song.yamaar"));
    t.join().unwrap();
    let path = got
        .expect("the dialog works")
        .expect("it was not cancelled");
    assert!(path.is_absolute(), "{path:?}");
    assert_eq!(path.file_name().unwrap(), "My song.yamaar");

    let audio = Ask::Open {
        name: "Audio files",
        patterns: "*.wav;*.aif",
    };
    let all = [
        ("YamAar cancel save", save("x.yamaar")),
        ("YamAar cancel open", audio),
        ("YamAar cancel folder", Ask::Folder),
    ];
    for (title, what) in all {
        let t = answer(title, None, CANCEL);
        assert_eq!(ask(Owner::active(), title, what), Ok(None), "{title}");
        t.join().unwrap();
    }
}

#[test]
fn a_chosen_folder_is_given_as_a_path() {
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("YamAar folder {}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let t = answer("YamAar folder", Some(&dir.to_string_lossy()), OK);
    let got = ask(Owner::active(), "YamAar folder", Ask::Folder);
    t.join().unwrap();
    let path = got
        .expect("the dialog works")
        .expect("it was not cancelled");
    assert_eq!(path.canonicalize().unwrap(), dir.canonicalize().unwrap());
    let _ = std::fs::remove_dir(&dir);
}
