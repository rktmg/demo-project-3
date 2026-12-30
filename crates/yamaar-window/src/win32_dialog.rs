//! Windows: the system's own file dialogs (`IFileOpenDialog`, `IFileSaveDialog`), the ones every other program shows, through the
//! documented COM tables, declared by hand.
//!
//! A dialog runs its own message loop, so it is called on a thread of its own; the window it belongs to stays drawn meanwhile and takes no
//! input, as Windows does it for every modal dialog.
//!
//! STATUS: run UNDER WINE ONLY (`tests/windows_dialog.rs`), never on Windows.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::path::PathBuf;

type Ptr = *mut c_void;
type Hresult = i32;

#[repr(C)]
struct Guid(u32, u16, u16, [u8; 8]);

const CLSID_OPEN: Guid = Guid(
    0xDC1C_5A9C,
    0xE88A,
    0x4DDE,
    [0xA5, 0xA1, 0x60, 0xF8, 0x2A, 0x20, 0xAE, 0xF7],
);
const CLSID_SAVE: Guid = Guid(
    0xC0B4_E2F3,
    0xBA21,
    0x4773,
    [0x8D, 0xBA, 0x33, 0x5E, 0xC9, 0x46, 0xEB, 0x8B],
);
const IID_DIALOG: Guid = Guid(
    0x42F8_5136,
    0xDB7E,
    0x439C,
    [0x85, 0xF1, 0xE4, 0x07, 0x5D, 0x13, 0x5F, 0xC8],
);

#[cfg_attr(target_os = "windows", link(name = "ole32"))]
extern "system" {
    fn CoInitializeEx(reserved: Ptr, how: u32) -> Hresult;
    fn CoUninitialize();
    fn CoCreateInstance(
        class: *const Guid,
        outer: Ptr,
        context: u32,
        iid: *const Guid,
        out: *mut Ptr,
    ) -> Hresult;
    fn CoTaskMemFree(p: Ptr);
}
#[cfg_attr(target_os = "windows", link(name = "user32"))]
extern "system" {
    fn GetActiveWindow() -> Ptr;
}

/// `COMDLG_FILTERSPEC`
#[repr(C)]
struct Filter {
    name: *const u16,
    patterns: *const u16,
}

const APARTMENT: u32 = 2;
const NO_OLE1: u32 = 4;
const IN_PROCESS: u32 = 1;
const OVERWRITE_PROMPT: u32 = 0x2;
const NO_CHANGE_DIR: u32 = 0x8;
const PICK_FOLDERS: u32 = 0x20;
const FILE_SYSTEM: u32 = 0x40;
const PATH_MUST_EXIST: u32 = 0x800;
const FILE_MUST_EXIST: u32 = 0x1000;
/// `HRESULT_FROM_WIN32(ERROR_CANCELLED)`
const CANCELLED: Hresult = 0x8007_04C7_u32 as i32;
/// `SIGDN_FILESYSPATH`
const PATH_NAME: u32 = 0x8005_8000;

/// What is asked for. `patterns` as Windows takes them (`*.wav;*.aif`).
#[derive(Clone, Copy, Debug)]
pub enum Ask<'a> {
    Folder,
    Open {
        name: &'a str,
        patterns: &'a str,
    },
    Save {
        name: &'a str,
        extension: &'a str,
        file_name: &'a str,
    },
}

/// The window a dialog should belong to, asked for on the thread of that window. It is only a number: the window may be gone later.
#[derive(Clone, Copy, Debug)]
pub struct Owner(isize);

impl Owner {
    /// The active window of this thread, or none.
    pub fn active() -> Owner {
        // SAFETY: no preconditions.
        Owner(unsafe { GetActiveWindow() } as isize)
    }
}

/// A COM pointer with one reference, released at the end.
struct Com(Ptr);

impl Com {
    /// The function in slot `n` of the object's table.
    /// SAFETY: `F` must be the documented type of that slot.
    unsafe fn slot<F: Copy>(&self, n: usize) -> F {
        let table = *self.0.cast::<*const Ptr>();
        std::mem::transmute_copy(&*table.add(n))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: slot 2 = IUnknown::Release; this is the one reference held.
        unsafe {
            let release: unsafe extern "system" fn(Ptr) -> u32 = self.slot(2);
            release(self.0);
        }
    }
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: pairs with the successful CoInitializeEx.
        unsafe { CoUninitialize() };
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

#[cfg(windows)]
fn path_of(units: &[u16]) -> PathBuf {
    use std::os::windows::ffi::OsStringExt;
    std::ffi::OsString::from_wide(units).into()
}
#[cfg(not(windows))]
fn path_of(units: &[u16]) -> PathBuf {
    String::from_utf16_lossy(units).into()
}

/// Shows the dialog and waits for the answer; `Ok(None)` = cancelled. Not on the thread of a window.
pub fn ask(owner: Owner, title: &str, what: Ask) -> Result<Option<PathBuf>, String> {
    let check = |step: &str, r: Hresult| {
        if r < 0 {
            Err(format!("{step} (error {:#010x})", r as u32))
        } else {
            Ok(())
        }
    };
    // SAFETY: COM is started on this thread before and ended after everything that uses it (declared first, dropped last); every
    // slot is called with its documented signature on a live object; all strings are NUL-terminated and outlive the calls.
    unsafe {
        check(
            "CoInitializeEx",
            CoInitializeEx(std::ptr::null_mut(), APARTMENT | NO_OLE1),
        )?;
        let _apartment = Apartment;
        let class = if matches!(what, Ask::Save { .. }) {
            &CLSID_SAVE
        } else {
            &CLSID_OPEN
        };
        let mut raw: Ptr = std::ptr::null_mut();
        check(
            "CoCreateInstance",
            CoCreateInstance(
                class,
                std::ptr::null_mut(),
                IN_PROCESS,
                &IID_DIALOG,
                &mut raw,
            ),
        )?;
        let dialog = Com(raw);
        let set_text = |slot: usize, text: &str| {
            let text = wide(text);
            // the slots called with it take one string
            let f: unsafe extern "system" fn(Ptr, *const u16) -> Hresult = dialog.slot(slot);
            f(dialog.0, text.as_ptr())
        };
        // IFileDialog: SetFileTypes 4, SetOptions 9, SetFileName 15, SetTitle 17, GetResult 20, SetDefaultExtension 22
        check("SetTitle", set_text(17, title))?;
        let mut options = NO_CHANGE_DIR | FILE_SYSTEM | PATH_MUST_EXIST;
        let types = match what {
            Ask::Folder => {
                options |= PICK_FOLDERS;
                None
            }
            Ask::Open { name, patterns } => {
                options |= FILE_MUST_EXIST;
                Some((wide(name), wide(patterns)))
            }
            Ask::Save {
                name,
                extension,
                file_name,
            } => {
                options |= OVERWRITE_PROMPT;
                check("SetFileName", set_text(15, file_name))?;
                check("SetDefaultExtension", set_text(22, extension))?;
                Some((wide(name), wide(&format!("*.{extension}"))))
            }
        };
        let set_options: unsafe extern "system" fn(Ptr, u32) -> Hresult = dialog.slot(9);
        check("SetOptions", set_options(dialog.0, options))?;
        if let Some((name, patterns)) = &types {
            let (all, any) = (wide("All files"), wide("*.*"));
            let filters = [
                Filter {
                    name: name.as_ptr(),
                    patterns: patterns.as_ptr(),
                },
                Filter {
                    name: all.as_ptr(),
                    patterns: any.as_ptr(),
                },
            ];
            // a new file has the one type it is written in
            let count = if matches!(what, Ask::Save { .. }) {
                1
            } else {
                2
            };
            let set_types: unsafe extern "system" fn(Ptr, u32, *const Filter) -> Hresult =
                dialog.slot(4);
            check("SetFileTypes", set_types(dialog.0, count, filters.as_ptr()))?;
        }
        let show: unsafe extern "system" fn(Ptr, Ptr) -> Hresult = dialog.slot(3);
        match show(dialog.0, owner.0 as Ptr) {
            CANCELLED => return Ok(None),
            r => check("Show", r)?,
        }
        let get_result: unsafe extern "system" fn(Ptr, *mut Ptr) -> Hresult = dialog.slot(20);
        let mut item: Ptr = std::ptr::null_mut();
        check("GetResult", get_result(dialog.0, &mut item))?;
        let item = Com(item);
        // IShellItem: GetDisplayName 5
        let name_of: unsafe extern "system" fn(Ptr, u32, *mut *mut u16) -> Hresult = item.slot(5);
        let mut text: *mut u16 = std::ptr::null_mut();
        check("GetDisplayName", name_of(item.0, PATH_NAME, &mut text))?;
        let len = (0..).take_while(|i| *text.add(*i) != 0).count();
        let path = path_of(std::slice::from_raw_parts(text, len));
        CoTaskMemFree(text.cast());
        Ok(Some(path))
    }
}
