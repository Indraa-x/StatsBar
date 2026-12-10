#![allow(non_snake_case)]
use std::ffi::c_void;

pub type Handle = isize;
pub type Proc = unsafe extern "system" fn(Handle, u32, usize, isize) -> isize;
pub type EventProc = unsafe extern "system" fn(Handle, u32, Handle, i32, i32, u32, u32);

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
impl Rect {
    pub fn width(self) -> i32 { self.right - self.left }
    pub fn height(self) -> i32 { self.bottom - self.top }
    pub fn overlaps(self, b: Self) -> bool {
        self.left < b.right && b.left < self.right && self.top < b.bottom && b.top < self.bottom
    }
}
#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Point { pub x: i32, pub y: i32 }
#[repr(C)]
pub struct MouseTracking {
    pub size: u32, pub flags: u32, pub window: Handle, pub hover_time: u32,
}
#[repr(C)]
pub struct Class {
    pub style: u32, pub proc: Option<Proc>, pub cls_extra: i32, pub wnd_extra: i32,
    pub instance: Handle, pub icon: Handle, pub cursor: Handle, pub background: Handle,
    pub menu: *const u16, pub name: *const u16,
}
#[repr(C)]
pub struct Message {
    pub window: Handle, pub id: u32, pub wp: usize, pub lp: isize,
    pub time: u32, pub point: Point, pub private: u32,
}
#[repr(C)]
pub struct Paint { pub dc: Handle, pub erase: i32, pub rect: Rect, pub restore: i32, pub update: i32, pub reserved: [u8; 32] }
#[repr(C)]
pub struct DrawItem {
    pub control_type: u32, pub control_id: u32, pub item_id: u32,
    pub action: u32, pub state: u32, pub window: Handle, pub dc: Handle,
    pub bounds: Rect, pub data: usize,
}
#[repr(C)]
pub struct WindowPos { pub window: Handle, pub insert_after: Handle, pub x: i32, pub y: i32, pub cx: i32, pub cy: i32, pub flags: u32 }
#[repr(C)]
pub struct MonitorInfo { pub size: u32, pub monitor: Rect, pub work: Rect, pub flags: u32 }
#[repr(C)]
pub struct Notify {
    pub size: u32, pub window: Handle, pub id: u32, pub flags: u32, pub callback: u32,
    pub icon: Handle, pub tip: [u16; 128], pub state: u32, pub state_mask: u32,
    pub info: [u16; 256], pub version: u32, pub info_title: [u16; 64],
    pub info_flags: u32, pub guid: [u8; 16], pub balloon_icon: Handle,
}
#[repr(C)]
pub struct AppBar {
    pub size: u32, pub window: Handle, pub callback: u32, pub edge: u32,
    pub rect: Rect, pub param: isize,
}

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(Some(0)).collect() }

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassW(class: *const Class) -> u16;
    pub fn MessageBoxW(window: Handle, text: *const u16, title: *const u16, flags: u32) -> i32;
    pub fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: Handle, menu: Handle, instance: Handle, data: *mut c_void) -> Handle;
    pub fn DefWindowProcW(window: Handle, msg: u32, wp: usize, lp: isize) -> isize;
    pub fn GetMessageW(msg: *mut Message, window: Handle, min: u32, max: u32) -> i32;
    pub fn IsDialogMessageW(window: Handle, msg: *mut Message) -> i32;
    pub fn TranslateMessage(msg: *const Message) -> i32;
    pub fn DispatchMessageW(msg: *const Message) -> isize;
    pub fn PostMessageW(window: Handle, msg: u32, wp: usize, lp: isize) -> i32;
    pub fn SendMessageW(window: Handle, msg: u32, wp: usize, lp: isize) -> isize;
    pub fn SetWindowTextW(window: Handle, text: *const u16) -> i32;
    pub fn GetWindowTextW(window: Handle, text: *mut u16, count: i32) -> i32;
    pub fn GetDlgItem(window: Handle, id: i32) -> Handle;
    pub fn SetFocus(window: Handle) -> Handle;
    pub fn GetFocus() -> Handle;
    pub fn TrackMouseEvent(tracking: *mut MouseTracking) -> i32;
    pub fn SystemParametersInfoW(action: u32, param: u32, value: *mut c_void, flags: u32) -> i32;
    pub fn SetCapture(window: Handle) -> Handle;
    pub fn ReleaseCapture() -> i32;
    pub fn AdjustWindowRectExForDpi(rect: *mut Rect, style: u32, menu: i32, ex: u32, dpi: u32) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn DestroyWindow(window: Handle) -> i32;
    pub fn FindWindowW(class: *const u16, title: *const u16) -> Handle;
    pub fn FindWindowExW(parent: Handle, after: Handle, class: *const u16, title: *const u16) -> Handle;
    pub fn GetWindow(window: Handle, cmd: u32) -> Handle;
    pub fn GetAncestor(window: Handle, flags: u32) -> Handle;
    pub fn IsWindow(window: Handle) -> i32;
    pub fn MapWindowPoints(from: Handle, to: Handle, points: *mut Point, count: u32) -> i32;
    pub fn SetLayeredWindowAttributes(window: Handle, key: u32, alpha: u8, flags: u32) -> i32;
    pub fn GetWindowRect(window: Handle, bounds: *mut Rect) -> i32;
    pub fn GetClientRect(window: Handle, bounds: *mut Rect) -> i32;
    pub fn GetForegroundWindow() -> Handle;
    pub fn GetDesktopWindow() -> Handle;
    pub fn GetShellWindow() -> Handle;
    pub fn GetClassNameW(window: Handle, name: *mut u16, capacity: i32) -> i32;
    pub fn MonitorFromWindow(window: Handle, flags: u32) -> Handle;
    pub fn GetMonitorInfoW(monitor: Handle, info: *mut MonitorInfo) -> i32;
    pub fn GetDpiForWindow(window: Handle) -> u32;
    pub fn SetProcessDpiAwarenessContext(context: Handle) -> i32;
    pub fn SetWindowPos(window: Handle, after: Handle, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    pub fn ShowWindow(window: Handle, cmd: i32) -> i32;
    pub fn IsWindowVisible(window: Handle) -> i32;
    pub fn IsIconic(window: Handle) -> i32;
    pub fn SetTimer(window: Handle, id: usize, period: u32, callback: Handle) -> usize;
    pub fn KillTimer(window: Handle, id: usize) -> i32;
    pub fn SetWinEventHook(first: u32, last: u32, module: Handle, proc: EventProc, pid: u32, thread: u32, flags: u32) -> Handle;
    pub fn UnhookWinEvent(hook: Handle) -> i32;
    pub fn RegisterWindowMessageW(name: *const u16) -> u32;
    pub fn BeginPaint(window: Handle, paint: *mut Paint) -> Handle;
    pub fn EndPaint(window: Handle, paint: *const Paint) -> i32;
    pub fn InvalidateRect(window: Handle, rect: *const Rect, erase: i32) -> i32;
    pub fn FillRect(dc: Handle, rect: *const Rect, brush: Handle) -> i32;
    pub fn LoadCursorW(instance: Handle, name: *const u16) -> Handle;
    pub fn CreateIcon(instance: Handle, width: i32, height: i32, planes: u8, bits: u8, and: *const u8, xor: *const u8) -> Handle;
    pub fn DestroyIcon(icon: Handle) -> i32;
    pub fn CreatePopupMenu() -> Handle;
    pub fn AppendMenuW(menu: Handle, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(menu: Handle, flags: u32, x: i32, y: i32, reserved: i32, window: Handle, exclude: *const Rect) -> i32;
    pub fn DestroyMenu(menu: Handle) -> i32;
    pub fn SetForegroundWindow(window: Handle) -> i32;
    pub fn GetCursorPos(point: *mut Point) -> i32;
}
type SubclassProc = unsafe extern "system" fn(Handle, u32, usize, isize, usize, usize) -> isize;

#[link(name = "comctl32")]
extern "system" {
    pub fn SetWindowSubclass(window: Handle, proc: SubclassProc, id: usize, data: usize) -> i32;
    pub fn RemoveWindowSubclass(window: Handle, proc: SubclassProc, id: usize) -> i32;
    pub fn DefSubclassProc(window: Handle, msg: u32, wp: usize, lp: isize) -> isize;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateCompatibleDC(dc: Handle) -> Handle;
    pub fn CreateCompatibleBitmap(dc: Handle, w: i32, h: i32) -> Handle;
    pub fn CreateDIBSection(dc: Handle, info: *const i32, usage: u32, bits: *mut *mut c_void, section: Handle, offset: u32) -> Handle;
    pub fn DeleteDC(dc: Handle) -> i32;
    pub fn DeleteObject(obj: Handle) -> i32;
    pub fn SelectObject(dc: Handle, obj: Handle) -> Handle;
    pub fn GetStockObject(index: i32) -> Handle;
    pub fn SetDCBrushColor(dc: Handle, color: u32) -> u32;
    pub fn SetDCPenColor(dc: Handle, color: u32) -> u32;
    pub fn CreateFontW(height: i32, width: i32, escapement: i32, orientation: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, precision: u32, clip: u32, quality: u32, pitch: u32, name: *const u16) -> Handle;
    pub fn SetBkMode(dc: Handle, mode: i32) -> i32;
    pub fn SetBkColor(dc: Handle, color: u32) -> u32;
    pub fn SetTextColor(dc: Handle, color: u32) -> u32;
    pub fn TextOutW(dc: Handle, x: i32, y: i32, text: *const u16, len: i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: Handle, text: *const u16, len: i32, size: *mut Point) -> i32;
    pub fn RoundRect(dc: Handle, left: i32, top: i32, right: i32, bottom: i32, w: i32, h: i32) -> i32;
    pub fn Polygon(dc: Handle, points: *const Point, count: i32) -> i32;
    pub fn Polyline(dc: Handle, points: *const Point, count: i32) -> i32;
    pub fn BitBlt(dst: Handle, x: i32, y: i32, w: i32, h: i32, src: Handle, sx: i32, sy: i32, op: u32) -> i32;
    pub fn GdiFlush() -> i32;
    pub fn SetViewportOrgEx(dc: Handle, x: i32, y: i32, previous: *mut Point) -> i32;
    pub fn StretchDIBits(dc: Handle, x: i32, y: i32, w: i32, h: i32, sx: i32, sy: i32, sw: i32, sh: i32,
        bits: *const u32, info: *const u8, usage: u32, op: u32) -> i32;
}
#[link(name = "msimg32")]
extern "system" {
    // BLENDFUNCTION is a four-byte value passed by value in the Windows ABI.
    pub fn AlphaBlend(dst: Handle, x: i32, y: i32, w: i32, h: i32, src: Handle, sx: i32, sy: i32, sw: i32, sh: i32, blend: u32) -> i32;
}
#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(op: u32, data: *mut Notify) -> i32;
    pub fn SHAppBarMessage(op: u32, data: *mut AppBar) -> usize;
    pub fn ShellExecuteW(window: Handle, verb: *const u16, file: *const u16, args: *const u16, cwd: *const u16, show: i32) -> Handle;
}
type DwmAttribute = unsafe extern "system" fn(Handle, u32, *mut c_void, u32) -> i32;
fn dwm() -> &'static [Option<DwmAttribute>; 2] {
    static ENTRY: std::sync::OnceLock<[Option<DwmAttribute>; 2]> = std::sync::OnceLock::new();
    ENTRY.get_or_init(|| unsafe {
        let module = LoadLibraryExW(wide("dwmapi.dll").as_ptr(), 0, 0x800);
        if module == 0 { return [None, None]; }
        [b"DwmSetWindowAttribute\0", b"DwmGetWindowAttribute\0"].map(|name| {
            let address = GetProcAddress(module, name.as_ptr());
            (!address.is_null()).then(|| std::mem::transmute::<*const c_void, DwmAttribute>(address))
        })
    })
}
pub unsafe fn DwmSetWindowAttribute(window: Handle, attribute: u32, value: *const c_void, bytes: u32) -> i32 {
    dwm()[0].map_or(-1, |set| set(window, attribute, value.cast_mut(), bytes))
}
pub unsafe fn DwmGetWindowAttribute(window: Handle, attribute: u32, value: *mut c_void, bytes: u32) -> i32 {
    dwm()[1].map_or(-1, |get| get(window, attribute, value, bytes))
}
#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> Handle;
    pub fn CreateMutexW(security: *mut c_void, own: i32, name: *const u16) -> Handle;
    pub fn GetLastError() -> u32;
    pub fn CloseHandle(handle: Handle) -> i32;
    pub fn GetSystemDirectoryW(out: *mut u16, capacity: u32) -> u32;
    pub fn LoadLibraryExW(name: *const u16, file: Handle, flags: u32) -> Handle;
    pub fn GetProcAddress(module: Handle, name: *const u8) -> *const c_void;
    pub fn FreeLibrary(module: Handle) -> i32;
}
