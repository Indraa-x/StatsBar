#![windows_subsystem = "windows"]

mod gpu;
mod metrics;
mod panel_font;
mod preferences;
mod startup;
mod win;

use metrics::{Metrics, Sample};
use std::{
    cell::{Cell, RefCell},
    mem, ptr,
    sync::{Arc, Mutex},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::Duration,
};
use win::*;

const CLASS: &str = "StatsBar.Native.Panel";
const CONTROLLER: &str = "StatsBar.Native.Controller.22";
const PREVIEW_CONTROLLERS: [&str; 21] = ["StatsBar.Native.Controller.21", "StatsBar.Native.Controller.20", "StatsBar.Native.Controller.19", "StatsBar.Native.Controller.18", "StatsBar.Native.Controller.17", "StatsBar.Native.Controller.16", "StatsBar.Native.Controller.15", "StatsBar.Native.Controller.14", "StatsBar.Native.Controller.13", "StatsBar.Native.Controller.12", "StatsBar.Native.Controller.11", "StatsBar.Native.Controller.10", "StatsBar.Native.Controller.9", "StatsBar.Native.Controller.8", "StatsBar.Native.Controller.7", "StatsBar.Native.Controller.6", "StatsBar.Native.Controller.5", "StatsBar.Native.Controller.4", "StatsBar.Native.Controller.3", "StatsBar.Native.Controller.2", "StatsBar.Native.Controller"];
const TITLE: &str = "StatsBar";
const TRAY: u32 = 0x8001;
const RESTORE: u32 = 0x8002;
const REFRESH: u32 = 0x8003;
const NEW_SAMPLE: u32 = 0x8004;
const APPBAR: u32 = 0x8005;
const TOPMOST: Handle = -1;
const NO_ACTIVATE: u32 = 0x0010;
const NO_OWNER_ORDER: u32 = 0x0200;
const SHOW: u32 = 0x0040;
const HIDE: u32 = 0x0080;
const KEEP_RECT: u32 = 0x0003;
const WIDTH: i32 = 268;
const HEIGHT: i32 = 36;
const HISTORY: usize = 28;

#[derive(Clone, Copy)]
struct Settings { docked: bool }
struct PanelData {
    display: Sample,
    history: [[u64; HISTORY]; 5],
    next: usize,
    source: Option<Arc<Mutex<Sample>>>,
    font_dpi: i32,
    fonts: [Handle; 3],
}
impl PanelData {
    fn new() -> Self {
        Self { display: Sample::default(), history: [[0; HISTORY]; 5], next: 0, source: None, font_dpi: 0, fonts: [0; 3] }
    }
    fn update(&mut self) {
        let Some(raw) = self.source.as_ref().and_then(|shared| shared.lock().ok()) else { return; };
        self.display = *raw;
        for (index, value) in self.display.percent.into_iter().enumerate() {
            self.history[index][self.next] = value.unwrap_or(0) as u64;
        }
        self.history[4][self.next] = self.display.download.unwrap_or(0).saturating_add(self.display.upload.unwrap_or(0));
        self.next = (self.next + 1) % HISTORY;
    }
    unsafe fn fonts(&mut self, dc: Handle, dpi: i32) -> [Handle; 3] {
        if self.font_dpi != dpi {
            self.drop_fonts();
            let face = panel_font::face();
            let family = wide(&face);
            let roles = [(10, 600, 37, "DISCO"), (14, 650, 37, "100%"), (11, 600, 63, "999,9 MB/s")];
            for (font, (size, weight, space, sample)) in self.fonts.iter_mut().zip(roles) {
                let height = (size * dpi + 48) / 96;
                *font = named_font(height, weight, &family);
                if face != panel_font::DEFAULT && *font != 0 {
                    let previous = SelectObject(dc, *font);
                    let sample = wide(sample);
                    let mut extent = Point::default();
                    GetTextExtentPoint32W(dc, sample.as_ptr(), (sample.len() - 1) as i32, &mut extent);
                    SelectObject(dc, previous);
                    let available = (space * dpi + 48) / 96;
                    if extent.x > available {
                        let smaller = named_font((height * available / extent.x).max(1), weight, &family);
                        if smaller != 0 { DeleteObject(*font); *font = smaller; }
                    }
                }
            }
            self.font_dpi = dpi;
        }
        self.fonts
    }
    unsafe fn drop_fonts(&mut self) {
        self.font_dpi = 0;
        for font in &mut self.fonts {
            if *font != 0 { DeleteObject(*font); *font = 0; }
        }
    }
}

thread_local! {
    static SETTINGS: Cell<Settings> = const { Cell::new(Settings { docked: true }) };
    static TARGET: Cell<Option<Rect>> = const { Cell::new(None) };
    static PANEL: RefCell<PanelData> = RefCell::new(PanelData::new());
    static ACTIVE_WINDOW: Cell<Handle> = const { Cell::new(0) };
    static SURFACE: Cell<Handle> = const { Cell::new(0) };
    static SURFACE_OWNER: Cell<Handle> = const { Cell::new(0) };
    static INTEGRATION_DENIED: Cell<Handle> = const { Cell::new(0) };
    static INSTANCE: Cell<Handle> = const { Cell::new(0) };
    static TRANSITION_TICKS: Cell<u8> = const { Cell::new(0) };
    static DESKTOP_RESTART: Cell<u32> = const { Cell::new(0) };
    static ICON: Cell<Handle> = const { Cell::new(0) };
    static APPBAR_BOUND: Cell<bool> = const { Cell::new(false) };
    static FULLSCREEN_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static POPUP_ACTIVE: Cell<bool> = const { Cell::new(false) };
    static REFRESH_PENDING: Cell<bool> = const { Cell::new(false) };
}

fn main() {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    if args.len() == 2 && args[0] == "--diagnostico" {
        let mut metrics = Metrics::new();
        let mut report = String::new();
        for _ in 0..5 {
            report.push_str(&format!("{:?}\n", metrics.read()));
            thread::sleep(Duration::from_secs(1));
        }
        let _ = std::fs::write(&args[1], report);
        return;
    }
    if args.iter().any(|arg| arg == "--acima-da-barra") {
        SETTINGS.set(Settings { docked: false });
    }
    preferences::load();
    let at_logon = args.iter().any(|arg| arg == startup::ARG);
    let open_settings = !at_logon && !args.iter().any(|arg| arg == "--sem-menu");
    unsafe { run(open_settings, at_logon) }
}

unsafe fn run(open_settings: bool, at_logon: bool) {
    let identity = wide("Local\\StatsBar.Native.Panel");
    let mut mutex = CreateMutexW(ptr::null_mut(), 0, identity.as_ptr());
    if mutex == 0 { return; }
    let already_running = GetLastError() == 183;
    if already_running && at_logon {
        CloseHandle(mutex);
        return;
    }
    let class_name = wide(CLASS);
    let host_name = wide(CONTROLLER);
    let title = wide(TITLE);
    if already_running {
        let window = FindWindowW(host_name.as_ptr(), ptr::null());
        CloseHandle(mutex);
        if window != 0 {
            PostMessageW(window, RESTORE, usize::from(open_settings), 0);
            return;
        }
        // Close the transitional build that hosted the panel inside Explorer.
        let preview = PREVIEW_CONTROLLERS.iter().map(|class| FindWindowW(wide(class).as_ptr(), title.as_ptr()))
            .find(|&h| h != 0).unwrap_or(0);
        if preview == 0 || PostMessageW(preview, 0x0010, 0, 0) == 0 { return; }
        for _ in 0..40 {
            if IsWindow(preview) == 0 { break; }
            thread::sleep(Duration::from_millis(20));
        }
        mutex = CreateMutexW(ptr::null_mut(), 0, identity.as_ptr());
        if mutex == 0 { return; }
        if GetLastError() == 183 {
            CloseHandle(mutex);
            return;
        }
    }
    SetProcessDpiAwarenessContext(-4);
    let instance = GetModuleHandleW(ptr::null());
    INSTANCE.set(instance);
    let icon = make_icon(instance);
    ICON.set(icon);
    DESKTOP_RESTART.set(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()));
    let class = Class {
        style: 0, proc: Some(window_proc), cls_extra: 0, wnd_extra: 0, instance, icon,
        cursor: LoadCursorW(0, 32649 as *const u16), background: 0,
        menu: ptr::null(), name: class_name.as_ptr(),
    };
    let app_class = Class { name: host_name.as_ptr(), proc: Some(controller_proc), ..class };
    let window = if RegisterClassW(&class) == 0 || RegisterClassW(&app_class) == 0 { 0 } else {
        CreateWindowExW(0x08000080, host_name.as_ptr(), title.as_ptr(), 0x80000000,
            0, 0, 0, 0, 0, 0, instance, ptr::null_mut())
    };
    if window != 0 {
        ACTIVE_WINDOW.set(window);
        Shell_NotifyIconW(0, &mut tray_data(window));
        move_panel(window);
        let foreground = SetWinEventHook(3, 3, 0, shell_event, 0, 0, 0);
        let order = SetWinEventHook(0x8003, 0x8004, 0, shell_event, 0, 0, 0);
        let location = SetWinEventHook(0x800B, 0x800B, 0, shell_event, 0, 0, 0);
        let _ = SetTimer(window, 1, 350, 0);
        let stop = Arc::new(AtomicBool::new(false));
        spawn_sampler(window, stop.clone());
        if open_settings { preferences::open(); }
        let mut msg: Message = mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            if preferences::translate(&mut msg) { continue; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        stop.store(true, Ordering::Relaxed);
        if foreground != 0 { UnhookWinEvent(foreground); }
        if order != 0 { UnhookWinEvent(order); }
        if location != 0 { UnhookWinEvent(location); }
        PANEL.with_borrow_mut(|data| data.drop_fonts());
    }
    if icon != 0 { DestroyIcon(icon); }
    CloseHandle(mutex);
}

fn spawn_sampler(window: Handle, stop: Arc<AtomicBool>) {
    let shared = Arc::new(Mutex::new(Sample::default()));
    PANEL.with_borrow_mut(|panel| panel.source = Some(shared.clone()));
    let _ = thread::Builder::new().name("stats".into()).stack_size(256 * 1024).spawn(move || {
        let mut metrics = Metrics::new();
        while !stop.load(Ordering::Relaxed) {
            let sample = metrics.read();
            if let Ok(mut out) = shared.lock() { *out = sample; }
            unsafe { PostMessageW(window, NEW_SAMPLE, 0, 0); }
            thread::sleep(Duration::from_secs(1));
        }
    });
}

unsafe fn tray_data(window: Handle) -> Notify {
    let mut data: Notify = mem::zeroed();
    data.size = mem::size_of::<Notify>() as u32;
    data.window = window;
    data.id = 1;
    data.flags = 1 | 2 | 4;
    data.callback = TRAY;
    data.icon = ICON.get();
    for (slot, value) in data.tip.iter_mut().zip(TITLE.encode_utf16()) { *slot = value; }
    data
}

fn appbar_data(window: Handle) -> AppBar {
    AppBar { size: mem::size_of::<AppBar>() as u32, window, callback: APPBAR, edge: 0, rect: Rect::default(), param: 0 }
}
unsafe fn initialize_overlay(window: Handle, independent: bool) {
    let enabled = 1_u32;
    for property in [3, 12] {
        DwmSetWindowAttribute(window, property, ptr::addr_of!(enabled).cast(), 4);
    }
    if independent && !APPBAR_BOUND.get() {
        APPBAR_BOUND.set(SHAppBarMessage(0, &mut appbar_data(window)) != 0);
    }
}

unsafe extern "system" fn shell_event(_: Handle, event: u32, source: Handle, object: i32, child: i32, _: u32, _: u32) {
    let window = ACTIVE_WINDOW.get();
    let surface = SURFACE.get();
    if window == 0 || surface == 0 || TARGET.get().is_none() || object != 0 || child != 0 || REFRESH_PENDING.get() { return; }
    if event == 3 {
        // Explorer may move the taskbar after changing the foreground window.
        TRANSITION_TICKS.set(32);
        SetTimer(window, 2, 16, 0);
    }
    if event == 0x8003 && source != surface { return; }
    if event == 0x8004 && source != 0 && GetAncestor(source, 2) != source { return; }
    if SURFACE_OWNER.get() != 0 && !matches!(event, 3 | 0x800B) { return; }
    if event == 0x800B && source != surface && source != GetForegroundWindow() &&
        source != FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null()) { return; }
    REFRESH_PENDING.set(PostMessageW(window, REFRESH, 0, 0) != 0);
}

unsafe extern "system" fn controller_proc(window: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        0x0002 => {
            preferences::close();
            ACTIVE_WINDOW.set(0);
            TARGET.set(None);
            KillTimer(window, 1);
            KillTimer(window, 2);
            destroy_surface();
            Shell_NotifyIconW(2, &mut tray_data(window));
            PostQuitMessage(0);
        }
        0x0113 if wp == 2 => {
            let remaining = TRANSITION_TICKS.get().saturating_sub(1);
            TRANSITION_TICKS.set(remaining);
            if remaining == 0 { KillTimer(window, 2); }
            if !POPUP_ACTIVE.get() { refresh_surface(); }
        }
        0x007E | 0x02E0 | 0x0113 => if !POPUP_ACTIVE.get() { move_panel(window); },
        TRAY => match (lp as u32) & 0xFFFF {
            0x0205 | 0x007B => show_menu(window),
            0x0203 => task_manager(window),
            _ => {}
        },
        RESTORE => {
            move_panel(window);
            if wp != 0 { preferences::open(); }
        }
        REFRESH => {
            REFRESH_PENDING.set(false);
            if !POPUP_ACTIVE.get() { refresh_surface(); }
        }
        NEW_SAMPLE => {
            PANEL.with_borrow_mut(PanelData::update);
            if TARGET.get().is_some() && SURFACE.get() != 0 { InvalidateRect(SURFACE.get(), ptr::null(), 0); }
            preferences::redraw_preview();
        }
        id if id != 0 && id == DESKTOP_RESTART.get() => {
            APPBAR_BOUND.set(false);
            INTEGRATION_DENIED.set(0);
            destroy_surface();
            Shell_NotifyIconW(0, &mut tray_data(window));
            move_panel(window);
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}

unsafe extern "system" fn window_proc(window: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        0x0082 => {
            if SURFACE.get() == window {
                SURFACE.set(0);
                SURFACE_OWNER.set(0);
                APPBAR_BOUND.set(false);
            }
            return DefWindowProcW(window, msg, wp, lp);
        }
        APPBAR if wp == 2 => refresh_surface(),
        0x0005 if wp == 1 && TARGET.get().is_some() && !FULLSCREEN_ACTIVE.get() => {
            if IsIconic(window) != 0 { ShowWindow(window, 4); }
        }
        0x000F => paint(window),
        0x0014 => return 1,
        0x0021 => return 3, // MA_NOACTIVATE
        0x0046 if lp != 0 && TARGET.get().is_some() => {
            let placement = &mut *(lp as *mut WindowPos);
            placement.flags &= if FULLSCREEN_ACTIVE.get() { !SHOW } else { !HIDE };
            return DefWindowProcW(window, msg, wp, lp);
        }
        0x0084 => return 1,
        0x0112 if wp & 0xFFF0 == 0xF020 && TARGET.get().is_some() => {}
        0x0202 => task_manager(ACTIVE_WINDOW.get()),
        0x0205 => show_menu(ACTIVE_WINDOW.get()),
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}

unsafe fn choose_rect(window: Handle, dock: bool) -> Option<Rect> {
    let shell = FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null());
    let mut display = MonitorInfo { size: mem::size_of::<MonitorInfo>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0 };
    if GetMonitorInfoW(MonitorFromWindow(shell, 1), &mut display) == 0 { return None; }
    let dpi_window = if shell == 0 { window } else { shell };
    let dpi = GetDpiForWindow(dpi_window).max(96) as i32;
    let (w, h, gap) = (WIDTH * dpi / 96, HEIGHT * dpi / 96, 7 * dpi / 96);
    let mut bar = Rect::default();
    if shell == 0 || GetWindowRect(shell, &mut bar) == 0 {
        return Some(Rect { left: display.work.right - w - gap, right: display.work.right - gap, top: display.work.bottom - h - gap, bottom: display.work.bottom - gap });
    }
    let screen = display.monitor;
    let visible = Rect { left: bar.left.max(screen.left), top: bar.top.max(screen.top), right: bar.right.min(screen.right), bottom: bar.bottom.min(screen.bottom) };
    let horizontal = bar.width() >= bar.height();
    let actual_thickness = if horizontal { visible.height() } else { visible.width() };
    let full_thickness = if horizontal { bar.height() } else { bar.width() };
    if actual_thickness < 6 || actual_thickness * 2 < full_thickness { return None; }
    if !horizontal {
        let left = if bar.left <= screen.left + 4 { visible.right + gap } else { visible.left - w - gap };
        let bottom = display.work.bottom - gap;
        return Some(Rect { left, right: left + w, top: bottom - h, bottom });
    }
    if visible.width() < w + 2 * gap { return None; }
    let tray = FindWindowExW(shell, 0, wide("TrayNotifyWnd").as_ptr(), ptr::null());
    let mut notification = Rect::default();
    let right = if tray != 0 && GetWindowRect(tray, &mut notification) != 0 { notification.left - gap } else { visible.right - gap };
    let right = right.clamp(visible.left + w + gap, visible.right - gap);
    let (top, height) = if dock && visible.height() >= h - 4 {
        let height = h.min(visible.height());
        (visible.top + (visible.height() - height) / 2, height)
    } else if bar.top <= screen.top + 4 {
        (visible.bottom + gap, h)
    } else {
        (visible.top - h - gap, h)
    };
    Some(Rect { left: right - w, right, top, bottom: top + height })
}

unsafe fn move_panel(window: Handle) {
    let settings = SETTINGS.get();
    let Some(rect) = choose_rect(window, settings.docked) else {
        TARGET.set(None);
        FULLSCREEN_ACTIVE.set(false);
        hide_surface();
        return;
    };
    let shell = FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null());
    let mut bounds = Rect::default();
    let owner = if settings.docked && shell != 0 && shell != INTEGRATION_DENIED.get() &&
        GetWindowRect(shell, &mut bounds) != 0 && rect.left >= bounds.left && rect.top >= bounds.top &&
        rect.right <= bounds.right && rect.bottom <= bounds.bottom { shell } else { 0 };
    if SURFACE.get() == 0 || IsWindow(SURFACE.get()) == 0 || SURFACE_OWNER.get() != owner {
        TARGET.set(None);
        destroy_surface();
        if owner != 0 && make_surface(owner) == 0 {
            INTEGRATION_DENIED.set(owner);
        }
        if SURFACE.get() == 0 && make_surface(0) == 0 { return; }
    }
    TARGET.set(Some(rect));
    refresh_surface();
}

unsafe fn make_surface(owner: Handle) -> Handle {
    // The layered child has separate composition from Explorer's background.
    let (style, ex) = if owner == 0 { (0x80000000, 0x08000088) } else { (0x44000000, 0x08080000) };
    let surface = CreateWindowExW(ex, wide(CLASS).as_ptr(), wide(TITLE).as_ptr(), style,
        0, 0, WIDTH, HEIGHT, owner, 0, INSTANCE.get(), ptr::null_mut());
    if surface != 0 {
        if owner != 0 && (GetAncestor(surface, 1) != owner || SetLayeredWindowAttributes(surface, 0, 255, 2) == 0) {
            DestroyWindow(surface);
            return 0;
        }
        SURFACE.set(surface);
        SURFACE_OWNER.set(owner);
        initialize_overlay(surface, owner == 0);
    }
    surface
}

unsafe fn destroy_surface() {
    let surface = SURFACE.replace(0);
    SURFACE_OWNER.set(0);
    if surface != 0 {
        if APPBAR_BOUND.replace(false) { SHAppBarMessage(1, &mut appbar_data(surface)); }
        if IsWindow(surface) != 0 { DestroyWindow(surface); }
    }
}

unsafe fn refresh_surface() {
    let Some(rect) = TARGET.get() else { return; };
    let surface = SURFACE.get();
    if surface != 0 {
        let fullscreen = fullscreen_covers(rect);
        FULLSCREEN_ACTIVE.set(fullscreen);
        if fullscreen { hide_surface(); }
        else { ensure_visible(surface, rect); }
    }
}

unsafe fn hide_surface() {
    let surface = SURFACE.get();
    if surface != 0 && IsWindowVisible(surface) != 0 {
        SetWindowPos(surface, 0, 0, 0, 0, 0, KEEP_RECT | HIDE | NO_ACTIVATE | 0x0004);
    }
}

unsafe fn fullscreen_covers(target: Rect) -> bool {
    let foreground = GetForegroundWindow();
    if foreground == 0 || foreground == SURFACE.get() || foreground == GetShellWindow() ||
        foreground == GetDesktopWindow() || IsWindowVisible(foreground) == 0 || IsIconic(foreground) != 0 {
        return false;
    }
    let monitor = MonitorFromWindow(foreground, 0);
    let mut display: MonitorInfo = mem::zeroed();
    display.size = mem::size_of::<MonitorInfo>() as u32;
    if monitor == 0 || GetMonitorInfoW(monitor, &mut display) == 0 || !display.monitor.overlaps(target) {
        return false;
    }
    let mut class = [0; 32];
    let length = GetClassNameW(foreground, class.as_mut_ptr(), class.len() as i32).max(0) as usize;
    // Show Desktop can activate an Explorer desktop worker that spans the monitor.
    if ["WorkerW", "Progman", "Shell_TrayWnd", "Shell_SecondaryTrayWnd"].iter()
        .any(|name| name.encode_utf16().eq(class[..length].iter().copied())) {
        return false;
    }
    let mut client = Rect::default();
    if GetClientRect(foreground, &mut client) == 0 { return false; }
    MapWindowPoints(foreground, 0, ptr::addr_of_mut!(client).cast(), 2);
    let screen = display.monitor;
    // Use client bounds so maximized title-bar windows and invisible frame margins
    // are not mistaken for fullscreen content.
    client.left <= screen.left && client.top <= screen.top &&
        client.right >= screen.right && client.bottom >= screen.bottom
}

unsafe fn ensure_visible(window: Handle, rect: Rect) {
    if IsIconic(window) != 0 { ShowWindow(window, 4); }
    let mut actual = Rect::default();
    let same_place = GetWindowRect(window, &mut actual) != 0 && actual == rect;
    let visible = IsWindowVisible(window) != 0;
    if visible && same_place && !covered(window, rect) { return; }
    let show = if visible { 0 } else { SHOW };
    let keep = if same_place { KEEP_RECT } else { 0 };
    let host = SURFACE_OWNER.get();
    let mut origin = Point { x: rect.left, y: rect.top };
    if host != 0 { MapWindowPoints(0, host, &mut origin, 1); }
    SetWindowPos(window, if host == 0 { TOPMOST } else { 0 }, origin.x, origin.y,
        rect.width(), rect.height(), NO_ACTIVATE | NO_OWNER_ORDER | show | keep);
}

unsafe fn covered(window: Handle, target: Rect) -> bool {
    let mut above = GetWindow(window, 3);
    while above != 0 {
        let mut rect = Rect::default();
        let mut cloaked = 0_u32;
        if IsWindowVisible(above) != 0 && IsIconic(above) == 0 && GetWindowRect(above, &mut rect) != 0 &&
            target.overlaps(rect) && (DwmGetWindowAttribute(above, 14, ptr::addr_of_mut!(cloaked).cast(), 4) != 0 || cloaked == 0) {
            return true;
        }
        above = GetWindow(above, 3);
    }
    false
}

unsafe fn task_manager(window: Handle) {
    let mut path = [0_u16; 512];
    let length = GetSystemDirectoryW(path.as_mut_ptr(), path.len() as u32) as usize;
    let tail = wide("\\Taskmgr.exe");
    if length == 0 || length + tail.len() > path.len() { return; }
    path[length..length + tail.len()].copy_from_slice(&tail);
    use std::os::windows::ffi::OsStringExt;
    let executable = std::ffi::OsString::from_wide(&path[..length + tail.len() - 1]);
    if std::process::Command::new(executable).spawn().is_err() {
        ShellExecuteW(window, ptr::null(), path.as_ptr(), ptr::null(), ptr::null(), 1);
    }
}

unsafe fn show_menu(window: Handle) {
    let menu = CreatePopupMenu();
    if menu == 0 { return; }
    for (id, label) in [(6, "Personalizar…"), (5, "Sair")] {
        AppendMenuW(menu, 0, id, wide(label).as_ptr());
    }
    let mut mouse = Point::default();
    GetCursorPos(&mut mouse);
    POPUP_ACTIVE.set(true);
    let surface = SURFACE.get();
    if surface != 0 { SetForegroundWindow(surface); }
    let chosen = TrackPopupMenu(menu, 0x0102, mouse.x, mouse.y, 0, window, ptr::null());
    POPUP_ACTIVE.set(false);
    PostMessageW(window, 0, 0, 0);
    DestroyMenu(menu);
    match chosen {
        5 => { DestroyWindow(window); }
        6 => preferences::open(),
        _ => {}
    }
}

const fn rgb(r: u32, g: u32, b: u32) -> u32 { r | (g << 8) | (b << 16) }
const ACCENT: [u32; 5] = [rgb(244,139,130), rgb(188,165,255), rgb(245,149,207), rgb(137,196,218), rgb(242,171,102)];
const WHITE: u32 = rgb(249, 250, 252);

unsafe fn paint(window: Handle) {
    let mut paint: Paint = mem::zeroed();
    let dc = BeginPaint(window, &mut paint);
    let mut client = Rect::default();
    if dc != 0 && GetClientRect(window, &mut client) != 0 && client.width() > 0 && client.height() > 0 {
        let buffer = CreateCompatibleDC(dc);
        let bitmap = if buffer != 0 { CreateCompatibleBitmap(dc, client.width(), client.height()) } else { 0 };
        let use_buffer = bitmap != 0;
        let target = if use_buffer { buffer } else { dc };
        let previous = if use_buffer { SelectObject(buffer, bitmap) } else { 0 };
        let dpi = GetDpiForWindow(window).max(96) as i32;
        PANEL.with_borrow_mut(|data| draw_panel(target, client, dpi, data));
        if use_buffer {
            BitBlt(dc, 0, 0, client.width(), client.height(), buffer, 0, 0, 0x00CC0020);
            SelectObject(buffer, previous);
            DeleteObject(bitmap);
        }
        if buffer != 0 { DeleteDC(buffer); }
    }
    EndPaint(window, &paint);
}

unsafe fn draw_panel(dc: Handle, client: Rect, dpi: i32, data: &mut PanelData) {
    let appearance = preferences::appearance();
    let fonts = data.fonts(dc, dpi);
    let previous_font = SelectObject(dc, if fonts[0] == 0 { GetStockObject(17) } else { fonts[0] });
    let previous_pen = SelectObject(dc, GetStockObject(19));
    let previous_brush = SelectObject(dc, GetStockObject(18));
    SetBkMode(dc, 1);
    fill(dc, client, appearance.background());
    let x = |value: i32| client.left + value * client.width() / WIDTH;
    let y = |value: i32| client.top + value * client.height() / HEIGHT;
    for index in 0..5 {
        let left = 3 + index as i32 * 45;
        let width = if index < 4 { 42 } else { 82 };
        let accent = appearance.colors[index];
        let tile = Rect { left: x(left), right: x(left + width), top: y(3), bottom: y(33) };
        fill(dc, tile, preferences::mix(appearance.background(), accent, 9));
        let values = &data.history[index];
        let ceiling = if index < 4 { 100 } else { values.iter().copied().max().unwrap_or(0).max(4096) };
        let mut points = [Point::default(); HISTORY + 2];
        for (i, point) in points[..HISTORY].iter_mut().enumerate() {
            let value = values[(data.next + i) % HISTORY];
            *point = Point {
                x: tile.left + (tile.width() - 1) * i as i32 / (HISTORY as i32 - 1),
                y: tile.bottom - 2 - (value.saturating_mul((tile.height() - 6).max(0) as u64) / ceiling) as i32,
            };
        }
        points[HISTORY] = Point { x: tile.right - 1, y: tile.bottom - 1 };
        points[HISTORY + 1] = Point { x: tile.left, y: tile.bottom - 1 };
        if appearance.graphs {
            let tint = preferences::mix(appearance.background(), accent, 24);
            SetDCPenColor(dc, tint);
            SetDCBrushColor(dc, tint);
            Polygon(dc, points.as_ptr(), points.len() as i32);
            SetDCPenColor(dc, preferences::mix(appearance.background(), accent, 57));
            Polyline(dc, points.as_ptr(), HISTORY as i32);
        }

        if index < 4 {
            let text = data.display.percent[index].map_or_else(|| "—".into(), |value| format!("{value}%"));
            put(dc, fonts[0], x(left + 4), y(5), appearance.text(), ["CPU", "RAM", "GPU", "DISCO"][index]);
            put(dc, fonts[1], x(left + 4), y(15), appearance.text(), &text);
        } else {
            put(dc, fonts[2], x(left + 5), y(4), accent, "↓");
            put(dc, fonts[2], x(left + 5), y(17), accent, "↑");
            put(dc, fonts[2], x(left + 18), y(4), appearance.text(), &rate(data.display.download));
            put(dc, fonts[2], x(left + 18), y(17), appearance.text(), &rate(data.display.upload));
        }
    }
    SelectObject(dc, previous_font);
    SelectObject(dc, previous_pen);
    SelectObject(dc, previous_brush);
}

unsafe fn ui_font(height: i32, weight: i32) -> Handle {
    named_font(height, weight, &wide("Segoe UI"))
}

unsafe fn named_font(height: i32, weight: i32, family: &[u16]) -> Handle {
    // Prefer TrueType and ClearType for text painted at the monitor's native pixel size.
    CreateFontW(-height, 0, 0, 0, weight, 0, 0, 0, 1, 4, 0, 5, 0, family.as_ptr())
}

unsafe fn fill(dc: Handle, rect: Rect, color: u32) {
    SetDCBrushColor(dc, color);
    FillRect(dc, &rect, GetStockObject(18));
}
unsafe fn put(dc: Handle, font: Handle, x: i32, y: i32, color: u32, text: &str) {
    if font != 0 { SelectObject(dc, font); }
    SetTextColor(dc, color);
    let mut chars = [0; 96];
    let count = text.encode_utf16().zip(chars.iter_mut()).map(|(ch, slot)| *slot = ch).count();
    TextOutW(dc, x, y, chars.as_ptr(), count as i32);
}
fn rate(value: Option<u64>) -> String {
    let Some(value) = value else { return "—".into(); };
    if value < 1000 { return format!("{value} B/s"); }
    for (unit, divisor) in [("GB/s", 1_000_000_000), ("MB/s", 1_000_000), ("KB/s", 1000)] {
        if value >= divisor {
            let tenths = value.saturating_mul(10) / divisor;
            return format!("{},{} {unit}", tenths / 10, tenths % 10);
        }
    }
    "—".into()
}

unsafe fn make_icon(instance: Handle) -> Handle {
    const SIZE: usize = 16;
    let mut mask = [0_u8; SIZE * 2];
    let mut pixels = [0_u8; SIZE * SIZE * 4];
    let chart = [11, 11, 10, 9, 8, 9, 10, 9, 8, 7, 6, 5];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let edge = x == 0 || y == 0 || x == SIZE - 1 || y == SIZE - 1;
            let inside = (2..14).contains(&x);
            let graph = inside && (y == chart[x - 2] || y == chart[x - 2] + 1);
            let shade = if graph { 249 } else if inside && y > chart[x - 2] && y < 13 { 79 } else { 26 };
            let pixel = ((SIZE - y - 1) * SIZE + x) * 4;
            pixels[pixel..pixel + 4].copy_from_slice(&[shade, shade, shade, if edge { 0 } else { 255 }]);
            if edge { mask[(SIZE - y - 1) * 2 + x / 8] |= 0x80 >> (x % 8); }
        }
    }
    CreateIcon(instance, SIZE as i32, SIZE as i32, 1, 32, mask.as_ptr(), pixels.as_ptr())
}
