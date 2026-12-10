use crate::{draw_panel, fill, put, rgb, ui_font, win::*, PanelData, ACCENT, ICON, INSTANCE, PANEL, SURFACE, WHITE};
use std::{cell::{Cell, RefCell}, fs, io, mem, path::{Path, PathBuf}, ptr, time::Instant};

const WINDOW_CLASS: &str = "StatsBar.Appearance";
const WIDTH: i32 = 682;
const HEIGHT: i32 = 527;
const STYLE: u32 = 0x02CA0000; // Exclude native child controls from the parent's paint region.
const EDIT: i32 = 200;
const APPLY: i32 = 201;
const GRAPHS: i32 = 202;
const RESET: i32 = 203;
const CLOSE: i32 = 204;
const STARTUP: i32 = 207;
const FONT_MENU: i32 = 208;
const CHOOSE_FONT: i32 = 209;
const IMPORT_FONT: i32 = 210;
const DEFAULT_FONT: i32 = 211;
const PANEL_SWITCHES: [(i32, &str); 2] = [
    (STARTUP, "Iniciar com o Windows"), (GRAPHS, "Gráficos"),
];
const SLOT: i32 = 100;
const LABELS: [&str; 7] = ["CPU", "RAM", "GPU", "Disco", "Rede", "Fundo", "Texto"];
const BG: u32 = rgb(20, 21, 24);
const CARD: u32 = rgb(29, 31, 36);
const EDGE: u32 = rgb(48, 51, 58);
const MUTED: u32 = rgb(165, 170, 180);
const SELECTED_BG: u32 = rgb(43, 49, 60);
const SELECTED_EDGE: u32 = rgb(64, 73, 89);
const FOCUS_EDGE: u32 = rgb(119, 125, 138);
const EMPHASIS: u32 = rgb(238, 240, 244);
const SELECTION_ACCENT: u32 = rgb(153, 188, 235);
const MOTION_TIMER: usize = 3;
const HOVER_BG: u32 = rgb(37, 40, 47);
const SELECTED_HOVER_BG: u32 = rgb(53, 60, 74);
const PRESSED_BG: u32 = rgb(64, 72, 86);
const GRAPH_GREEN: u32 = rgb(83, 211, 151);
const HEX_FIELD: u32 = rgb(25, 27, 32);
const HEX_FOCUS: u32 = rgb(125, 159, 207);
const EN_SETFOCUS: usize = 0x0100;
const EN_KILLFOCUS: usize = 0x0200;

#[derive(Clone, Copy)]
struct Response {
    from: f32,
    to: f32,
    timing: Option<(Instant, f32)>,
}
impl Response {
    const IDLE: Self = Self { from: 0.0, to: 0.0, timing: None };

    fn amount(self, now: Instant) -> f32 {
        self.timing.map_or(self.to, |(started, seconds)| {
            let progress = (now.duration_since(started).as_secs_f32() / seconds).min(1.0);
            self.from + (self.to - self.from) * settle(progress)
        })
    }

    fn retarget(&mut self, active: bool, now: Instant, seconds: f32, minimum: f32) -> bool {
        let to = if active { 1.0 } else { 0.0 };
        if self.to == to { return false; }
        self.from = self.amount(now).max(minimum);
        self.to = to;
        self.timing = (seconds > 0.0).then_some((now, seconds));
        true
    }

    fn tick(&mut self, now: Instant) -> bool {
        let Some((started, seconds)) = self.timing else { return false; };
        if now.duration_since(started).as_secs_f32() >= seconds { self.timing = None; }
        true
    }
}

#[derive(Clone, Copy)]
struct RowResponse { hover: Response, press: Response }
impl RowResponse {
    const IDLE: Self = Self { hover: Response::IDLE, press: Response::IDLE };
}

#[derive(Clone, Copy)]
struct Animation {
    started: Instant,
    from_rows: [u32; LABELS.len()],
    selected: usize,
    from_color: u32,
    to_color: u32,
    from_picker: Hsv,
    to_picker: Hsv,
    indicator_changed: bool,
}
impl Animation {
    fn progress(self, now: Instant) -> f32 { (now.duration_since(self.started).as_secs_f32() / 0.30).clamp(0.0, 1.0) }
    fn amount(self, now: Instant) -> u32 {
        (100.0 * settle(self.progress(now))).round() as u32
    }
    fn row(self, index: usize, now: Instant) -> u32 {
        let amount = self.amount(now);
        let target = if self.selected == index { 100 } else { 0 };
        (self.from_rows[index] * (100 - amount) + target * amount) / 100
    }
    fn color(self, now: Instant) -> u32 { mix(self.from_color, self.to_color, self.amount(now)) }
    fn picker(self, now: Instant) -> Hsv {
        let fraction = settle(self.progress(now));
        let from = self.from_picker;
        let to = self.to_picker;
        let arc = (to.hue - from.hue + 0.5).rem_euclid(1.0) - 0.5;
        Hsv {
            hue: (from.hue + arc * fraction).rem_euclid(1.0),
            saturation: from.saturation + (to.saturation - from.saturation) * fraction,
            value: from.value + (to.value - from.value) * fraction,
        }
    }
}

fn settle(progress: f32) -> f32 {
    // Critically damped spring with a precise final frame.
    let time = progress * 7.0;
    (1.0 - (1.0 + time) * (-time).exp()) / (1.0 - 8.0 * (-7.0_f32).exp())
}

#[derive(Clone, Copy)]
pub struct Appearance { pub colors: [u32; 7], pub graphs: bool }
impl Appearance {
    pub fn background(self) -> u32 { self.colors[5] }
    pub fn text(self) -> u32 { self.colors[6] }
}
const DEFAULT: Appearance = Appearance {
    colors: [ACCENT[0], ACCENT[1], ACCENT[2], ACCENT[3], ACCENT[4], rgb(24, 26, 32), WHITE],
    graphs: true,
};

#[derive(Clone, Copy)]
enum Notice { None, Saved, Invalid, StartupError, StartupPathTooLong }
#[derive(Clone, Copy, PartialEq, Eq)]
enum Drag { Hue, Shade }
#[derive(Clone, Copy)]
struct Grip {
    target: Drag,
    started: Instant,
    from: f32,
    to: f32,
}
impl Grip {
    fn progress(self, now: Instant) -> f32 {
        let duration = if self.to > 1.0 { 0.105 } else { 0.19 };
        (now.duration_since(self.started).as_secs_f32() / duration).clamp(0.0, 1.0)
    }
    fn scale(self, now: Instant) -> f32 { self.from + (self.to - self.from) * settle(self.progress(now)) }
}
#[derive(Clone, Copy)]
struct Hsv { hue: f32, saturation: f32, value: f32 }
impl Hsv {
    fn from_color(color: u32) -> Self {
        let [r, g, b] = [color & 255, color >> 8 & 255, color >> 16 & 255].map(|c| c as f32 / 255.0);
        let value = r.max(g).max(b);
        let delta = value - r.min(g).min(b);
        let hue = if delta == 0.0 { 0.0 } else {
            let sector = if value == r { (g - b) / delta }
                else if value == g { (b - r) / delta + 2.0 }
                else { (r - g) / delta + 4.0 };
            (sector / 6.0).rem_euclid(1.0)
        };
        Self { hue, saturation: if value == 0.0 { 0.0 } else { delta / value }, value }
    }
    fn color(self) -> u32 {
        let hue = self.hue.rem_euclid(1.0) * 6.0;
        let chroma = self.value * self.saturation;
        let x = chroma * (1.0 - (hue.rem_euclid(2.0) - 1.0).abs());
        let [r, g, b] = match hue as i32 {
            0 => [chroma, x, 0.0], 1 => [x, chroma, 0.0], 2 => [0.0, chroma, x],
            3 => [0.0, x, chroma], 4 => [x, 0.0, chroma], _ => [chroma, 0.0, x],
        };
        let channel = |c: f32| ((c + (self.value - chroma)) * 255.0).round() as u32;
        rgb(channel(r), channel(g), channel(b))
    }
}
struct Spectra { ring: Vec<u32>, shade: Vec<u32>, shade_row: Vec<u32>, shade_hue: f32, dpi: i32 }
struct MarkerLayer { dc: Handle, bitmap: Handle, previous: Handle, bits: *mut u32, size: i32 }
impl Drop for MarkerLayer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.previous);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
        }
    }
}
thread_local! {
    static APPEARANCE: Cell<Appearance> = const { Cell::new(DEFAULT) };
    static WINDOW: Cell<Handle> = const { Cell::new(0) };
    static REGISTERED: Cell<bool> = const { Cell::new(false) };
    static SELECTED: Cell<usize> = const { Cell::new(0) };
    static DPI: Cell<i32> = const { Cell::new(96) };
    static FONTS: Cell<[Handle; 3]> = const { Cell::new([0; 3]) };
    static NOTICE: Cell<Notice> = const { Cell::new(Notice::None) };
    static STARTUP_ENABLED: Cell<bool> = const { Cell::new(false) };
    static PREVIEW: RefCell<PanelData> = RefCell::new(PanelData::new());
    static PICKED: Cell<Hsv> = const { Cell::new(Hsv { hue: 0.0, saturation: 0.0, value: 1.0 }) };
    static DRAG: Cell<Option<Drag>> = const { Cell::new(None) };
    static SPECTRA: RefCell<Option<Spectra>> = const { RefCell::new(None) };
    static MARKER_LAYER: RefCell<Option<MarkerLayer>> = const { RefCell::new(None) };
    static MOTION: Cell<bool> = const { Cell::new(false) };
    static ANIMATION: Cell<Option<Animation>> = const { Cell::new(None) };
    static GRIP: Cell<Option<Grip>> = const { Cell::new(None) };
    static ROWS: RefCell<[RowResponse; LABELS.len() + PANEL_SWITCHES.len()]> = const {
        RefCell::new([RowResponse::IDLE; LABELS.len() + PANEL_SWITCHES.len()])
    };
    static SWITCH_MOTION: Cell<[Response; PANEL_SWITCHES.len()]> = const {
        Cell::new([Response::IDLE; PANEL_SWITCHES.len()])
    };
    static MOTION_TIMER_RUNNING: Cell<bool> = const { Cell::new(false) };
}

pub fn appearance() -> Appearance { APPEARANCE.get() }

fn config_paths() -> [Option<PathBuf>; 2] {
    let profile = std::env::var_os("LOCALAPPDATA")
        .filter(|base| !base.is_empty())
        .map(|base| PathBuf::from(base).join("StatsBar").join("appearance.ini"));
    let portable = std::env::current_exe().ok().map(|exe| exe.with_file_name("StatsBar.appearance.ini"));
    [profile, portable]
}

pub fn load() {
    use std::io::Read;
    let mut files = config_paths().map(|path| path.and_then(|path| {
        let file = fs::File::open(path).ok()?;
        Some((file.metadata().and_then(|data| data.modified()).ok(), file))
    }));
    // Prefer the newest copy if write access changed between runs.
    if files[1].as_ref().and_then(|(time, _)| *time) > files[0].as_ref().and_then(|(time, _)| *time) {
        files.swap(0, 1);
    }
    let Some(contents) = files.into_iter().flatten().find_map(|(_, file)| {
        let mut contents = String::new();
        file.take(160 * 1024).read_to_string(&mut contents).ok()?;
        Some(contents)
    }) else { return; };
    let mut values = DEFAULT;
    let mut family = "";
    let mut font_file = None;
    let keys = ["cpu", "ram", "gpu", "disk", "network", "background", "text"];
    for (key, value) in contents.lines().filter_map(|line| line.split_once('=')) {
        if let Some(index) = keys.iter().position(|name| *name == key) {
            if let Some(color) = parse_hex(value) { values.colors[index] = color; }
        } else if key == "graphs" {
            if value == "0" || value == "1" { values.graphs = value == "1"; }
        } else if key == "font" {
            family = value;
        } else if key == "font_file" {
            font_file = Some(value);
        }
    }
    APPEARANCE.set(values);
    crate::panel_font::restore(family, font_file);
}

fn save(path: &Path, value: Appearance) -> io::Result<()> {
    let parent = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    fs::create_dir_all(parent)?;
    let mut body = String::new();
    for (key, color) in ["cpu", "ram", "gpu", "disk", "network", "background", "text"].into_iter().zip(value.colors) {
        use std::fmt::Write;
        let _ = writeln!(body, "{key}={}", hex(color));
    }
    body.push_str(if value.graphs { "graphs=1\n" } else { "graphs=0\n" });
    crate::panel_font::append_settings(&mut body);
    let temp = path.with_extension(format!("{}.tmp", std::process::id()));
    let result = fs::write(&temp, body).and_then(|()| fs::rename(&temp, path));
    if result.is_err() { let _ = fs::remove_file(temp); }
    result
}

fn parse_hex(raw: &str) -> Option<u32> {
    let value = raw.trim();
    let value = value.strip_prefix('#').unwrap_or(value);
    if value.len() != 6 || !value.bytes().all(|c| c.is_ascii_hexdigit()) { return None; }
    let rgb_value = u32::from_str_radix(value, 16).ok()?;
    Some(rgb(rgb_value >> 16, (rgb_value >> 8) & 255, rgb_value & 255))
}

fn hex(color: u32) -> String {
    format!("#{:02X}{:02X}{:02X}", color & 255, color >> 8 & 255, color >> 16 & 255)
}

pub fn mix(from: u32, to: u32, percent: u32) -> u32 {
    let channel = |shift: u32| (((from >> shift & 255) * (100 - percent) + (to >> shift & 255) * percent) / 100_u32) << shift;
    channel(0) | channel(8) | channel(16)
}

fn scaled(value: i32) -> i32 { (value * DPI.get() + 48) / 96 }
fn rect(x: i32, y: i32, width: i32, height: i32) -> Rect {
    Rect { left: scaled(x), top: scaled(y), right: scaled(x + width), bottom: scaled(y + height) }
}

pub unsafe fn open() {
    let prev = WINDOW.get();
    if prev != 0 {
        ShowWindow(prev, 9);
        SetForegroundWindow(prev);
        return;
    }
    let class_name = wide(WINDOW_CLASS);
    if !REGISTERED.get() {
        let class = Class {
            style: 0, proc: Some(proc), cls_extra: 0, wnd_extra: 0, instance: INSTANCE.get(),
            icon: ICON.get(), cursor: LoadCursorW(0, 32512 as *const u16), background: 0,
            menu: ptr::null(), name: class_name.as_ptr(),
        };
        if RegisterClassW(&class) == 0 { return; }
        REGISTERED.set(true);
    }
    let surface = SURFACE.get();
    let shell = if surface != 0 { surface } else { FindWindowW(wide("Shell_TrayWnd").as_ptr(), ptr::null()) };
    let dpi = GetDpiForWindow(shell);
    DPI.set(if dpi == 0 { 96 } else { dpi as i32 });
    let mut monitor = MonitorInfo { size: mem::size_of::<MonitorInfo>() as u32, monitor: Rect::default(), work: Rect::default(), flags: 0 };
    let screen = MonitorFromWindow(shell, 1);
    GetMonitorInfoW(screen, &mut monitor);
    let mut outer = rect(0, 0, WIDTH, HEIGHT);
    AdjustWindowRectExForDpi(&mut outer, STYLE, 0, 0x10000, DPI.get() as u32);
    SELECTED.set(0);
    PICKED.set(Hsv::from_color(APPEARANCE.get().colors[0]));
    NOTICE.set(Notice::None);
    STARTUP_ENABLED.set(crate::startup::enabled().unwrap_or(false));
    let x = monitor.work.left + (monitor.work.width() - outer.width()).max(0) / 2;
    let y = monitor.work.top + (monitor.work.height() - outer.height()).max(0) / 2;
    let window = CreateWindowExW(0x10000, class_name.as_ptr(), wide("StatsBar · Aparência").as_ptr(),
        STYLE, x, y, outer.width(), outer.height(), 0, 0, INSTANCE.get(), ptr::null_mut());
    if window != 0 {
        WINDOW.set(window);
        refresh_motion_preference(window);
        let dark = 1_u32;
        DwmSetWindowAttribute(window, 20, ptr::addr_of!(dark).cast(), 4);
        ShowWindow(window, 5);
        SetForegroundWindow(window);
    }
}

pub unsafe fn close() {
    let window = WINDOW.get();
    if window != 0 { DestroyWindow(window); }
}

pub unsafe fn translate(msg: &mut Message) -> bool {
    let window = WINDOW.get();
    if window == 0 || (msg.window != window && GetAncestor(msg.window, 2) != window) { return false; }
    if msg.id == 0x0100 && msg.wp == 27 {
        DestroyWindow(window);
        return true;
    }
    if msg.id == 0x0100 && msg.wp == 13 && msg.window == GetDlgItem(window, EDIT) {
        apply_hex(window);
        return true;
    }
    IsDialogMessageW(window, msg) != 0
}

pub unsafe fn redraw_preview() {
    let window = WINDOW.get();
    if window != 0 { InvalidateRect(window, &rect(293, 84, 343, 50), 0); }
}

fn slots() -> impl Iterator<Item=(i32, &'static str, Rect)> {
    LABELS.into_iter().enumerate().map(|(i, label)| {
        let y = if i < 5 { 103 + i as i32 * 37 } else { 313 + (i as i32 - 5) * 37 };
        (SLOT + i as i32, label, rect(25, y, 189, 33))
    })
}
fn wheel_bounds() -> Rect { rect(287, 181, 193, 193) }
fn shade_bounds() -> Rect { rect(339, 233, 89, 89) }
fn shade_damage() -> Rect { rect(329, 223, 109, 109) }
fn color_swatch() -> Rect { rect(500, 219, 137, 35) }
fn notice_bounds() -> Rect { rect(277, 387, 374, 18) }
fn edit_bounds() -> Rect { rect(500, 288, 137, 32) }
fn edit_text_bounds() -> Rect { rect(511, 295, 115, 20) }
fn lower() -> [(i32, &'static str, Rect); 6] {
    [
        (APPLY, "Aplicar HEX", rect(500, 330, 137, 33)),
        (STARTUP, PANEL_SWITCHES[0].1, rect(28, 440, 224, 34)),
        (FONT_MENU, "Fonte personalizada…", rect(265, 440, 181, 34)),
        (GRAPHS, PANEL_SWITCHES[1].1, rect(459, 440, 195, 34)),
        (RESET, "Restaurar padrão", rect(390, 484, 152, 34)),
        (CLOSE, "Concluir", rect(554, 484, 97, 34)),
    ]
}

unsafe fn create_controls(window: Handle) {
    FONTS.set(make_fonts());
    SWITCH_MOTION.set(PANEL_SWITCHES.map(|(id, _)| Response {
        to: if panel_option(id) { 1.0 } else { 0.0 }, ..Response::IDLE
    }));
    let create = |class: &str, name: &str, id: i32, bounds: Rect, style, ex| {
        CreateWindowExW(ex, wide(class).as_ptr(), wide(name).as_ptr(), style,
            bounds.left, bounds.top, bounds.width(), bounds.height(), window, id as isize, INSTANCE.get(), ptr::null_mut())
    };
    for (id, name, bounds) in slots() {
        let button = create("BUTTON", name, id, bounds, 0x5001000B, 0);
        if button != 0 {
            SetWindowSubclass(button, row_proc, 0, (id - SLOT) as usize);
        }
    }
    let edit = create("EDIT", &hex(APPEARANCE.get().colors[SELECTED.get()]), EDIT, edit_text_bounds(), 0x50010080, 0);
    if edit != 0 {
        SendMessageW(edit, 0x00C5, 7, 0);
        SendMessageW(edit, 0x0030, FONTS.get()[1] as usize, 0);
        SendMessageW(edit, 0x00D3, 3, 0);
    }
    for (id, name, bounds) in lower() {
        let button = create("BUTTON", name, id, bounds, 0x5001000B, 0);
        if let Some(index) = switch_index(id).filter(|_| button != 0) {
            SetWindowSubclass(button, row_proc, 0, LABELS.len() + index);
        }
    }
    for (id, label) in PANEL_SWITCHES {
        update_switch_caption(window, id, label, panel_option(id));
    }
}

unsafe fn reposition(window: Handle, suggested: Rect) {
    SetWindowPos(window, 0, suggested.left, suggested.top, suggested.width(), suggested.height(), 0x0014);
    let previous_fonts = FONTS.replace(make_fonts());
    for (id, _, placement) in slots().chain(lower()).chain([(EDIT, "", edit_text_bounds())]) {
        let control = GetDlgItem(window, id);
        SetWindowPos(control, 0, placement.left, placement.top, placement.width(), placement.height(), 0x0014);
    }
    SendMessageW(GetDlgItem(window, EDIT), 0x0030, FONTS.get()[1] as usize, 1);
    SendMessageW(GetDlgItem(window, EDIT), 0x00D3, 3, 0);
    for handle in previous_fonts { if handle != 0 { DeleteObject(handle); } }
    repaint(window);
}

unsafe extern "system" fn proc(window: Handle, msg: u32, wp: usize, lp: isize) -> isize {
    match msg {
        0x0001 => create_controls(window),
        0x000F => {
            let mut p: Paint = mem::zeroed();
            let dc = BeginPaint(window, &mut p);
            if dc != 0 && p.rect.width() > 0 && p.rect.height() > 0 {
                paint_buffered(dc, p.rect, |buffer| paint(window, buffer, p.rect));
            }
            EndPaint(window, &p);
        }
        0x0318 => { // WM_PRINTCLIENT
            let mut client = Rect::default();
            if GetClientRect(window, &mut client) != 0 { paint(window, wp as Handle, client); }
        }
        0x0014 => return 1,
        0x002B if lp != 0 => {
            let item = &*(lp as *const DrawItem);
            paint_buffered(item.dc, item.bounds, |buffer| draw_button(buffer, item));
            return 1;
        }
        0x001A => refresh_motion_preference(window),
        0x0113 if wp == MOTION_TIMER => tick_motion(window),
        0x0133 if lp == GetDlgItem(window, EDIT) => {
            let dc = wp as Handle;
            SetTextColor(dc, WHITE);
            SetBkColor(dc, HEX_FIELD);
            SetDCBrushColor(dc, HEX_FIELD);
            return GetStockObject(18);
        }
        0x0111 if wp & 65535 == EDIT as usize && matches!(wp >> 16, EN_SETFOCUS | EN_KILLFOCUS) => {
            InvalidateRect(window, &edit_bounds(), 0);
        }
        0x0111 if wp >> 16 == 0 => command(window, (wp & 65535) as i32),
        0x0201 => {
            let point = mouse(lp);
            let bounds = edit_bounds();
            if point.x >= bounds.left && point.x < bounds.right && point.y >= bounds.top && point.y < bounds.bottom {
                SetFocus(GetDlgItem(window, EDIT));
            } else if let Some(drag) = hit_picker(point) {
                stop_animation(window);
                DRAG.set(Some(drag));
                SetCapture(window);
                animate_grip(window, drag, 1.25);
                update_picker(window, point, drag);
            }
        }
        0x0200 => {
            if let Some(drag) = DRAG.get() { update_picker(window, mouse(lp), drag); }
        }
        0x0202 if DRAG.get().is_some() => {
            if let Some(drag) = DRAG.get() { update_picker(window, mouse(lp), drag); }
            finish_picker(window);
            ReleaseCapture();
        }
        0x0215 => finish_picker(window),
        0x02E0 if lp != 0 => {
            DPI.set((wp & 65535) as i32);
            reposition(window, *(lp as *const Rect));
        }
        0x0010 => { DestroyWindow(window); }
        0x0082 => {
            DRAG.set(None);
            stop_motion_timer(window);
            ANIMATION.set(None);
            GRIP.set(None);
            ROWS.with_borrow_mut(|rows| rows.fill(RowResponse::IDLE));
            SPECTRA.with_borrow_mut(|pixels| *pixels = None);
            MARKER_LAYER.with_borrow_mut(|layer| *layer = None);
            WINDOW.set(0);
            PREVIEW.with_borrow_mut(|preview| preview.drop_fonts());
            for handle in FONTS.replace([0; 3]) {
                if handle != 0 { DeleteObject(handle); }
            }
            return DefWindowProcW(window, msg, wp, lp);
        }
        _ => return DefWindowProcW(window, msg, wp, lp),
    }
    0
}

fn switch_index(id: i32) -> Option<usize> {
    PANEL_SWITCHES.iter().position(|&(control, _)| control == id)
}

fn panel_option(id: i32) -> bool {
    match id {
        GRAPHS => APPEARANCE.get().graphs,
        STARTUP => STARTUP_ENABLED.get(),
        _ => false,
    }
}

unsafe fn update_panel_options(window: Handle) {
    let mut switches = SWITCH_MOTION.get();
    let motion = MOTION.get();
    let seconds = if motion { 0.28 } else { 0.0 };
    let now = Instant::now();
    let mut changed = false;
    for (index, (id, label)) in PANEL_SWITCHES.into_iter().enumerate() {
        let enabled = panel_option(id);
        if switches[index].retarget(enabled, now, seconds, 0.0) {
            changed = true;
            update_switch_caption(window, id, label, enabled);
        }
    }
    if changed && motion && !start_motion_timer(window) {
        for switch in &mut switches { switch.timing = None; }
    }
    SWITCH_MOTION.set(switches);
}

unsafe fn update_switch_caption(window: Handle, id: i32, label: &str, enabled: bool) {
    let state = match (id == GRAPHS, enabled) {
        (true, true) => "ligados",
        (true, false) => "desligados",
        (false, true) => "ativado",
        (false, false) => "desativado",
    };
    let button = GetDlgItem(window, id);
    SetWindowTextW(button, wide(&format!("{label}: {state}")).as_ptr());
    InvalidateRect(button, ptr::null(), 0);
}

unsafe fn repaint(window: Handle) {
    InvalidateRect(window, ptr::null(), 0);
    for (id, _, _) in slots().chain(lower()) {
        InvalidateRect(GetDlgItem(window, id), ptr::null(), 0);
    }
}
unsafe fn select(window: Handle, index: usize) {
    let previous = SELECTED.get();
    animate(window, index, APPEARANCE.get().colors[index]);
    SELECTED.set(index);
    PICKED.set(Hsv::from_color(APPEARANCE.get().colors[index]));
    SetWindowTextW(GetDlgItem(window, EDIT), wide(&hex(APPEARANCE.get().colors[index])).as_ptr());
    for row in [previous, index] { InvalidateRect(GetDlgItem(window, SLOT + row as i32), ptr::null(), 0); }
    InvalidateRect(window, &rect(497, 190, 141, 67), 0);
    InvalidateRect(window, &wheel_bounds(), 0);
    InvalidateRect(window, &notice_bounds(), 0);
}
unsafe fn apply(window: Handle, values: Appearance) {
    let color = values.colors[SELECTED.get()];
    animate(window, SELECTED.get(), color);
    APPEARANCE.set(values);
    save_notice(window);
    PICKED.set(Hsv::from_color(color));
    SetWindowTextW(GetDlgItem(window, EDIT), wide(&hex(color)).as_ptr());
    update_panel_options(window);
    repaint(window);
    if SURFACE.get() != 0 { InvalidateRect(SURFACE.get(), ptr::null(), 0); }
}

unsafe fn save_notice(window: Handle) {
    let appearance = APPEARANCE.get();
    let saved = config_paths().into_iter().flatten().any(|path| save(&path, appearance).is_ok());
    NOTICE.set(if saved { Notice::Saved } else { Notice::None });
    InvalidateRect(window, &notice_bounds(), 0);
}

unsafe fn refresh_motion_preference(window: Handle) {
    let mut enabled = 0_i32;
    MOTION.set(SystemParametersInfoW(0x1042, 0, ptr::addr_of_mut!(enabled).cast(), 0) != 0 && enabled != 0);
    if !MOTION.get() {
        stop_animation(window);
        stop_motion_timer(window);
        SWITCH_MOTION.set(SWITCH_MOTION.get().map(|switch| Response { timing: None, ..switch }));
        for (id, _) in PANEL_SWITCHES { InvalidateRect(GetDlgItem(window, id), ptr::null(), 0); }
        ROWS.with_borrow_mut(|rows| {
            for row in rows {
                row.hover.timing = None;
                row.press.timing = None;
            }
        });
        for (id, _, _) in slots() { InvalidateRect(GetDlgItem(window, id), ptr::null(), 0); }
        if let Some(grip) = GRIP.replace(None) {
            repaint_grip(window, grip.target);
        }
    }
}

unsafe extern "system" fn row_proc(button: Handle, msg: u32, wp: usize, lp: isize, id: usize, index: usize) -> isize {
    match msg {
        0x0200 => {
            let point = mouse(lp);
            let mut bounds = Rect::default();
            GetClientRect(button, &mut bounds);
            let inside = point.x >= 0 && point.x < bounds.right && point.y >= 0 && point.y < bounds.bottom;
            if respond_row(button, index, Some(inside), None) && inside {
                let mut tracking = MouseTracking {
                    size: mem::size_of::<MouseTracking>() as u32, flags: 2, window: button, hover_time: 0,
                };
                TrackMouseEvent(&mut tracking);
            }
        }
        0x02A3 => { respond_row(button, index, Some(false), None); }
        0x0201 | 0x0203 => { respond_row(button, index, None, Some(true)); }
        0x0100 if wp == 0x20 => { respond_row(button, index, None, Some(true)); }
        0x0202 | 0x0215 | 0x001F | 0x0008 => { respond_row(button, index, None, Some(false)); }
        0x0101 if wp == 0x20 => { respond_row(button, index, None, Some(false)); }
        0x0082 => { RemoveWindowSubclass(button, row_proc, id); }
        _ => {}
    }
    DefSubclassProc(button, msg, wp, lp)
}

unsafe fn respond_row(button: Handle, index: usize, hover: Option<bool>, press: Option<bool>) -> bool {
    let motion = MOTION.get();
    let now = Instant::now();
    let (hover_changed, press_changed) = ROWS.with_borrow_mut(|rows| {
        let row = &mut rows[index];
        let hover_changed = hover.is_some_and(|active| row.hover.retarget(active, now, if motion { 0.19 } else { 0.0 }, 0.0));
        let press_changed = press.is_some_and(|active| {
            let seconds = if !motion { 0.0 } else if active { 0.105 } else { 0.22 };
            // Keep the release visible even when down and up land in the same frame.
            let minimum = if motion && !active { 0.65 } else { 0.0 };
            row.press.retarget(active, now, seconds, minimum)
        });
        (hover_changed, press_changed)
    });
    if hover_changed || press_changed {
        let window = WINDOW.get();
        if motion && !start_motion_timer(window) {
            ROWS.with_borrow_mut(|rows| {
                rows[index].hover.timing = None;
                rows[index].press.timing = None;
            });
        }
        InvalidateRect(button, ptr::null(), 0);
    }
    hover_changed
}

unsafe fn tick_motion(window: Handle) {
    let now = Instant::now();
    let (changed, active) = ROWS.with_borrow_mut(|rows| {
        let changed = rows.each_mut().map(|row| {
            let hover = row.hover.tick(now);
            let press = row.press.tick(now);
            hover || press
        });
        let active = rows.iter().any(|row| row.hover.timing.is_some() || row.press.timing.is_some());
        (changed, active)
    });
    let mut switches = SWITCH_MOTION.get();
    let ids = (SLOT..SLOT + LABELS.len() as i32).chain(PANEL_SWITCHES.map(|(id, _)| id));
    for (index, (id, row_changed)) in ids.zip(changed).enumerate() {
        let switch_changed = index.checked_sub(LABELS.len()).is_some_and(|i| switches[i].tick(now));
        if row_changed || switch_changed { InvalidateRect(GetDlgItem(window, id), ptr::null(), 0); }
    }
    SWITCH_MOTION.set(switches);
    if let Some(animation) = ANIMATION.get() {
        if animation.progress(now) >= 1.0 { ANIMATION.set(None); }
        repaint_animation(window, animation);
    }
    let gripping = tick_grip(window, now);
    if !active && !gripping && ANIMATION.get().is_none() && switches.iter().all(|switch| switch.timing.is_none()) {
        stop_motion_timer(window);
    }
}

unsafe fn start_motion_timer(window: Handle) -> bool {
    if MOTION_TIMER_RUNNING.get() { return true; }
    let started = window != 0 && SetTimer(window, MOTION_TIMER, 10, 0) != 0;
    MOTION_TIMER_RUNNING.set(started);
    started
}

unsafe fn stop_motion_timer(window: Handle) {
    if MOTION_TIMER_RUNNING.replace(false) { KillTimer(window, MOTION_TIMER); }
}

unsafe fn animate(window: Handle, selected: usize, color: u32) {
    if !MOTION.get() || DRAG.get().is_some() { return; }
    let now = Instant::now();
    let active = ANIMATION.get();
    let from_rows = std::array::from_fn(|index| active.map_or_else(
        || if SELECTED.get() == index { 100 } else { 0 },
        |animation| animation.row(index, now),
    ));
    let from_color = active.map_or(APPEARANCE.get().colors[SELECTED.get()], |animation| animation.color(now));
    let from_picker = active.map_or(PICKED.get(), |animation| animation.picker(now));
    let to_picker = Hsv::from_color(color);
    if from_rows[selected] == 100 && from_color == color { return; }
    if start_motion_timer(window) {
        ANIMATION.set(Some(Animation {
            started: now, from_rows, selected, from_color, to_color: color,
            from_picker, to_picker, indicator_changed: SELECTED.get() != selected,
        }));
    }
}

unsafe fn repaint_animation(window: Handle, animation: Animation) {
    for (index, from) in animation.from_rows.into_iter().enumerate() {
        let to = if animation.selected == index { 100 } else { 0 };
        if from != to { InvalidateRect(GetDlgItem(window, SLOT + index as i32), ptr::null(), 0); }
    }
    InvalidateRect(window, &rect(497, 190, 141, 67), 0);
    InvalidateRect(window, &wheel_bounds(), 0);
}

unsafe fn stop_animation(window: Handle) {
    if let Some(animation) = ANIMATION.replace(None) {
        repaint_animation(window, animation);
    }
}
unsafe fn set_color(window: Handle, color: u32) {
    let index = SELECTED.get();
    let mut current = APPEARANCE.get();
    current.colors[index] = color;
    apply(window, current);
}

const INNER: f32 = 0.77;

fn mouse(lp: isize) -> Point {
    Point { x: lp as i16 as i32, y: (lp >> 16) as i16 as i32 }
}

fn wheel_coordinates(point: Point) -> (f32, f32) {
    let bounds = wheel_bounds();
    let radius = bounds.width() as f32 / 2.0;
    ((point.x.saturating_sub(bounds.left) as f32 - radius) / radius,
     (point.y.saturating_sub(bounds.top) as f32 - radius) / radius)
}

fn hit_picker(point: Point) -> Option<Drag> {
    let shade = shade_bounds();
    if point.x >= shade.left && point.x < shade.right && point.y >= shade.top && point.y < shade.bottom {
        return Some(Drag::Shade);
    }
    let (x, y) = wheel_coordinates(point);
    (INNER - 0.025..=1.025).contains(&x.hypot(y)).then_some(Drag::Hue)
}

fn angle(x: f32, y: f32) -> f32 { (y.atan2(x) / std::f32::consts::TAU).rem_euclid(1.0) }

unsafe fn update_picker(window: Handle, point: Point, drag: Drag) {
    let previous = PICKED.get();
    let mut hsv = previous;
    match drag {
        Drag::Hue => {
            let (x, y) = wheel_coordinates(point);
            if x.hypot(y) < 0.05 { return; }
            hsv.hue = angle(x, y);
            if hsv.value < 0.03 { hsv.value = 1.0; }
            if hsv.saturation < 0.03 { hsv.saturation = 1.0; }
        }
        Drag::Shade => {
            let shade = shade_bounds();
            hsv.saturation = ((point.x - shade.left) as f32 / (shade.width() - 1) as f32).clamp(0.0, 1.0);
            hsv.value = 1.0 - ((point.y - shade.top) as f32 / (shade.height() - 1) as f32).clamp(0.0, 1.0);
        }
    }
    let hue_changed = hsv.hue != previous.hue;
    let marker_moved = hsv.saturation != previous.saturation || hsv.value != previous.value;
    PICKED.set(hsv);
    let mut current = APPEARANCE.get();
    let index = SELECTED.get();
    let color = hsv.color();
    let color_changed = current.colors[index] != color;
    if color_changed {
        current.colors[index] = color;
        APPEARANCE.set(current);
        SetWindowTextW(GetDlgItem(window, EDIT), wide(&hex(color)).as_ptr());
        InvalidateRect(GetDlgItem(window, SLOT + index as i32), ptr::null(), 0);
        InvalidateRect(window, &color_swatch(), 0);
        redraw_preview();
        if SURFACE.get() != 0 { InvalidateRect(SURFACE.get(), ptr::null(), 0); }
    }
    if !matches!(NOTICE.replace(Notice::None), Notice::None) { InvalidateRect(window, &notice_bounds(), 0); }
    if hue_changed {
        InvalidateRect(window, &wheel_bounds(), 0);
    } else if marker_moved {
        InvalidateRect(window, &shade_damage(), 0);
    }
}

unsafe fn finish_picker(window: Handle) {
    if let Some(drag) = DRAG.replace(None) {
        animate_grip(window, drag, 1.0);
        save_notice(window);
    }
}

unsafe fn repaint_grip(window: Handle, control: Drag) {
    let bounds = match control { Drag::Hue => wheel_bounds(), Drag::Shade => shade_damage() };
    InvalidateRect(window, &bounds, 0);
}

unsafe fn animate_grip(window: Handle, target: Drag, to: f32) {
    if !MOTION.get() { return; }
    let now = Instant::now();
    let mut from = 1.0;
    if let Some(previous) = GRIP.get() {
        if previous.target == target { from = previous.scale(now); }
        else { repaint_grip(window, previous.target); }
    }
    if start_motion_timer(window) {
        GRIP.set(Some(Grip { target, started: now, from, to }));
        repaint_grip(window, target);
    }
}

unsafe fn tick_grip(window: Handle, now: Instant) -> bool {
    let Some(grip) = GRIP.get() else { return false; };
    if grip.from == grip.to { return false; }
    let active = grip.progress(now) < 1.0;
    if !active {
        GRIP.set((grip.to != 1.0).then_some(Grip { from: grip.to, ..grip }));
    }
    repaint_grip(window, grip.target);
    active
}

fn grip_scale(target: Drag, now: Instant) -> f32 {
    GRIP.get().filter(|grip| grip.target == target).map_or(1.0, |grip| grip.scale(now))
}

fn dib_color(color: u32) -> u32 {
    (color & 255) << 16 | color & 0xff00 | (color >> 16 & 255)
}

fn make_ring(width: i32, height: i32) -> Vec<u32> {
    let mut ring = Vec::with_capacity((width * height) as usize);
    let radius_x = width as f32 / 2.0;
    let radius_y = height as f32 / 2.0;
    for y in 0..height {
        for x in 0..width {
            let x = (x as f32 + 0.5 - radius_x) / radius_x;
            let y = (y as f32 + 0.5 - radius_y) / radius_y;
            let distance = x.hypot(y);
            let alpha = ((1.0 - distance).min(distance - INNER) * radius_x + 0.5).clamp(0.0, 1.0);
            let color = if alpha == 0.0 { CARD }
                else { mix(CARD, Hsv { hue: angle(x, y), saturation: 0.84, value: 0.99 }.color(), (alpha * 100.0) as u32) };
            ring.push(dib_color(color));
        }
    }
    ring
}

fn update_gradient(spectra: &mut Spectra, hue: f32, width: i32, height: i32) {
    spectra.shade_hue = hue;
    let tint = Hsv { hue, saturation: 1.0, value: 1.0 }.color();
    let channels = |color: u32| [color & 255, color >> 8 & 255, color >> 16 & 255];
    let pack = |[r, g, b]: [u32; 3]| r << 16 | g << 8 | b;
    spectra.shade_row.clear();
    spectra.shade_row.extend((0..width).map(|x| {
        let max = (width - 1).max(1) as u32;
        let x = x as u32;
        pack(channels(tint).map(|c| 255 - ((255 - c) * x + max / 2) / max))
    }));
    let max = (height - 1).max(1) as u32;
    for (y, row) in spectra.shade.chunks_exact_mut(width as usize).enumerate() {
        let value = max.saturating_sub(y as u32);
        for (pixel, &bright) in row.iter_mut().zip(&spectra.shade_row) {
            // The row is BGR packed, so unpack the corresponding channels in reverse.
            let [b, g, r] = channels(bright).map(|c| (c * value + max / 2) / max);
            *pixel = pack([r, g, b]);
        }
    }
}

unsafe fn draw_bitmap(dc: Handle, target: Rect, pixels: &[u32]) {
    // The palette is already rendered at the monitor's pixel size.
    let (width, height) = (target.width(), target.height());
    let header = [40_i32, width, -height, 1 | (32 << 16), 0, 0, 0, 0, 0, 0];
    StretchDIBits(dc, target.left, target.top, width, height, 0, 0, width, height,
        pixels.as_ptr(), header.as_ptr().cast(), 0, 0x00CC0020);
}

unsafe fn paint_picker(dc: Handle, damage: Rect, now: Instant) {
    let picked = ANIMATION.get().map_or(PICKED.get(), |animation| animation.picker(now));
    let wheel = wheel_bounds();
    let shade = shade_bounds();
    SPECTRA.with_borrow_mut(|cache| {
        if cache.as_ref().is_none_or(|spectra| spectra.dpi != DPI.get()) {
            *cache = Some(Spectra {
                ring: make_ring(wheel.width(), wheel.height()),
                shade: vec![0; (shade.width() * shade.height()) as usize],
                shade_row: Vec::with_capacity(shade.width() as usize), shade_hue: -1.0, dpi: DPI.get(),
            });
        }
        if let Some(spectra) = cache {
            draw_bitmap(dc, wheel, &spectra.ring);
            if damage.overlaps(shade) {
                if spectra.shade_hue != picked.hue {
                    update_gradient(spectra, picked.hue, shade.width(), shade.height());
                }
                draw_bitmap(dc, shade, &spectra.shade);
            }
        }
    });
    let (y, x) = (picked.hue * std::f32::consts::TAU).sin_cos();
    let radius = wheel.width() as f32 * (INNER + 1.0) / 4.0;
    picker_marker(dc, damage, (wheel.left + wheel.right) as f32 * 0.5 + x * radius,
        (wheel.top + wheel.bottom) as f32 * 0.5 + y * radius,
        Hsv { hue: picked.hue, saturation: 1.0, value: 1.0 }.color(), grip_scale(Drag::Hue, now));
    picker_marker(dc, damage, shade.left as f32 + picked.saturation * (shade.width() - 1) as f32,
        shade.top as f32 + (1.0 - picked.value) * (shade.height() - 1) as f32, picked.color(),
        grip_scale(Drag::Shade, now));
}

unsafe fn make_marker_layer(dc: Handle, size: i32) -> Option<MarkerLayer> {
    let header = [40_i32, size, -size, 1 | (32 << 16), 0, 0, 0, 0, 0, 0];
    let mut bits = ptr::null_mut();
    let bitmap = CreateDIBSection(dc, header.as_ptr(), 0, &mut bits, 0, 0);
    let memory_dc = if bitmap != 0 && !bits.is_null() { CreateCompatibleDC(dc) } else { 0 };
    if memory_dc == 0 {
        if bitmap != 0 { DeleteObject(bitmap); }
        return None;
    }
    let previous = SelectObject(memory_dc, bitmap);
    Some(MarkerLayer { dc: memory_dc, bitmap, previous, bits: bits.cast(), size })
}

unsafe fn picker_marker(dc: Handle, damage: Rect, x: f32, y: f32, color: u32, scale: f32) {
    let dpi_scale = DPI.get() as f32 / 96.0;
    let radius = 6.5 * dpi_scale * scale;
    let half = (radius + 1.0).ceil() as i32;
    let size = half * 2 + 1;
    let left = x.floor() as i32 - half;
    let top = y.floor() as i32 - half;
    if !damage.overlaps(Rect { left, top, right: left + size, bottom: top + size }) { return; }
    MARKER_LAYER.with_borrow_mut(|cached| {
        let capacity = (6.5 * dpi_scale * 1.25 + 1.0).ceil() as i32 * 2 + 1;
        if cached.as_ref().is_none_or(|layer| layer.size != capacity) {
            *cached = make_marker_layer(dc, capacity);
        }
        let Some(layer) = cached else {
            let old_pen = SelectObject(dc, GetStockObject(19));
            let old_brush = SelectObject(dc, GetStockObject(18));
            SetDCPenColor(dc, WHITE);
            SetDCBrushColor(dc, color);
            RoundRect(dc, left + 1, top + 1, left + size - 1, top + size - 1, size, size);
            SelectObject(dc, old_pen);
            SelectObject(dc, old_brush);
            return;
        };
        // Finish the previous blend before changing pixels in the shared DIB.
        GdiFlush();
        let pixels = std::slice::from_raw_parts_mut(layer.bits, (layer.size * layer.size) as usize);
        let colors = [color, WHITE, rgb(25, 27, 31)].map(|ink| {
            [(ink & 255) as f32, (ink >> 8 & 255) as f32, (ink >> 16 & 255) as f32]
        });
        for row in 0..size {
            for column in 0..size {
                let dx = (left + column) as f32 - x;
                let dy = (top + row) as f32 - y;
                let edge = radius - (dx * dx + dy * dy).sqrt() + 0.5;
                let outer = edge.clamp(0.0, 1.0);
                let inner = (edge - 2.0 * dpi_scale * scale).clamp(0.0, 1.0);
                let keyline = (edge - 0.7 * dpi_scale * scale).clamp(0.0, 1.0);
                let rgb = std::array::from_fn::<_, 3, _>(|i| {
                    (colors[0][i] * inner + colors[1][i] * (keyline - inner) + colors[2][i] * (outer - keyline)).round() as u32
                });
                pixels[(row * layer.size + column) as usize] =
                    ((outer * 255.0).round() as u32) << 24 | rgb[0] << 16 | rgb[1] << 8 | rgb[2];
            }
        }
        AlphaBlend(dc, left, top, size, size, layer.dc, 0, 0, size, size, 0x01ff0000);
    });
}

unsafe fn apply_hex(window: Handle) {
    let mut text = [0_u16; 12];
    let edit = GetDlgItem(window, EDIT);
    let read = GetWindowTextW(edit, text.as_mut_ptr(), text.len() as i32).max(0) as usize;
    if let Some(value) = parse_hex(&String::from_utf16_lossy(&text[..read])) { set_color(window, value); }
    else {
        NOTICE.set(Notice::Invalid);
        InvalidateRect(window, &notice_bounds(), 0);
        SetFocus(edit);
    }
}
unsafe fn command(window: Handle, id: i32) {
    if (SLOT..SLOT + LABELS.len() as i32).contains(&id) {
        NOTICE.set(Notice::None);
        select(window, (id - SLOT) as usize);
    } else {
        match id {
            FONT_MENU => {
                let menu = CreatePopupMenu();
                if menu == 0 { return; }
                AppendMenuW(menu, 1, 0, wide(&format!("Fonte atual: {}", crate::panel_font::face())).as_ptr());
                for (action, label) in [(CHOOSE_FONT, "Escolher fonte do Windows…"), (IMPORT_FONT, "Carregar arquivo TTF ou OTF…"), (DEFAULT_FONT, "Usar fonte padrão")] {
                    AppendMenuW(menu, 0, action as usize, wide(label).as_ptr());
                }
                let mut anchor = Rect::default();
                GetWindowRect(GetDlgItem(window, FONT_MENU), &mut anchor);
                let chosen = TrackPopupMenu(menu, 0x0102, anchor.left, anchor.bottom, 0, window, ptr::null());
                DestroyMenu(menu);
                if chosen != 0 { command(window, chosen); }
            }
            CHOOSE_FONT | IMPORT_FONT | DEFAULT_FONT => {
                let result = if id == DEFAULT_FONT { Ok(Some(crate::panel_font::Choice::default())) }
                    else { crate::panel_font::choose(window, id == IMPORT_FONT) };
                match result {
                    Ok(Some(value)) => { change_font(value); save_notice(window); }
                    Ok(None) => (),
                    Err(()) => { MessageBoxW(window, wide("Não foi possível carregar a fonte selecionada.").as_ptr(), wide("Fonte do painel").as_ptr(), 0x30); }
                }
            }
            APPLY => apply_hex(window),
            STARTUP => {
                let result = crate::startup::enabled().and_then(|enabled| {
                    STARTUP_ENABLED.set(enabled);
                    crate::startup::set_enabled(!enabled)?;
                    STARTUP_ENABLED.set(!enabled);
                    Ok(())
                });
                NOTICE.set(match result {
                    Ok(()) => Notice::None,
                    Err(error) if error.kind() == io::ErrorKind::InvalidInput => Notice::StartupPathTooLong,
                    Err(_) => Notice::StartupError,
                });
                InvalidateRect(window, &notice_bounds(), 0);
                update_panel_options(window);
            }
            GRAPHS => {
                let appearance = APPEARANCE.get();
                APPEARANCE.set(Appearance { graphs: !appearance.graphs, ..appearance });
                update_panel_options(window);
                redraw_preview();
                if SURFACE.get() != 0 { InvalidateRect(SURFACE.get(), ptr::null(), 0); }
                save_notice(window);
            }
            RESET => {
                change_font(crate::panel_font::Choice::default());
                apply(window, DEFAULT);
            }
            CLOSE => { DestroyWindow(window); }
            _ => {}
        }
    }
}

unsafe fn make_fonts() -> [Handle; 3] {
    [(27, 500), (15, 400), (13, 400)].map(|(height, weight)| ui_font(scaled(height), weight))
}

unsafe fn change_font(value: crate::panel_font::Choice) {
    PANEL.with_borrow_mut(|panel| panel.drop_fonts());
    PREVIEW.with_borrow_mut(|panel| panel.drop_fonts());
    crate::panel_font::set(value);
    redraw_preview();
    if SURFACE.get() != 0 { InvalidateRect(SURFACE.get(), ptr::null(), 0); }
}

unsafe fn switch_thumb(dc: Handle, left: f32, width: f32, track: u32, color: u32) {
    let scale = DPI.get() as f32 / 96.0;
    let top = scaled(10);
    let height = scaled(24) - top;
    let radius = height as f32 / 2.0;
    let left = left * scale;
    let right = left + width * scale;
    for y in 0..height {
        let inset = (0..4).map(|sample| {
            let distance = y as f32 + (sample as f32 + 0.5) / 4.0 - radius;
            radius - (radius * radius - distance * distance).sqrt()
        }).sum::<f32>() / 4.0;
        let start = left + inset;
        let end = right - inset;
        let first = start.ceil() as i32;
        let last = end.floor() as i32;
        let top = top + y;
        fill(dc, Rect { left: first, right: last, top, bottom: top + 1 }, color);
        for (x, coverage) in [(first - 1, first as f32 - start), (last, end - last as f32)] {
            if coverage > 0.0 {
                let edge = mix(track, color, (coverage * 100.0).round() as u32);
                fill(dc, Rect { left: x, right: x + 1, top, bottom: top + 1 }, edge);
            }
        }
    }
}

unsafe fn rounded_layer(dc: Handle, bounds: Rect, backdrop: u32, color: u32, radius: f32) {
    if bounds.width() <= 0 || bounds.height() <= 0 { return; }
    let radius = radius.min(bounds.width().min(bounds.height()) as f32 / 2.0);
    let cap = (radius.ceil() as i32).min(bounds.height() / 2);
    let center = Rect { top: bounds.top + cap, bottom: bounds.bottom - cap, ..bounds };
    fill(dc, center, color);
    for row in 0..cap {
        // Average four vertical samples of the arc and blend its fractional edge pixel.
        let inset = (0..4).map(|sample| {
            let distance = (radius - row as f32 - (sample as f32 + 0.5) / 4.0).max(0.0);
            radius - (radius * radius - distance * distance).sqrt()
        }).sum::<f32>() / 4.0;
        let full = inset.ceil() as i32;
        let edge = mix(backdrop, color, ((full as f32 - inset) * 100.0).round() as u32);
        for y in [bounds.top + row, bounds.bottom - 1 - row] {
            let left = bounds.left + full;
            let right = bounds.right - full;
            fill(dc, Rect { left, right, top: y, bottom: y + 1 }, color);
            if full != 0 {
                fill(dc, Rect { left: left - 1, right: left, top: y, bottom: y + 1 }, edge);
                fill(dc, Rect { left: right, right: right + 1, top: y, bottom: y + 1 }, edge);
            }
        }
    }
}

unsafe fn round(dc: Handle, bounds: Rect, backdrop: u32, color: u32, border: u32, diameter: i32) {
    let radius = scaled(diameter) as f32 / 2.0;
    rounded_layer(dc, bounds, backdrop, border, radius);
    if border != color {
        let inner = Rect {
            left: bounds.left + 1, top: bounds.top + 1,
            right: bounds.right - 1, bottom: bounds.bottom - 1,
        };
        rounded_layer(dc, inner, border, color, (radius - 1.0).max(0.0));
    }
}

unsafe fn paint_buffered(dc: Handle, damage: Rect, draw: impl FnOnce(Handle)) {
    let buffer = CreateCompatibleDC(dc);
    if buffer == 0 { draw(dc); return; }
    let bitmap = CreateCompatibleBitmap(dc, damage.width(), damage.height());
    if bitmap == 0 {
        DeleteDC(buffer);
        draw(dc);
        return;
    }
    let previous = SelectObject(buffer, bitmap);
    SetViewportOrgEx(buffer, -damage.left, -damage.top, ptr::null_mut());
    draw(buffer);
    SetViewportOrgEx(buffer, 0, 0, ptr::null_mut());
    BitBlt(dc, damage.left, damage.top, damage.width(), damage.height(), buffer, 0, 0, 0x00CC0020);
    SelectObject(buffer, previous);
    DeleteObject(bitmap);
    DeleteDC(buffer);
}

unsafe fn paint(window: Handle, dc: Handle, damage: Rect) {
    let mut client = Rect::default();
    GetClientRect(window, &mut client);
    fill(dc, client, BG);
    SetBkMode(dc, 1);
    let now = Instant::now();
    let [title, label, detail] = FONTS.get();
    let previous_font = SelectObject(dc, label);
    if damage.overlaps(rect(25, 24, 210, 376)) {
        put(dc, title, scaled(25), scaled(24), WHITE, "Aparência");
        put(dc, detail, scaled(34), scaled(80), MUTED, "Indicadores");
        put(dc, detail, scaled(34), scaled(289), MUTED, "Painel");
    }
    fill(dc, rect(238, 26, 1, 363), EDGE);
    if damage.overlaps(rect(277, 38, 374, 25)) {
        put(dc, label, scaled(277), scaled(38), WHITE, "Prévia ao vivo");
    }
    let card = |bounds: Rect, interior: Rect| {
        if !damage.overlaps(bounds) { return; }
        if damage.left >= interior.left && damage.right <= interior.right &&
            damage.top >= interior.top && damage.bottom <= interior.bottom {
            fill(dc, damage, CARD);
        } else {
            round(dc, bounds, BG, CARD, EDGE, 22);
        }
    };
    let preview = rect(293, 84, 343, 50);
    card(rect(277, 69, 374, 79), preview);
    if damage.overlaps(preview) {
        PANEL.with_borrow(|live| PREVIEW.with_borrow_mut(|data| {
            data.display = live.display;
            data.history = live.history;
            data.next = live.next;
            draw_panel(dc, preview, scaled(127), data);
        }));
    }
    card(rect(277, 171, 374, 212), rect(287, 181, 353, 193));
    if damage.overlaps(wheel_bounds()) { paint_picker(dc, damage, now); }
    if damage.overlaps(rect(497, 190, 141, 67)) {
        let index = SELECTED.get();
        let field = format!("Cor · {}", LABELS[index]);
        let animation = ANIMATION.get();
        let offset = animation.filter(|animation| animation.indicator_changed)
            .map_or(0, |animation| scaled(5) * (100 - animation.amount(now)) as i32 / 100);
        put(dc, label, scaled(500), scaled(192) + offset, WHITE, &field);
        let value = APPEARANCE.get().colors[index];
        let animated_color = animation.map_or(value, |animation| animation.color(now));
        round(dc, color_swatch(), CARD, animated_color, mix(animated_color, WHITE, 25), 14);
    }
    if damage.overlaps(rect(500, 268, 137, 20)) {
        put(dc, detail, scaled(500), scaled(268), MUTED, "Código HEX");
    }
    if damage.overlaps(edit_bounds()) {
        let edit = GetDlgItem(window, EDIT);
        let border = if edit != 0 && GetFocus() == edit { HEX_FOCUS } else { EDGE };
        round(dc, edit_bounds(), CARD, HEX_FIELD, border, 16);
    }
    if damage.overlaps(notice_bounds()) {
        let (text, color) = match NOTICE.get() {
            Notice::None => ("", MUTED),
            Notice::Saved => ("Preferências salvas.", rgb(133, 216, 180)),
            Notice::Invalid => ("Use um HEX de 6 dígitos, como #86A7FF.", rgb(248, 166, 153)),
            Notice::StartupError => ("Não foi possível alterar a inicialização no Windows.", rgb(248, 166, 153)),
            Notice::StartupPathTooLong => ("Mova o StatsBar para um caminho mais curto.", rgb(248, 166, 153)),
        };
        put(dc, detail, scaled(277), scaled(389), color, text);
    }
    fill(dc, rect(25, 406, 626, 1), EDGE);
    if damage.overlaps(rect(25, 416, 140, 20)) {
        put(dc, detail, scaled(25), scaled(416), MUTED, "Opções do painel");
    }
    SelectObject(dc, previous_font);
}

unsafe fn draw_button(dc: Handle, item: &DrawItem) {
    let bounds = item.bounds;
    let id = item.control_id as i32;
    let old_font = SelectObject(dc, FONTS.get()[1]);
    let old_mode = SetBkMode(dc, 1);
    let old_text = SetTextColor(dc, WHITE);
    let keyboard_focus = item.state & 0x10 != 0 && item.state & 0x0200 == 0;
    fill(dc, bounds, BG);
    if (SLOT..SLOT + LABELS.len() as i32).contains(&id) {
        let index = (id - SLOT) as usize;
        let selected = index == SELECTED.get();
        let now = Instant::now();
        let amount = ANIMATION.get().map_or(if selected { 100 } else { 0 }, |animation| animation.row(index, now));
        let (hover, press) = ROWS.with_borrow(|rows| (rows[index].hover.amount(now), rows[index].press.amount(now)));
        let hover = (hover * 100.0).round() as u32;
        let press_amount = (press * 100.0).round() as u32;
        let compression = if MOTION.get() { press } else { 0.0 };
        let inset = (scaled(3) as f32 * compression).round() as i32;
        let offset = (scaled(2) as f32 * compression).round() as i32;
        let border = mix(mix(BG, EDGE, hover), SELECTED_EDGE, amount);
        let border = if keyboard_focus && !selected { FOCUS_EDGE } else { mix(border, SELECTED_EDGE, press_amount) };
        let normal = mix(BG, SELECTED_BG, amount);
        let highlighted = mix(HOVER_BG, SELECTED_HOVER_BG, amount);
        let background = mix(mix(normal, highlighted, hover), PRESSED_BG, press_amount);
        if amount != 0 || hover != 0 || press_amount != 0 || keyboard_focus {
            let surface = Rect {
                left: bounds.left + inset, top: bounds.top + offset,
                right: bounds.right - inset, bottom: bounds.bottom - offset,
            };
            round(dc, surface, BG, background, border, 18);
            if amount != 0 {
                let accent = mix(background, SELECTION_ACCENT, amount);
                let x = 4 + (100 - amount) as i32 / 16;
                let mut mark = rect(x, 11, 2, 11);
                mark.left += inset;
                mark.right += inset;
                round(dc, mark, background, accent, accent, 2);
            }
        }
        let value = APPEARANCE.get().colors[index];
        let mut chip = rect(10, 7, 19, 19);
        chip.top += offset;
        chip.bottom += offset;
        let chip_border = mix(value, WHITE, if index == 5 { 38 } else { 20 });
        round(dc, chip, background, value, chip_border, 8);
        put(dc, FONTS.get()[1], scaled(38), scaled(7) + offset, WHITE, LABELS[index]);
        put(dc, FONTS.get()[2], scaled(132), scaled(9) + offset, mix(MUTED, WHITE, hover / 3), &hex(value));
    } else if let Some(index) = switch_index(id) {
        let now = Instant::now();
        let track_x = bounds.width() * 96 / DPI.get() - 49;
        let caption = PANEL_SWITCHES[index].1;
        let position = SWITCH_MOTION.get()[index].amount(now);
        let amount = (position * 100.0).round() as u32;
        let response = ROWS.with_borrow(|rows| rows[LABELS.len() + index]);
        let hover = (response.hover.amount(now) * 100.0).round() as u32;
        let press = response.press.amount(now);
        let idle_face = mix(CARD, rgb(25, 42, 36), amount);
        let face = mix(mix(idle_face, rgb(48, 55, 59), hover / 2), EDGE, (press * 35.0).round() as u32);
        let border = if keyboard_focus { FOCUS_EDGE } else { mix(EDGE, rgb(48, 91, 71), amount) };
        round(dc, bounds, BG, face, border, 18);
        put(dc, FONTS.get()[1], scaled(13), scaled(8), WHITE, caption);
        let track = mix(rgb(61, 67, 77), GRAPH_GREEN, amount);
        round(dc, rect(track_x, 7, 36, 20), face, track, track, 20);
        let x = (track_x + 3) as f32 + position * 16.0;
        let thumb = mix(WHITE, rgb(16, 62, 45), amount);
        let stretch = if MOTION.get() { press * 2.0 } else { 0.0 };
        switch_thumb(dc, x - stretch, 14.0 + 2.0 * stretch, track, thumb);
    } else {
        let strong = id == CLOSE;
        let pressed = item.state & 1 != 0;
        let background = if strong { if pressed { MUTED } else { EMPHASIS } } else if pressed { EDGE } else { CARD };
        let border = if keyboard_focus { FOCUS_EDGE } else if strong { background } else { EDGE };
        round(dc, bounds, BG, background, border, 18);
        let caption = match id {
            FONT_MENU => "Fonte personalizada…",
            APPLY => "Aplicar HEX",
            RESET => "Restaurar padrão",
            CLOSE => "Concluir",
            _ => "",
        };
        let x = match id { APPLY => 30, CLOSE => 21, RESET => 22, _ => 13 };
        put(dc, FONTS.get()[1], scaled(x), scaled(8), if strong { BG } else { WHITE }, caption);
    }
    SetTextColor(dc, old_text);
    SetBkMode(dc, old_mode);
    SelectObject(dc, old_font);
}
