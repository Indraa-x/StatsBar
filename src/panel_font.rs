use crate::win::*;
use std::{cell::RefCell, ffi::c_void, fs::File, io::{Read, Seek, SeekFrom}, mem, path::{Path, PathBuf}, ptr};

pub const DEFAULT: &str = "Segoe UI";
const PRIVATE: u32 = 0x10;

#[link(name = "gdi32")]
extern "system" {
    fn AddFontResourceExW(path: *const u16, flags: u32, reserved: *mut c_void) -> i32;
    fn RemoveFontResourceExW(path: *const u16, flags: u32, reserved: *mut c_void) -> i32;
}

struct PrivateFont(Vec<u16>);
impl PrivateFont {
    fn load(path: &Path) -> Option<Self> {
        use std::os::windows::ffi::OsStrExt;
        let name: Vec<_> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        if unsafe { AddFontResourceExW(name.as_ptr(), PRIVATE, ptr::null_mut()) } > 0 { Some(Self(name)) } else { None }
    }
}
impl Drop for PrivateFont {
    fn drop(&mut self) { unsafe { RemoveFontResourceExW(self.0.as_ptr(), PRIVATE, ptr::null_mut()); } }
}

#[derive(Default)]
pub struct Choice { face: String, file: Option<PathBuf>, resource: Option<PrivateFont> }
thread_local! { static ACTIVE: RefCell<Choice> = RefCell::new(Choice::default()); }

fn valid_face(face: &str) -> bool {
    !face.is_empty() && face.encode_utf16().count() < 32 && !face.chars().any(char::is_control)
}

pub fn face() -> String {
    ACTIVE.with_borrow(|value| {
        if value.face.is_empty() || (value.file.is_some() && value.resource.is_none()) { DEFAULT.to_owned() }
        else { value.face.clone() }
    })
}

pub fn set(value: Choice) { ACTIVE.set(value); }

pub fn restore(face: &str, file: Option<&str>) {
    if !valid_face(face) { return; }
    let file = file.map(PathBuf::from).filter(|path| path.is_absolute());
    let resource = file.as_deref().and_then(PrivateFont::load);
    set(Choice { face: face.to_owned(), file, resource });
}

pub fn append_settings(body: &mut String) {
    ACTIVE.with_borrow(|value| {
        use std::fmt::Write;
        if !value.face.is_empty() { let _ = writeln!(body, "font={}", value.face); }
        if let Some(path) = &value.file { let _ = writeln!(body, "font_file={}", path.display()); }
    });
}

// Read only the OpenType naming records. GDI uses the legacy family name (ID 1).
fn file_family(path: &Path) -> Option<String> {
    fn word(bytes: &[u8], offset: usize) -> usize {
        u16::from_be_bytes([bytes[offset], bytes[offset + 1]]) as usize
    }
    let mut file = File::open(path).ok()?;
    let mut header = [0; 12];
    file.read_exact(&mut header).ok()?;
    for _ in 0..word(&header, 4) {
        let mut entry = [0; 16];
        file.read_exact(&mut entry).ok()?;
        if &entry[..4] != b"name" { continue; }
        let start = u32::from_be_bytes(entry[8..12].try_into().ok()?) as u64;
        let length = u32::from_be_bytes(entry[12..].try_into().ok()?) as u64;
        file.seek(SeekFrom::Start(start)).ok()?;
        let mut names = [0; 6];
        file.read_exact(&mut names).ok()?;
        let count = word(&names, 2);
        let strings = word(&names, 4);
        if 6 + count * 12 > strings || strings as u64 > length { return None; }
        let mut best = None;
        let mut priority = 0;
        for _ in 0..count {
            let mut record = [0; 12];
            file.read_exact(&mut record).ok()?;
            if word(&record, 6) != 1 { continue; }
            let rank = match (word(&record, 0), word(&record, 2), word(&record, 4)) {
                (3, 0 | 1 | 10, 0x409) => 3,
                (3, 0 | 1 | 10, _) => 2,
                (0, _, _) => 1,
                _ => continue,
            };
            let size = word(&record, 8);
            let offset = strings + word(&record, 10);
            if rank <= priority || size == 0 || size > 62 || size % 2 != 0 || (offset + size) as u64 > length { continue; }
            let next = file.stream_position().ok()?;
            file.seek(SeekFrom::Start(start + offset as u64)).ok()?;
            let mut data = [0; 62];
            file.read_exact(&mut data[..size]).ok()?;
            file.seek(SeekFrom::Start(next)).ok()?;
            let units: Vec<_> = data[..size].chunks_exact(2).map(|v| u16::from_be_bytes([v[0], v[1]])).collect();
            if let Ok(name) = String::from_utf16(&units) {
                if valid_face(&name) { best = Some(name); priority = rank; }
            }
        }
        return best;
    }
    None
}

// The dialogs are loaded on demand so background monitoring has no dialog DLL dependency.
struct Dialogs(Handle);
impl Drop for Dialogs { fn drop(&mut self) { unsafe { FreeLibrary(self.0); } } }
impl Dialogs {
    unsafe fn open() -> Result<Self, ()> {
        let module = LoadLibraryExW(wide("comdlg32.dll").as_ptr(), 0, 0x800);
        if module == 0 { Err(()) } else { Ok(Self(module)) }
    }
    unsafe fn run(&self, symbol: &[u8], data: *mut c_void) -> Result<bool, ()> {
        let address = GetProcAddress(self.0, symbol.as_ptr());
        let error = GetProcAddress(self.0, b"CommDlgExtendedError\0".as_ptr());
        if address.is_null() || error.is_null() { return Err(()); }
        let dialog: unsafe extern "system" fn(*mut c_void) -> i32 = mem::transmute(address);
        let last_error: unsafe extern "system" fn() -> u32 = mem::transmute(error);
        if dialog(data) != 0 { Ok(true) } else if last_error() == 0 { Ok(false) } else { Err(()) }
    }
}

#[repr(C)]
struct LogFont { dimensions: [i32; 5], attributes: [u8; 8], face: [u16; 32] }
#[repr(C)]
struct ChooseFont { size: u32, owner: Handle, dc: Handle, font: *mut LogFont, points: i32,
    flags: u32, color: u32, data: isize, hook: usize, template: usize, instance: Handle,
    style: usize, kind: u16, alignment: u16, min_size: i32, max_size: i32 }
#[repr(C)]
struct OpenFile { size: u32, owner: Handle, instance: Handle, filter: *const u16, custom: usize,
    max_custom: u32, filter_index: u32, file: *mut u16, max_file: u32, file_title: usize,
    max_title: u32, directory: usize, title: *const u16, flags: u32, offset: u16, extension: u16,
    default_ext: usize, data: isize, hook: usize, template: usize, reserved: usize, reserved_int: u32, flags_ex: u32 }

pub unsafe fn choose(window: Handle, from_file: bool) -> Result<Option<Choice>, ()> {
    let dialogs = Dialogs::open()?;
    if from_file {
        let mut buffer = vec![0u16; 32768];
        let filter = wide("Fontes (*.ttf, *.otf)\0*.ttf;*.otf\0");
        let title = wide("Carregar fonte do painel");
        let mut dlg: OpenFile = mem::zeroed();
        dlg.size = mem::size_of::<OpenFile>() as u32;
        dlg.owner = window;
        dlg.filter = filter.as_ptr();
        dlg.filter_index = 1;
        dlg.file = buffer.as_mut_ptr();
        dlg.max_file = buffer.len() as u32;
        dlg.title = title.as_ptr();
        dlg.flags = 0x1000 | 0x800 | 0x8 | 0x80000; // Existing file/path, preserve CWD, Explorer dialog.
        if !dialogs.run(b"GetOpenFileNameW\0", ptr::addr_of_mut!(dlg).cast())? { return Ok(None); }
        let end = buffer.iter().position(|c| *c == 0).ok_or(())?;
        let path = PathBuf::from(String::from_utf16(&buffer[..end]).map_err(|_| ())?);
        let face = file_family(&path).ok_or(())?;
        let resource = PrivateFont::load(&path).ok_or(())?;
        Ok(Some(Choice { face, file: Some(path), resource: Some(resource) }))
    } else {
        let mut font: LogFont = mem::zeroed();
        let current = wide(&face());
        font.face[..current.len()].copy_from_slice(&current);
        font.dimensions[0] = -14;
        font.dimensions[4] = 400;
        font.attributes[3] = 1; // DEFAULT_CHARSET
        let mut dlg: ChooseFont = mem::zeroed();
        dlg.size = mem::size_of::<ChooseFont>() as u32;
        dlg.owner = window;
        dlg.font = &mut font;
        dlg.hook = family_dialog_hook as *const () as usize;
        dlg.flags = 0x1 | 0x8 | 0x40 | 0x10000 | 0x1000000; // Screen fonts, hook, initial LOGFONT, existing horizontal families.
        if !dialogs.run(b"ChooseFontW\0", ptr::addr_of_mut!(dlg).cast())? { return Ok(None); }
        let end = font.face.iter().position(|c| *c == 0).ok_or(())?;
        let face = String::from_utf16(&font.face[..end]).map_err(|_| ())?;
        if !valid_face(&face) { return Err(()); }
        if ACTIVE.with_borrow(|value| value.face == face && value.resource.is_some()) { return Ok(None); }
        Ok(Some(Choice { face, ..Choice::default() }))
    }
}

unsafe extern "system" fn family_dialog_hook(window: Handle, message: u32, _: usize, _: isize) -> usize {
    if message == 0x0110 { // WM_INITDIALOG: StatsBar sets size and weight per metric.
        for id in [0x441, 0x442, 0x471, 0x472] { ShowWindow(GetDlgItem(window, id), 0); }
    }
    0
}
