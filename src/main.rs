//! Notch Native — konversi bertahap Notch Island (Tauri/WebView2)
//! ke full native Rust (Win32 + Direct2D), tanpa browser engine.
//!
//! Tahap 1 (shell harian): pill idle kucing+jam+baterai (equalizer
//! hanya saat musik play), hover expand tanpa bounce, panel Music
//! asli dari Windows media session (judul/artis, seek, prev/play/
//! next, slider volume endpoint), dock 4 halaman beda warna yang
//! bisa diklik, Pomodoro jalan, Water + Todo persisten, pin,
//! tray menu, single-instance. Halaman/fitur lain menyusul per
//! tahap (lihat NATIVE-ROADMAP.md); versi WebView2 tetap fallback.
//!
//! Klik kanan pill / tray: menu keluar.

#![windows_subsystem = "windows"]

use std::cell::RefCell;
use std::sync::mpsc::{channel, Receiver};
use windows::core::{w, HSTRING, Interface, Result, PCWSTR};
use windows_numerics::Vector2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::GetSystemPowerStatus;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetCurrentProcessId};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

// Ukuran logis sama dengan Notch Island (panel 494, dock 252).
const WIN_W: i32 = 700;
const WIN_H: i32 = 300;
const IDLE_W: f32 = 271.0;
const IDLE_H: f32 = 44.0;
const OPEN_W: f32 = 494.0;
const OPEN_H: f32 = 252.0;
const WM_TRAY: u32 = WM_APP + 1;

const PAGES: [&str; 5] = ["Music", "Pomodoro", "Water", "TodoList", "Notifications"];
/* Warna dock aktif per halaman, sama dengan versi WebView2. */
const PAGE_COLORS: [(f32, f32, f32); 5] = [
    (0.98, 0.31, 0.42), // Music pink
    (1.00, 0.27, 0.23), // Pomodoro merah
    (0.30, 0.70, 1.00), // Water biru
    (0.19, 0.82, 0.35), // Todo hijau
    (1.00, 0.45, 0.40), // Notifications coral
];

#[derive(Clone, Default)]
struct MediaInfo {
    available: bool,
    title: String,
    artist: String,
    playing: bool,
    position: f64,
    duration: f64,
}

#[derive(PartialEq, Clone, Copy)]
enum Drag {
    None,
    Seek,
    Volume,
}

struct State {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut u32,
    layered_fallback: bool,
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    expanded: bool,
    pinned: bool,
    page: usize,
    page_t: f32,
    last_tick: u64,
    frame_ms: f32,
    second: u16,
    media: MediaInfo,
    media_rx: Receiver<MediaInfo>,
    media_at: u64,
    volume: f32,
    drag: Drag,
    pomo_focus: bool,
    pomo_left: f32,
    pomo_running: bool,
    pomo_sessions: u32,
    water_ml: u32,
    todos: Vec<(bool, String)>,
    notif_rx: Receiver<Vec<Notif>>,
    notifs: Vec<Notif>,
    seen_notif: std::collections::HashSet<u32>,
    toast: Option<(Notif, u32, u64)>, // notif, burst count, until tick
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static CREATE_LOG: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
}
fn page_color(page: usize, a: f32) -> D2D1_COLOR_F {
    let (r, g, b) = PAGE_COLORS[page];
    color(r, g, b, a)
}
fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    format!("{}:{:02}", s / 60, s % 60)
}
fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        s.chars().take(max.saturating_sub(1)).collect::<String>() + "…"
    }
}

fn working_set_mb() -> f64 {
    unsafe {
        let mut pmc = PROCESS_MEMORY_COUNTERS::default();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if GetProcessMemoryInfo(GetCurrentProcess(), &mut pmc, pmc.cb).is_ok() {
            pmc.WorkingSetSize as f64 / 1_048_576.0
        } else {
            0.0
        }
    }
}

/* Baterai asli: (persen, charging). Persen 255 = tidak diketahui. */
fn battery() -> (Option<u8>, bool) {
    unsafe {
        let mut s = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        if GetSystemPowerStatus(&mut s).is_ok() {
            let pct = if s.BatteryLifePercent == 255 { None } else { Some(s.BatteryLifePercent) };
            (pct, s.ACLineStatus == 1 || s.BatteryFlag & 8 != 0)
        } else {
            (None, false)
        }
    }
}

fn full_date() -> String {
    const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June",
        "July", "August", "September", "October", "November", "December"];
    unsafe {
        let n = GetLocalTime();
        format!("{}, {} {} {}",
            DAYS[(n.wDayOfWeek as usize).min(6)],
            n.wDay,
            MONTHS[((n.wMonth.max(1) - 1) as usize).min(11)],
            n.wYear)
    }
}

/* ---- volume endpoint ---- */
fn volume_get() -> Option<f32> {
    unsafe {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
        let endpoint: IAudioEndpointVolume = device.Activate(CLSCTX_ALL, None).ok()?;
        endpoint.GetMasterVolumeLevelScalar().ok().map(|v| v.clamp(0.0, 1.0))
    }
}
fn volume_set(level: f32) {
    unsafe {
        if let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            if let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eConsole) {
                if let Ok(endpoint) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                    let _ = endpoint.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), std::ptr::null());
                }
            }
        }
    }
}

/* ---- media session Windows (GSMTC), poll di thread sendiri
   supaya RequestAsync tidak mengganjal animasi UI. ---- */
fn media_session() -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.get().ok()?;
    manager.GetCurrentSession().ok()
}
fn spawn_media_poll() -> Receiver<MediaInfo> {
    let (tx, rx) = channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        loop {
            let mut info = MediaInfo::default();
            if let Some(session) = media_session() {
                info.available = true;
                if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
                    info.title = props.Title().map(|v| v.to_string()).unwrap_or_default();
                    info.artist = props.Artist().map(|v| v.to_string()).unwrap_or_default();
                }
                if let Ok(pb) = session.GetPlaybackInfo() {
                    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as St;
                    info.playing = pb.PlaybackStatus().map(|s| s == St::Playing).unwrap_or(false);
                }
                if let Ok(tl) = session.GetTimelineProperties() {
                    info.position = tl.Position().map(|p| p.Duration as f64 / 1e7).unwrap_or(0.0);
                    let start = tl.StartTime().map(|p| p.Duration as f64 / 1e7).unwrap_or(0.0);
                    let end = tl.EndTime().map(|p| p.Duration as f64 / 1e7).unwrap_or(0.0);
                    info.duration = (end - start).max(0.0);
                    info.position = (info.position - start).clamp(0.0, info.duration.max(0.0));
                }
                if info.title.is_empty() && info.artist.is_empty() {
                    info.available = false;
                }
            }
            if tx.send(info).is_err() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1000));
        }
    });
    rx
}
fn media_control(action: &'static str) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Some(session) = media_session() {
            match action {
                "next" => { let _ = session.TrySkipNextAsync().and_then(|op| op.get()); }
                "prev" => { let _ = session.TrySkipPreviousAsync().and_then(|op| op.get()); }
                _ => { let _ = session.TryTogglePlayPauseAsync().and_then(|op| op.get()); }
            }
        }
    });
}
fn media_seek(secs: f64) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        if let Some(session) = media_session() {
            let _ = session.TryChangePlaybackPositionAsync((secs * 1e7) as i64)
                .and_then(|op| op.get());
        }
    });
}

#[derive(Clone, Default)]
struct Notif { id: u32, app: String, title: String, body: String }

/* Notifikasi Windows (UserNotificationListener), poll thread sendiri.
   Butuh izin akses notifikasi; bila ditolak, daftar kosong. */
fn spawn_notif_poll() -> Receiver<Vec<Notif>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        use windows::UI::Notifications::KnownNotificationBindings;
        use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
        use windows::UI::Notifications::NotificationKinds;
        let listener = match UserNotificationListener::Current() { Ok(l) => l, Err(_) => return };
        let _ = listener.RequestAccessAsync().and_then(|op| op.get());
        let _ = UserNotificationListenerAccessStatus::Allowed;
        loop {
            let mut out = Vec::new();
            if let Ok(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.get()) {
                if let Ok(items) = list.First() {
                    // IVectorView iterable via IntoIterator in windows crate
                    let _ = items;
                }
                for n in list {
                    let app = n.AppInfo().and_then(|a| a.DisplayInfo()).and_then(|d| d.DisplayName())
                        .map(|v| v.to_string()).unwrap_or_default();
                    let mut texts = Vec::new();
                    if let Ok(visual) = n.Notification().and_then(|x| x.Visual()) {
                        if let Ok(binding) = visual.GetBinding(&KnownNotificationBindings::ToastGeneric().unwrap_or_default()) {
                            if let Ok(els) = binding.GetTextElements() {
                                for el in els {
                                    if let Ok(t) = el.Text() { texts.push(t.to_string()); }
                                }
                            }
                        }
                    }
                    out.push(Notif {
                        id: n.Id().unwrap_or(0),
                        app,
                        title: texts.first().cloned().unwrap_or_default(),
                        body: texts.get(1).cloned().unwrap_or_default(),
                    });
                }
            }
            if tx.send(out).is_err() { break; }
            std::thread::sleep(std::time::Duration::from_millis(3000));
        }
    });
    rx
}

/* ---- persistensi sederhana: %APPDATA%\NotchNative\state.txt ---- */
fn state_path() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&base).join("NotchNative").join("state.txt")
}
fn load_state() -> (u32, Vec<(bool, String)>) {
    let mut water = 0u32;
    let mut todos = Vec::new();
    if let Ok(text) = std::fs::read_to_string(state_path()) {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("water_ml=") {
                water = v.trim().parse().unwrap_or(0);
            } else if let Some(v) = line.strip_prefix("todo=") {
                let (done, task) = v.split_once('|').unwrap_or(("0", v));
                if !task.trim().is_empty() {
                    todos.push((done == "1", task.to_string()));
                }
            }
        }
    }
    (water, todos)
}
fn save_state(water_ml: u32, todos: &[(bool, String)]) {
    let path = state_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut out = format!("water_ml={water_ml}\n");
    for (done, task) in todos {
        out += &format!("todo={}|{}\n", if *done { 1 } else { 0 }, task.replace('\n', " "));
    }
    let _ = std::fs::write(path, out);
}

impl State {
    fn brush(&self, c: D2D1_COLOR_F) -> ID2D1SolidColorBrush {
        unsafe { self.rt.cast::<ID2D1RenderTarget>().unwrap().CreateSolidColorBrush(&c, None).unwrap() }
    }
    fn text(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool, c: D2D1_COLOR_F, align: DWRITE_TEXT_ALIGNMENT) {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            if let Ok(fmt) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"),
            ) {
                let _ = fmt.SetTextAlignment(align);
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let wide: Vec<u16> = s.encode_utf16().collect();
                self.rt.DrawText(
                    &wide, &fmt, &rect(x, y, w, size * 1.6), &self.brush(c),
                    D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
    fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: D2D1_COLOR_F) {
        unsafe {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(x, y, w, h), radiusX: r, radiusY: r },
                &self.brush(c),
            );
        }
    }
    fn circle(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F, fill: bool) {
        unsafe {
            let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r };
            if fill {
                self.rt.FillEllipse(&e, &self.brush(c));
            } else {
                self.rt.DrawEllipse(&e, &self.brush(c), 1.8, None);
            }
        }
    }
    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32, width: f32, c: D2D1_COLOR_F) {
        unsafe {
            self.rt.DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 },
                             &self.brush(c), width, None);
        }
    }
    fn tri(&self, cx: f32, cy: f32, s: f32, dir: f32, c: D2D1_COLOR_F) {
        unsafe {
            if let Ok(geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(Vector2 { X: cx - dir * s * 0.7, Y: cy - s }, D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(Vector2 { X: cx - dir * s * 0.7, Y: cy + s });
                    sink.AddLine(Vector2 { X: cx + dir * s * 0.9, Y: cy });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    self.rt.FillGeometry(&geo, &self.brush(c), None);
                }
            }
        }
    }
    fn cat(&self, cx: f32, cy: f32, s: f32, a: f32) {
        unsafe {
            let pink = self.brush(color(0.98, 0.31, 0.42, a));
            for side in [-1.0f32, 1.0] {
                if let Ok(geo) = self.factory.CreatePathGeometry() {
                    if let Ok(sink) = geo.Open() {
                        sink.BeginFigure(Vector2 { X: cx + side * 9.0 * s, Y: cy - 6.0 * s }, D2D1_FIGURE_BEGIN_HOLLOW);
                        sink.AddLine(Vector2 { X: cx + side * 13.0 * s, Y: cy - 16.0 * s });
                        sink.AddLine(Vector2 { X: cx + side * 3.0 * s, Y: cy - 12.0 * s });
                        sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                        let _ = sink.Close();
                        self.rt.DrawGeometry(&geo, &pink, 2.2 * s, None);
                    }
                }
            }
            self.rt.DrawEllipse(
                &D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: 13.0 * s, radiusY: 11.0 * s },
                &pink, 2.2 * s, None,
            );
            for side in [-1.0f32, 1.0] {
                self.rt.FillEllipse(
                    &D2D1_ELLIPSE { point: Vector2 { X: cx + side * 5.0 * s, Y: cy - 1.0 * s },
                                    radiusX: 1.8 * s, radiusY: 2.6 * s },
                    &pink,
                );
            }
            self.rt.DrawLine(Vector2 { X: cx + 13.0 * s, Y: cy + 6.0 * s },
                             Vector2 { X: cx + 20.0 * s, Y: cy - 4.0 * s }, &pink, 2.2 * s, None);
        }
    }
    fn eq(&self, x: f32, cy: f32, t: f32, a: f32) {
        for i in 0..4 {
            let h = 4.0 + 9.0 * (0.5 + 0.5 * (t * 6.0 + i as f32 * 1.7).sin());
            self.rrect(x + i as f32 * 6.0, cy - h / 2.0, 3.5, h, 1.7, color(1.0, 1.0, 1.0, 0.9 * a));
        }
    }
    /* Slider: track + fill + thumb. Rect sama dipakai hit-test. */
    fn slider(&self, x: f32, cy: f32, w: f32, frac: f32, a: f32) {
        let f = frac.clamp(0.0, 1.0);
        self.rrect(x, cy - 2.5, w, 5.0, 2.5, color(0.29, 0.29, 0.31, a));
        if f > 0.0 {
            self.rrect(x, cy - 2.5, (w * f).max(5.0), 5.0, 2.5, color(1.0, 1.0, 1.0, a));
        }
        self.circle(x + 5.5 + (w - 11.0) * f, cy, 5.5, color(1.0, 1.0, 1.0, a), true);
    }
    fn dock_icon(&self, page: usize, cx: f32, cy: f32, c: D2D1_COLOR_F) {
        match page {
            0 => { // Music: nada
                self.circle(cx - 3.0, cy + 5.0, 3.4, c, true);
                self.line(cx + 0.4, cy + 5.0, cx + 0.4, cy - 7.0, 2.0, c);
                self.line(cx + 0.4, cy - 7.0, cx + 6.0, cy - 5.0, 2.4, c);
            }
            1 => { // Pomodoro: jam
                self.circle(cx, cy, 7.0, c, false);
                self.line(cx, cy, cx, cy - 4.5, 1.8, c);
                self.line(cx, cy, cx + 3.5, cy + 1.5, 1.8, c);
            }
            2 => { // Water: tetes
                self.tri(cx, cy - 2.0, 5.0, 1.0, c);
                self.circle(cx, cy + 3.0, 5.0, c, true);
            }
            3 => { // Todo: centang
                self.line(cx - 6.0, cy + 0.5, cx - 2.0, cy + 4.5, 2.4, c);
                self.line(cx - 2.0, cy + 4.5, cx + 6.5, cy - 5.0, 2.4, c);
            }
            _ => { // Notifications: lonceng
                self.circle(cx, cy - 1.0, 6.0, c, false);
                self.line(cx - 6.0, cy + 4.0, cx + 6.0, cy + 4.0, 2.2, c);
                self.circle(cx, cy + 7.0, 1.8, c, true);
            }
        }
    }

    /* Geometri kontrol Music dalam koordinat jendela (dipakai
       draw + hit-test supaya tidak pernah beda). */
    fn music_geom(&self) -> MusicGeom {
        let x = (WIN_W as f32 - self.w) / 2.0;
        MusicGeom {
            x,
            seek: (x + 92.0, 118.0, self.w - 184.0),
            prev: (x + self.w / 2.0 - 52.0, 152.0),
            play: (x + self.w / 2.0, 152.0),
            next: (x + self.w / 2.0 + 52.0, 152.0),
            vol: (x + self.w - 118.0, 152.0, 72.0),
            pin: (x + 24.0, 24.0),
        }
    }

    fn draw_music(&self, x: f32, w: f32, a: f32, slide: f32) {
        let g = self.music_geom();
        let m = &self.media;
        // Album fallback (art asli tahap 2) + judul/artis.
        self.rrect(x + 40.0 + slide, 44.0, 62.0, 62.0, 12.0, color(0.16, 0.16, 0.18, a));
        self.text("♪", x + 40.0 + slide, 58.0, 62.0, 30.0, false,
                  color(0.98, 0.31, 0.42, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        let (title, artist) = if m.available {
            (truncate(&m.title, 34), truncate(&m.artist, 40))
        } else {
            ("No music playing".into(), "Play a song in Spotify, YouTube, or another app".into())
        };
        self.text(&title, x + 118.0 + slide, 52.0, w - 150.0, 18.0, true,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.text(&artist, x + 118.0 + slide, 78.0, w - 150.0, 14.0, false,
                  color(0.62, 0.62, 0.66, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        // Seek + waktu.
        let pos = self.media_position();
        let frac = if m.duration > 0.0 { (pos / m.duration) as f32 } else { 0.0 };
        self.text(&fmt_time(pos), x + 40.0, 108.0, 48.0, 14.0, false,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.slider(g.seek.0, g.seek.1, g.seek.2, frac, a);
        self.text(&format!("-{}", fmt_time((m.duration - pos).max(0.0))),
                  x + w - 88.0, 108.0, 48.0, 14.0, false,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
        // Kontrol tengah + volume kanan (slider selalu tampil).
        let white = color(1.0, 1.0, 1.0, a);
        self.tri(g.prev.0 - 3.0, g.prev.1, 8.0, -1.0, white);
        self.rrect(g.prev.0 + 5.0, g.prev.1 - 8.0, 3.0, 16.0, 1.5, white);
        if m.playing {
            self.rrect(g.play.0 - 8.0, g.play.1 - 9.0, 5.5, 18.0, 2.0, white);
            self.rrect(g.play.0 + 2.5, g.play.1 - 9.0, 5.5, 18.0, 2.0, white);
        } else {
            self.tri(g.play.0, g.play.1, 10.0, 1.0, white);
        }
        self.tri(g.next.0 + 3.0, g.next.1, 8.0, 1.0, white);
        self.rrect(g.next.0 - 8.0, g.next.1 - 8.0, 3.0, 16.0, 1.5, white);
        self.slider(g.vol.0, g.vol.1, g.vol.2, self.volume, a);
        // Ikon speaker.
        let sx = x + w - 34.0;
        self.tri(sx - 2.0, g.vol.1, 6.0, 1.0, white);
        self.line(sx + 5.0, g.vol.1 - 4.0, sx + 8.0, g.vol.1, 1.8, white);
        self.line(sx + 8.0, g.vol.1, sx + 5.0, g.vol.1 + 4.0, 1.8, white);
    }

    fn media_position(&self) -> f64 {
        let mut pos = self.media.position;
        if self.media.playing {
            while let Ok(list) = self.notif_rx.try_recv() {
            let now0 = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
            let fresh: Vec<Notif> = list.iter()
                .filter(|n| !self.seen_notif.contains(&n.id)).cloned().collect();
            let first = self.seen_notif.is_empty() && self.notifs.is_empty();
            for n in &list { self.seen_notif.insert(n.id); }
            if !fresh.is_empty() && !first {
                // Burst merge: satu pill per app, teks terbaru + count.
                let latest = fresh.last().unwrap().clone();
                let count = fresh.iter().filter(|n| n.app == latest.app).count() as u32;
                self.toast = Some((latest, count, now0 + 4500));
            }
            self.notifs = list.into_iter().rev().take(50).collect();
        }
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        if let Some((_, _, until)) = self.toast {
            if now > until { self.toast = None; }
        }
            pos += now.saturating_sub(self.media_at) as f64 / 1000.0;
        }
        if self.media.duration > 0.0 {
            pos.min(self.media.duration)
        } else {
            pos
        }
    }

    fn draw_page(&self, x: f32, w: f32, a: f32) {
        let slide = (1.0 - self.page_t) * 26.0;
        let aa = a * self.page_t;
        match self.page {
            0 => self.draw_music(x, w, aa, slide),
            1 => {
                let label = if self.pomo_focus { "Focus" } else { "Break" };
                self.text(&format!("{:02}:{:02}", (self.pomo_left / 60.0) as u32,
                                   (self.pomo_left % 60.0) as u32),
                          x + slide, 48.0, w, 52.0, true,
                          color(1.0, 1.0, 1.0, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                self.text(&format!("{} · session {}", label, self.pomo_sessions + 1),
                          x + slide, 112.0, w, 15.0, false,
                          color(0.62, 0.62, 0.66, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                for (i, label) in ["Start/Pause", "Reset", "Skip"].iter().enumerate() {
                    let bx = x + w / 2.0 - 156.0 + i as f32 * 108.0;
                    self.rrect(bx, 140.0, 100.0, 34.0, 17.0, color(0.13, 0.13, 0.15, aa));
                    self.text(label, bx, 148.0, 100.0, 13.5, true,
                              page_color(1, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            2 => {
                self.text(&format!("{:.1} / 1.5 L", self.water_ml as f32 / 1000.0),
                          x + slide, 52.0, w, 44.0, true,
                          color(1.0, 1.0, 1.0, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                self.rrect(x + 90.0, 112.0, w - 180.0, 8.0, 4.0, color(0.2, 0.2, 0.22, aa));
                let f = (self.water_ml as f32 / 1500.0).clamp(0.0, 1.0);
                if f > 0.0 {
                    self.rrect(x + 90.0, 112.0, ((w - 180.0) * f).max(8.0), 8.0, 4.0, page_color(2, aa));
                }
                for (i, label) in ["+250 ml", "Reset"].iter().enumerate() {
                    let bx = x + w / 2.0 - 104.0 + i as f32 * 108.0;
                    self.rrect(bx, 140.0, 100.0, 34.0, 17.0, color(0.13, 0.13, 0.15, aa));
                    self.text(label, bx, 148.0, 100.0, 13.5, true,
                              page_color(2, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                }
            }
            3 => {
                if self.todos.is_empty() {
                    self.text("No tasks today", x + slide, 64.0, w, 24.0, true,
                              color(1.0, 1.0, 1.0, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                    self.text("Tasks live in %APPDATA%\\NotchNative\\state.txt (todo=0|text)",
                              x + slide, 104.0, w, 13.0, false,
                              color(0.62, 0.62, 0.66, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                } else {
                    for (i, (done, task)) in self.todos.iter().take(4).enumerate() {
                        let ty = 52.0 + i as f32 * 32.0;
                        self.circle(x + 70.0 + slide, ty + 10.0, 8.0,
                                    if *done { page_color(3, aa) } else { color(0.55, 0.55, 0.58, aa) },
                                    *done);
                        self.text(&truncate(task, 44), x + 90.0 + slide, ty, w - 130.0, 16.0, false,
                                  if *done { color(0.5, 0.5, 0.53, aa) } else { color(1.0, 1.0, 1.0, aa) },
                                  DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                }
            }
            _ => {
                if self.notifs.is_empty() {
                    self.text("No notifications", x + slide, 64.0, w, 24.0, true,
                              color(1.0, 1.0, 1.0, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                    self.text("Windows notifications will appear here",
                              x + slide, 104.0, w, 13.0, false,
                              color(0.62, 0.62, 0.66, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                } else {
                    for (i, n) in self.notifs.iter().take(4).enumerate() {
                        let ty = 48.0 + i as f32 * 36.0;
                        self.circle(x + 62.0 + slide, ty + 12.0, 13.0, page_color(4, aa), true);
                        let initial: String = n.app.chars().take(1).collect();
                        self.text(&initial, x + 49.0 + slide, ty + 4.0, 26.0, 14.0, true,
                                  color(1.0, 1.0, 1.0, aa), DWRITE_TEXT_ALIGNMENT_CENTER);
                        self.text(&truncate(&format!("{} · {}", n.app, n.title), 46),
                                  x + 86.0 + slide, ty, w - 126.0, 15.0, true,
                                  color(1.0, 1.0, 1.0, aa), DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.text(&truncate(&n.body, 52),
                                  x + 86.0 + slide, ty + 18.0, w - 126.0, 13.0, false,
                                  color(0.62, 0.62, 0.66, aa), DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                }
            }
        }
    }

    fn draw(&mut self, hwnd: HWND) {
        let (w, h) = (self.w, self.h);
        let x = (WIN_W as f32 - w) / 2.0;
        let open = ((h - IDLE_H) / (OPEN_H - IDLE_H)).clamp(0.0, 1.0);
        unsafe {
            let rc = RECT { left: 0, top: 0, right: WIN_W, bottom: WIN_H };
            let _ = self.rt.BindDC(self.mem_dc, &rc);
            self.rt.BeginDraw();
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            let radius = 22.0 + 18.0 * open;
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(x, -radius, w, h + radius), radiusX: radius, radiusY: radius },
                &self.brush(color(0.0, 0.0, 0.0, 0.96)),
            );
            let now = GetLocalTime();
            let clock = format!("{:02}:{:02}", now.wHour, now.wMinute);
            let t = windows::Win32::System::SystemInformation::GetTickCount64() as f32 / 1000.0;
            if open < 0.55 {
                let a = 1.0 - open / 0.55;
                if let Some((n, count, _)) = &self.toast {
                    self.circle(x + 26.0, h / 2.0, 13.0, page_color(4, a), true);
                    let initial: String = n.app.chars().take(1).collect();
                    self.text(&initial, x + 13.0, h / 2.0 - 8.0, 26.0, 14.0, true,
                              color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    let label = if *count > 1 {
                        format!("{} · {} new", n.app, count)
                    } else { n.app.clone() };
                    self.text(&truncate(&label, 30), x + 48.0, 6.0, w - 60.0, 13.0, true,
                              color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                    self.text(&truncate(&format!("{} {}", n.title, n.body), 38),
                              x + 48.0, 23.0, w - 60.0, 12.5, false,
                              color(0.75, 0.75, 0.78, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                } else {
                self.cat(x + 32.0, h / 2.0, 0.95, a);
                self.text(&clock, x + w / 2.0 - 60.0, h / 2.0 - 13.0, 120.0, 20.0, true,
                          color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                let (pct, charging) = battery();
                if let Some(p) = pct {
                    self.text(&format!("{}{}%", if charging { "⚡" } else { "" }, p),
                              x + w - 86.0, h / 2.0 - 9.0, 52.0, 13.5, true,
                              color(0.45, 0.85, 0.55, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
                }
                /* Equalizer idle hanya saat musik play. */
                if self.media.playing {
                    self.eq(x + w - 30.0, h / 2.0, t, a);
                }
                }
            }
            if open > 0.35 {
                let a = ((open - 0.35) / 0.65).clamp(0.0, 1.0);
                // Pin kiri atas: aktif = lingkaran aksen penuh.
                let g = self.music_geom();
                if self.pinned {
                    self.circle(g.pin.0, g.pin.1, 13.0, page_color(self.page, a), true);
                } else {
                    self.circle(g.pin.0, g.pin.1, 13.0, color(0.4, 0.4, 0.43, a), false);
                }
                self.circle(g.pin.0, g.pin.1 - 2.0, 3.2,
                            color(1.0, 1.0, 1.0, a), true);
                self.line(g.pin.0, g.pin.1 + 1.0, g.pin.0, g.pin.1 + 7.0, 2.0,
                          color(1.0, 1.0, 1.0, a));
                // Header: baterai + tanggal lengkap + jam, eq saat play.
                let (pct, charging) = battery();
                let batt = pct.map(|p| format!("{}{}%  ", if charging { "⚡" } else { "" }, p))
                    .unwrap_or_default();
                self.text(&format!("{}{}  {}", batt, full_date(), clock),
                          x + 44.0, 14.0, w - 88.0, 14.5, true,
                          color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                if self.media.playing {
                    self.eq(x + w - 58.0, 24.0, t, a);
                }
                self.draw_page(x, w, a);
                // Dock: ikon + label, aktif beda warna per halaman.
                let dock_w = 400.0;
                let dx = x + (w - dock_w) / 2.0;
                let dy = h - 52.0;
                self.rrect(dx, dy, dock_w, 42.0, 21.0, color(0.11, 0.11, 0.12, a));
                for (i, label) in PAGES.iter().enumerate() {
                    let cx = dx + 40.0 + i as f32 * 80.0;
                    let active = i == self.page;
                    let c = if active { page_color(i, a) } else { color(0.75, 0.75, 0.78, a) };
                    self.dock_icon(i, cx, dy + 14.0, c);
                    self.text(label, cx - 40.0, dy + 24.0, 80.0, 10.5, active, c,
                              DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                // Metrik perbandingan tetap kecil di pojok.
                self.text(&format!("{:.1} ms · {:.1} MB", self.frame_ms, working_set_mb()),
                          x + w - 128.0, h - 68.0, 112.0, 10.5, false,
                          color(0.45, 0.85, 0.55, a * 0.8), DWRITE_TEXT_ALIGNMENT_TRAILING);
            }
            let _ = self.rt.EndDraw(None, None);

            if !self.bits.is_null() {
                let px = std::slice::from_raw_parts_mut(self.bits, (WIN_W * WIN_H) as usize);
                let cx = WIN_W / 2;
                let cy = (h / 2.0) as i32;
                let center = px[(cy * WIN_W + cx) as usize];
                if center >> 24 == 0 {
                    let x0 = x.max(0.0) as i32;
                    let x1 = (x + w).min(WIN_W as f32) as i32;
                    let y1 = h.min(WIN_H as f32) as i32;
                    for yy in 0..y1 {
                        for xx in x0..x1 {
                            let p = &mut px[(yy * WIN_W + xx) as usize];
                            if *p >> 24 == 0 { *p |= 0xF5 << 24; }
                        }
                    }
                }
                for p in px.iter_mut() {
                    if *p & 0x00FF_FFFF != 0 && *p >> 24 == 0 {
                        *p |= 0xFF << 24;
                    }
                }
            }

            let screen = GetDC(None);
            let mut dst = POINT { x: 0, y: 0 };
            let mut src = POINT { x: 0, y: 0 };
            let mut size = SIZE { cx: WIN_W, cy: WIN_H };
            let mut wr = RECT::default();
            let _ = GetWindowRect(hwnd, &mut wr);
            dst.x = wr.left;
            dst.y = wr.top;
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: 255,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let presented = UpdateLayeredWindow(
                hwnd, Some(screen), Some(&mut dst), Some(&mut size),
                Some(self.mem_dc), Some(&mut src), COLORREF(0),
                Some(&blend), ULW_ALPHA,
            );
            ReleaseDC(None, screen);
            if presented.is_err() && !self.layered_fallback {
                self.layered_fallback = true;
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }

    fn pill_rect(&self, hwnd: HWND) -> (f32, f32, f32, f32) {
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(hwnd, &mut wr);
        }
        let x = wr.left as f32 + (WIN_W as f32 - self.w) / 2.0;
        (x, wr.top as f32, self.w, self.h)
    }

    fn step(&mut self, hwnd: HWND) {
        /* Hover polling kursor global (jendela layered + pill
           WebView2 di atasnya bisa menelan WM_MOUSEMOVE). Pin
           menahan panel tetap terbuka. */
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let (px, py, pw, ph) = self.pill_rect(hwnd);
                let (hw, hh) = if self.expanded { (OPEN_W, OPEN_H) } else { (pw, ph) };
                let hx = px + (pw - hw) / 2.0;
                let inside = (pt.x as f32) >= hx && (pt.x as f32) <= hx + hw
                    && (pt.y as f32) >= py && (pt.y as f32) <= py + hh;
                self.expanded = inside || self.pinned || self.drag != Drag::None;
            }
        }
        while let Ok(info) = self.media_rx.try_recv() {
            self.media = info;
            self.media_at = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        }
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let dt = ((now.saturating_sub(self.last_tick)) as f32 / 1000.0).clamp(0.001, 0.05);
        if self.last_tick > 0 {
            let ms = dt * 1000.0;
            self.frame_ms = if self.frame_ms == 0.0 { ms } else { self.frame_ms * 0.9 + ms * 0.1 };
        }
        self.last_tick = now;
        if self.pomo_running {
            self.pomo_left -= dt;
            if self.pomo_left <= 0.0 {
                /* bunyi selesai: tahap berikutnya */
                if self.pomo_focus {
                    self.pomo_sessions += 1;
                    self.pomo_focus = false;
                    self.pomo_left = 5.0 * 60.0;
                } else {
                    self.pomo_focus = true;
                    self.pomo_left = 25.0 * 60.0;
                }
            }
        }
        let (tw, th) = if self.expanded { (OPEN_W, OPEN_H) } else { (IDLE_W, IDLE_H) };
        let (k, c) = (210.0f32, 27.0f32);
        self.vw += ((tw - self.w) * k - self.vw * c) * dt;
        self.vh += ((th - self.h) * k - self.vh * c) * dt;
        self.w += self.vw * dt;
        self.h += self.vh * dt;
        /* Tanpa bounce unhover: saat menyusut, ukuran tidak boleh
           melewati target lalu expand balik. */
        if !self.expanded {
            if self.w < tw { self.w = tw; self.vw = self.vw.max(0.0); }
            if self.h < th { self.h = th; self.vh = self.vh.max(0.0); }
        }
        if (tw - self.w).abs() < 0.4 && self.vw.abs() < 4.0 { self.w = tw; self.vw = 0.0; }
        if (th - self.h).abs() < 0.4 && self.vh.abs() < 4.0 { self.h = th; self.vh = 0.0; }
        self.page_t = (self.page_t + dt / 0.34).min(1.0);
        let sec = unsafe { GetLocalTime().wSecond };
        if sec != self.second {
            unsafe {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0,
                                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
            if self.expanded && self.page == 0 && self.drag != Drag::Volume {
                if let Some(v) = volume_get() {
                    self.volume = v;
                }
            }
        }
        let animating = self.vw != 0.0 || self.vh != 0.0 || self.page_t < 1.0;
        if animating || self.media.playing || self.pomo_running || sec != self.second || self.toast.is_some() {
            self.second = sec;
            self.draw(hwnd);
        }
    }

    /* Klik di koordinat jendela. Return true bila tertangani. */
    fn click(&mut self, cx: f32, cy: f32) -> bool {
        if !self.expanded {
            return false;
        }
        let x = (WIN_W as f32 - self.w) / 2.0;
        let g = self.music_geom();
        if (cx - g.pin.0).hypot(cy - g.pin.1) <= 15.0 {
            self.pinned = !self.pinned;
            return true;
        }
        // Dock
        let dock_w = 400.0;
        let dx = x + (self.w - dock_w) / 2.0;
        let dy = self.h - 52.0;
        if cy >= dy && cy <= dy + 42.0 && cx >= dx && cx < dx + dock_w {
            let page = ((cx - dx) / 80.0) as usize;
            if page < PAGES.len() && page != self.page {
                self.page = page;
                self.page_t = 0.0;
            }
            return true;
        }
        match self.page {
            0 => {
                if (cx - g.prev.0).hypot(cy - g.prev.1) <= 20.0 {
                    media_control("prev");
                    return true;
                }
                if (cx - g.play.0).hypot(cy - g.play.1) <= 22.0 {
                    media_control("play");
                    return true;
                }
                if (cx - g.next.0).hypot(cy - g.next.1) <= 20.0 {
                    media_control("next");
                    return true;
                }
                if (cy - g.seek.1).abs() <= 12.0 && cx >= g.seek.0 - 6.0 && cx <= g.seek.0 + g.seek.2 + 6.0 {
                    self.drag = Drag::Seek;
                    self.drag_to(cx);
                    return true;
                }
                if (cy - g.vol.1).abs() <= 14.0 && cx >= g.vol.0 - 6.0 && cx <= g.vol.0 + g.vol.2 + 6.0 {
                    self.drag = Drag::Volume;
                    self.drag_to(cx);
                    return true;
                }
                false
            }
            1 => {
                for i in 0..3 {
                    let bx = x + self.w / 2.0 - 156.0 + i as f32 * 108.0;
                    if cx >= bx && cx <= bx + 100.0 && cy >= 140.0 && cy <= 174.0 {
                        match i {
                            0 => self.pomo_running = !self.pomo_running,
                            1 => {
                                self.pomo_running = false;
                                self.pomo_left = if self.pomo_focus { 25.0 * 60.0 } else { 5.0 * 60.0 };
                            }
                            _ => {
                                self.pomo_focus = !self.pomo_focus;
                                self.pomo_left = if self.pomo_focus { 25.0 * 60.0 } else { 5.0 * 60.0 };
                            }
                        }
                        return true;
                    }
                }
                false
            }
            2 => {
                for i in 0..2 {
                    let bx = x + self.w / 2.0 - 104.0 + i as f32 * 108.0;
                    if cx >= bx && cx <= bx + 100.0 && cy >= 140.0 && cy <= 174.0 {
                        if i == 0 {
                            self.water_ml += 250;
                        } else {
                            self.water_ml = 0;
                        }
                        save_state(self.water_ml, &self.todos);
                        return true;
                    }
                }
                false
            }
            _ => {
                for i in 0..self.todos.len().min(4) {
                    let ty = 52.0 + i as f32 * 32.0;
                    if cy >= ty - 4.0 && cy <= ty + 24.0 && cx >= x + 50.0 && cx <= x + self.w - 40.0 {
                        self.todos[i].0 = !self.todos[i].0;
                        save_state(self.water_ml, &self.todos);
                        return true;
                    }
                }
                false
            }
        }
    }

    fn drag_to(&mut self, cx: f32) {
        let g = self.music_geom();
        match self.drag {
            Drag::Seek => {
                if self.media.duration > 0.0 {
                    let f = ((cx - g.seek.0) / g.seek.2).clamp(0.0, 1.0) as f64;
                    self.media.position = f * self.media.duration;
                    self.media_at = unsafe {
                        windows::Win32::System::SystemInformation::GetTickCount64()
                    };
                }
            }
            Drag::Volume => {
                self.volume = ((cx - g.vol.0) / g.vol.2).clamp(0.0, 1.0);
                volume_set(self.volume);
            }
            Drag::None => {}
        }
    }

    fn drag_end(&mut self) {
        if self.drag == Drag::Seek && self.media.duration > 0.0 {
            media_seek(self.media.position);
        }
        self.drag = Drag::None;
    }
}

struct MusicGeom {
    x: f32,
    seek: (f32, f32, f32),
    prev: (f32, f32),
    play: (f32, f32),
    next: (f32, f32),
    vol: (f32, f32, f32),
    pin: (f32, f32),
}

fn tray_icon(hwnd: HWND, add: bool) {
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        let tip: Vec<u16> = "Notch Native".encode_utf16().collect();
        nid.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
        let _ = Shell_NotifyIconW(if add { NIM_ADD } else { NIM_DELETE }, &nid);
    }
}

fn exit_menu(hwnd: HWND) {
    unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        if let Ok(menu) = CreatePopupMenu() {
            let _ = AppendMenuW(menu, MF_STRING, 1, w!("Exit Notch Native"));
            let _ = SetForegroundWindow(hwnd);
            let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON,
                                     pt.x, pt.y, None, hwnd, None);
            let _ = DestroyMenu(menu);
            if cmd.0 == 1 {
                let _ = DestroyWindow(hwnd);
            }
        }
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_GETMINMAXINFO | WM_NCCREATE | WM_NCCALCSIZE | WM_CREATE) {
        CREATE_LOG.with(|l| {
            let mut l = l.borrow_mut();
            if l.len() < 64 {
                l.push(msg);
            }
        });
    }
    match msg {
        WM_NCCREATE => {
            let _ = DefWindowProcW(hwnd, msg, wp, lp);
            LRESULT(1)
        }
        WM_CREATE => {
            let _ = DefWindowProcW(hwnd, msg, wp, lp);
            LRESULT(0)
        }
        WM_NCCALCSIZE | WM_GETMINMAXINFO => DefWindowProcW(hwnd, msg, wp, lp),
        WM_TIMER => {
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    st.step(hwnd);
                }
            });
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lp.0 & 0xFFFF) as i16 as f32;
            let sy = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            let inside = STATE.with(|s| {
                s.borrow().as_ref().map(|st| {
                    let (px, py, pw, ph) = st.pill_rect(hwnd);
                    sx >= px && sx <= px + pw && sy >= py && sy <= py + ph
                })
            });
            match inside {
                Some(true) => LRESULT(HTCLIENT as isize),
                Some(false) => LRESULT(HTTRANSPARENT as isize),
                None => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
        WM_LBUTTONDOWN => {
            let cx = (lp.0 & 0xFFFF) as i16 as f32;
            let cy = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if st.click(cx, cy) {
                        if st.drag != Drag::None {
                            let _ = SetCapture(hwnd);
                        }
                        st.draw(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let cx = (lp.0 & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if st.drag != Drag::None {
                        st.drag_to(cx);
                        st.draw(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if st.drag != Drag::None {
                        st.drag_end();
                        let _ = ReleaseCapture();
                        st.draw(hwnd);
                    }
                }
            });
            LRESULT(0)
        }
        WM_TRAY => {
            let event = (lp.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                exit_menu(hwnd);
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| {
                if let Some(st) = s.borrow().as_ref() {
                    if st.layered_fallback {
                        let _ = BitBlt(hdc, 0, 0, WIN_W, WIN_H,
                                       Some(st.mem_dc), 0, 0, SRCCOPY);
                    }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            exit_menu(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            tray_icon(hwnd, false);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

fn step<T>(name: &str, r: Result<T>) -> std::result::Result<T, String> {
    /* Label langkah: error 0x00000000 tanpa konteks tidak bisa
       didiagnosis dari screenshot. */
    r.map_err(|e| format!("{name}: {e}"))
}

fn main() {
    /* Error startup tidak boleh diam-diam keluar (subsystem windows
       tidak punya konsol): tampilkan MessageBox supaya ketahuan. */
    if let Err(e) = run() {
        unsafe {
            let msg = HSTRING::from(format!(
                "Notch Native gagal start:\n{e}\n\nScreenshot pesan ini kirim ke Muse."));
            MessageBoxW(None, &msg, w!("Notch Native"), MB_OK | MB_ICONERROR);
        }
    }
}

fn run() -> std::result::Result<(), String> {
    unsafe {
        /* Direct2D/DirectWrite factory butuh COM terinisialisasi;
           tanpa ini pembuatan factory bisa gagal dan proses keluar
           tanpa jendela apa pun. */
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        /* Single-instance: menjalankan exe berkali-kali tidak lagi
           menumpuk pill/proses (sempat 4 proses di Task Manager). */
        SetLastError(WIN32_ERROR(0));
        let _mutex = CreateMutexW(None, false, w!("Local\\NotchNativeSingleInstance"));
        if GetLastError().0 == 183 {
            return Ok(());
        }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let instance = GetModuleHandleW(None).unwrap_or_default();
        if instance.0.is_null() {
            return Err("GetModuleHandleW: handle kosong".into());
        }
        let hinst = HINSTANCE(instance.0);
        /* Nama class unik per proses: class lama yang terdaftar
           (instance sebelumnya yang belum mati, atau class global
           bernama sama dari modul lain) tidak bisa menabrak /
           mengarahkan CreateWindowExW ke wndproc yang salah. */
        let class_name: Vec<u16> = format!("NotchNativePrototype-{}", GetCurrentProcessId())
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let class = PCWSTR(class_name.as_ptr());
        /* RegisterClassExW dengan semua field terisi (cbSize, style,
           ikon, brush latar): WNDCLASSW serba-nol memang sah di
           atas kertas, tapi field kosong adalah variabel yang
           gampang dihilangkan dari persamaan. */
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hIcon: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(0)),
            lpszClassName: class,
            hIconSm: LoadIconW(None, IDI_APPLICATION).unwrap_or_default(),
            ..Default::default()
        };
        SetLastError(WIN32_ERROR(0));
        let atom = RegisterClassExW(&wc);
        if atom == 0 {
            let err = GetLastError();
            // 1410 = class already exists, bukan fatal.
            if err.0 != 1410 {
                return Err(format!("RegisterClassExW: win32 error {}", err.0));
            }
        }
        /* Tengah atas monitor utama (bukan virtual screen: di setup
           multi-monitor SM_CXSCREEN bisa menaruh jendela di layar
           yang tidak dilihat user). */
        let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let _ = GetMonitorInfoW(monitor, &mut mi);
        let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
        let (win_x, win_y) = if mon_w > 0 {
            (mi.rcMonitor.left + (mon_w - WIN_W) / 2, mi.rcMonitor.top)
        } else {
            // GetMonitorInfoW gagal: jangan pakai rect nol (-350,0).
            ((GetSystemMetrics(SM_CXSCREEN) - WIN_W) / 2, 0)
        };
        /* CreateWindowExW mengembalikan NULL dengan GetLastError 0
           di PC Aru untuk semua ex-style. Di sumber, wndproc sudah
           meneruskan WM_NCCREATE/WM_CREATE ke DefWindowProc (return
           TRUE/0), class name dan hInstance konsisten, posisi/ukuran
           valid — jadi penyebab klasik gugur. Sisa penyebab
           terdokumentasi untuk NULL+error 0: WH_CBT hook eksternal
           memveto pembuatan window (mis. software overlay/keamanan
           yang menolak window popup/layered dari exe tak dikenal),
           atau class teracuni. Tangga di bawah melewati keduanya:
           turunkan ex-style, lalu buat sebagai window overlapped
           biasa dan restyle jadi popup/layered setelah tercipta,
           terakhir class sistem STATIC yang di-subclass ke wndproc
           kita. SetLastError(0) sebelum tiap percobaan supaya kode
           yang terbaca benar-benar dari percobaan itu. */
        let mut hwnd = HWND::default();
        let mut restyle = false;
        let mut attempts: Vec<String> = Vec::new();
        for (label, ex, style, x, y, w, h) in [
            ("layered+topmost+toolwindow/popup",
             WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
             WS_POPUP, win_x, win_y, WIN_W, WIN_H),
            ("layered+topmost/popup",
             WS_EX_LAYERED | WS_EX_TOPMOST,
             WS_POPUP, win_x, win_y, WIN_W, WIN_H),
            ("polos/popup",
             WINDOW_EX_STYLE(0),
             WS_POPUP, win_x, win_y, WIN_W, WIN_H),
            ("polos/overlapped-default",
             WINDOW_EX_STYLE(0),
             WS_OVERLAPPEDWINDOW,
             CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT, CW_USEDEFAULT),
        ] {
            SetLastError(WIN32_ERROR(0));
            match CreateWindowExW(
                ex, class, w!("Notch Native"), style, x, y, w, h,
                None, None, Some(hinst), None,
            ) {
                Ok(created) if !created.is_invalid() => {
                    hwnd = created;
                    restyle = label == "polos/overlapped-default";
                    break;
                }
                Ok(_) => attempts.push(format!(
                    "{label}: handle kosong, GetLastError {}",
                    GetLastError().0)),
                Err(e) => attempts.push(format!(
                    "{label}: {e}, GetLastError {}", GetLastError().0)),
            }
        }
        if hwnd.is_invalid() {
            /* Terakhir: class sistem STATIC (selalu terdaftar) lalu
               subclass ke wndproc kita. Melewati registrasi class
               sendiri sepenuhnya. */
            SetLastError(WIN32_ERROR(0));
            match CreateWindowExW(
                WINDOW_EX_STYLE(0), w!("STATIC"), w!("Notch Native"),
                WS_POPUP, win_x, win_y, WIN_W, WIN_H,
                None, None, Some(hinst), None,
            ) {
                Ok(created) if !created.is_invalid() => {
                    SetLastError(WIN32_ERROR(0));
                    let prev = SetWindowLongPtrW(
                        created, GWLP_WNDPROC, wndproc as usize as isize);
                    if prev == 0 && GetLastError().0 != 0 {
                        attempts.push(format!(
                            "STATIC/subclass: SetWindowLongPtrW error {}",
                            GetLastError().0));
                        let _ = DestroyWindow(created);
                    } else {
                        hwnd = created;
                        restyle = true;
                    }
                }
                Ok(_) => attempts.push(format!(
                    "STATIC/popup: handle kosong, GetLastError {}",
                    GetLastError().0)),
                Err(e) => attempts.push(format!(
                    "STATIC/popup: {e}, GetLastError {}", GetLastError().0)),
            }
        }
        if hwnd.is_invalid() {
            let msgs: Vec<String> = CREATE_LOG.with(|l| {
                l.borrow().iter().map(|m| format!("0x{m:04X}")).collect()
            });
            return Err(format!(
                "CreateWindowExW gagal semua percobaan:\n{}\n\
                 atom={atom} instance={:p} pos=({win_x},{win_y}) \
                 monitor=({},{})-({},{})\n\
                 pesan ke wndproc saat create: [{}]{}",
                attempts.join("\n"),
                instance.0,
                mi.rcMonitor.left, mi.rcMonitor.top,
                mi.rcMonitor.right, mi.rcMonitor.bottom,
                msgs.join(" "),
                if msgs.is_empty() {
                    " (wndproc tidak pernah dipanggil = veto hook eksternal)"
                } else {
                    ""
                },
            ));
        }
        if restyle {
            /* Window tercipta sebagai overlapped/STATIC: ubah jadi
               popup layered topmost di posisi pill sekarang. */
            let _ = SetWindowLongPtrW(
                hwnd, GWL_EXSTYLE,
                (WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW).0 as isize);
            let _ = SetWindowLongPtrW(hwnd, GWL_STYLE, WS_POPUP.0 as isize);
            let _ = SetWindowPos(
                hwnd, Some(HWND_TOPMOST), win_x, win_y, WIN_W, WIN_H,
                SWP_FRAMECHANGED | SWP_NOACTIVATE);
        }

        let factory: ID2D1Factory = step("D2D1CreateFactory",
            D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None))?;
        let dwrite: IDWriteFactory = step("DWriteCreateFactory",
            DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED))?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
            pixelFormat: D2D1_PIXEL_FORMAT {
                format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
            },
            dpiX: 96.0,
            dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_GDI_COMPATIBLE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = step("CreateDCRenderTarget", factory.CreateDCRenderTarget(&props))?;

        // DIB 32-bit premultiplied untuk UpdateLayeredWindow.
        let mem_dc = CreateCompatibleDC(None);
        let mut bmi = BITMAPINFO::default();
        bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = WIN_W;
        bmi.bmiHeader.biHeight = -WIN_H;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;
        bmi.bmiHeader.biSizeImage = (WIN_W * WIN_H * 4) as u32;
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(h) if !h.is_invalid() && !bits.is_null() => h,
            first => {
                /* Coba lagi lewat DC layar + tinggi positif. */
                let screen = GetDC(None);
                bmi.bmiHeader.biHeight = WIN_H;
                bits = std::ptr::null_mut();
                let retry = CreateDIBSection(
                    Some(screen), &bmi, DIB_RGB_COLORS, &mut bits, None, 0);
                ReleaseDC(None, screen);
                match retry {
                    Ok(h) if !h.is_invalid() && !bits.is_null() => h,
                    _ => return Err(format!(
                        "CreateDIBSection: pertama {first:?}, bits {bits:p}")),
                }
            }
        };
        SelectObject(mem_dc, dib.into());

        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                factory,
                dwrite,
                rt,
                mem_dc,
                dib,
                bits: bits as *mut u32,
                layered_fallback: false,
                w: IDLE_W,
                h: IDLE_H,
                vw: 0.0,
                vh: 0.0,
                expanded: false,
                pinned: false,
                page: 0,
                page_t: 1.0,
                last_tick: 0,
                frame_ms: 0.0,
                second: 61,
                media: MediaInfo::default(),
                media_rx: spawn_media_poll(),
                media_at: 0,
                volume: volume_get().unwrap_or(0.59),
                drag: Drag::None,
                pomo_focus: true,
                pomo_left: 25.0 * 60.0,
                pomo_running: false,
                pomo_sessions: 0,
                water_ml: load_state().0,
                todos: load_state().1,
                notif_rx: spawn_notif_poll(),
                notifs: Vec::new(),
                seen_notif: std::collections::HashSet::new(),
                toast: None,
            });
        });
        /* Tampilkan dulu baru present: UpdateLayeredWindow pada
           jendela yang belum pernah ditampilkan bisa tidak
           menghasilkan apa-apa di sebagian konfigurasi. */
        tray_icon(hwnd, true);
        let _ = ShowWindow(hwnd, SW_SHOWNA);
        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0,
                             SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
        STATE.with(|s| {
            if let Some(st) = s.borrow_mut().as_mut() {
                st.draw(hwnd);
            }
        });
        SetTimer(Some(hwnd), 1, 8, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        Ok(())
    }
}
