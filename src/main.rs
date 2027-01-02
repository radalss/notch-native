//! Notch Native — konversi bertahap Notch Island (Tauri/WebView2)
//! ke full native Rust (Win32 + Direct2D), tanpa browser engine.
//!
//! Tahap 1 (shell harian): pill idle kucing+jam+baterai (equalizer
//! hanya saat musik play), hover expand tanpa bounce, panel Music
//! asli dari Windows media session (judul/artis, seek, prev/play/
//! next, slider volume endpoint), dock 4 halaman beda warna yang
//! bisa diklik, Pomodoro jalan, Water + Todo persisten, pin,
//! tray menu, single-instance, album art asli (WIC) + lirik sinkron
//! LRCLIB toggle-only panel 650 klik baris seek. Halaman lain menyusul per
//! tahap (lihat NATIVE-ROADMAP.md); versi WebView2 tetap fallback.
//!
//! Klik kanan pill / tray: menu keluar.

#![windows_subsystem = "windows"]

use std::cell::{Cell, RefCell};
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use windows::core::{w, HSTRING, Interface, Param, Result, PCWSTR};
use windows_numerics::{Matrix3x2, Vector2};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::{IAudioEndpointVolume, IAudioMeterInformation};
use windows::Win32::Media::Audio::{eConsole, eRender, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Power::GetSystemPowerStatus;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateMutexW, GetCurrentProcess, GetCurrentProcessId};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::Shell::{Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, ReleaseCapture, SetCapture, VK_ESCAPE};
use windows::Win32::UI::WindowsAndMessaging::*;

// Ukuran logis sama dengan Notch Island (panel 494, dock 252).
const WIN_W: i32 = 900;
const WIN_H: i32 = 760;
/* Ukuran logis Settings (detach), sama preview. */
pub const SET_W: f32 = 816.0;
pub const SET_H: f32 = 728.0;

/* Skala universal ikut resolusi + DPI monitor tempat pill
   berada. Seluruh UI digambar di koordinat logis tetap
   (900x760, panel 680x364, Settings 816x728 — terkunci
   mockup), lalu dipresentasikan diskalakan: jendela + DIB
   fisik = logis x skala, D2D SetTransform(skala), mouse
   dibagi skala sebelum hit-test. Jadi proporsi di layar
   sama di semua resolusi dan teks tetap tajam (bukan
   bitmap di-stretch).
   Referensi desain 1920x1080 @100%: skala 1 persis seperti
   dulu. Rumus: skala = (DPI/96) x fit, fit = min(lebar
   logis/1920, tinggi logis/1080) dibatasi 0,75..1,5 supaya
   di layar kecil teks tidak kekecilan dan di layar besar
   pill tidak raksasa. Contoh: 1366x768@100% -> 0,75
   (pill 210x55 jadi 158x41, dulu kegedean), 1280x720 -> 0,75,
   1920x1080@125% -> 1,0, 2560x1440@100% -> 1,33,
   3840x2160@200% -> 2,0. Setting Notch size 115/130/150
   tetap pengali relatif di atas skala ini (pill idle saja). */
fn compute_ui_scale(phys_w: i32, phys_h: i32, dpi: u32) -> f32 {
    if phys_w <= 0 || phys_h <= 0 { return 1.0; }
    let dpi_f = (dpi.max(48) as f32 / 96.0).clamp(0.5, 3.0);
    let logical_w = phys_w as f32 / dpi_f;
    let logical_h = phys_h as f32 / dpi_f;
    let fit = (logical_w / 1920.0).min(logical_h / 1080.0).clamp(0.75, 1.5);
    (dpi_f * fit).clamp(0.6, 2.5)
}
thread_local! {
    /* Di Cell terpisah seperti SETTINGS_HWND: wndproc membaca
       skala untuk membagi koordinat mouse tanpa borrow STATE. */
    static UI_SCALE: Cell<f32> = const { Cell::new(1.0) };
}
pub fn ui_scale() -> f32 { UI_SCALE.with(|c| c.get()) }
fn set_ui_scale(v: f32) { UI_SCALE.with(|c| c.set(v)); }
/* Ukuran fisik (piksel layar) dari ukuran logis. */
pub fn scaled(v: f32) -> i32 { (v * ui_scale()).round().max(1.0) as i32 }
pub fn win_phys_w() -> i32 { scaled(WIN_W as f32) }
pub fn win_phys_h() -> i32 { scaled(WIN_H as f32) }
pub fn settings_phys_w() -> i32 { scaled(SET_W) }
pub fn settings_phys_h() -> i32 { scaled(SET_H) }
/* Skala untuk monitor tertentu + DPI-nya (0 = tidak tahu). */
unsafe fn monitor_ui_scale(monitor: HMONITOR, dpi: u32) -> (f32, MONITORINFO) {
    let mut mi = MONITORINFO {
        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    let _ = GetMonitorInfoW(monitor, &mut mi);
    let dpi = if dpi > 0 { dpi } else {
        let (mut dx, mut dy) = (96u32, 96u32);
        let _ = GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        dx
    };
    (compute_ui_scale(mi.rcMonitor.right - mi.rcMonitor.left,
                      mi.rcMonitor.bottom - mi.rcMonitor.top, dpi), mi)
}
fn scale_matrix(s: f32) -> Matrix3x2 {
    Matrix3x2 { M11: s, M12: 0.0, M21: 0.0, M22: s, M31: 0.0, M32: 0.0 }
}
mod attachments;
mod dragout;
mod droptarget;
mod full;
mod media_clock;
mod translate;
mod update;
const IDLE_W: f32 = 210.0; // lebar minimum pill idle preview
pub const VERSION: &str = env!("CARGO_PKG_VERSION"); // ikut Cargo.toml, terlihat di About + tray
const IDLE_H: f32 = 55.0; // tinggi pill idle preview
const OPEN_W: f32 = 494.0;
const LYRICS_W: f32 = 650.0;
/* Pill lirik idle melebar mengikuti panjang baris aktif
   (diukur DirectWrite), dibatasi supaya tetap di dalam jendela. */
const LYRIC_PILL_MAX_W: f32 = 643.0;
const LYRIC_PILL_PAD: f32 = 123.0; // pad total preview: 26+30+8 kiri, 8+25+26 kanan
/* Toast notif pill: ikon 26 di kiri 16 + gap 10, teks mulai
   52, pad kanan 18 (overhead 70). Lebar mengikuti teks
   terukur DirectWrite, teks maks 420 -> pill maks 490,
   selebihnya ellipsis (bukan kepotong di tepi pill). */
const NOTIF_TOAST_OVERHEAD: f32 = 70.0;
const NOTIF_TOAST_TEXT_MAX_W: f32 = 420.0;
const NOTIF_TOAST_MIN_W: f32 = 240.0;
const OPEN_H: f32 = 252.0;
/* Header panel (pin/expand/baterai/tanggal/jam/equalizer)
   berakhir sekitar y=41. Kolom lirik wajib mulai di bawahnya
   supaya baris aktif tidak pernah menimpa header. */
const LYRIC_VIEW_TOP: f32 = 48.0;
const LYRIC_VIEW_BOTTOM_PAD: f32 = 72.0; // ruang dock di bawah panel
/* Notifications sama preview: panel 560x330, expand 840x520. */
const NOTIF_W: f32 = 560.0;
const NOTIF_H: f32 = 330.0;
const NOTIF_FULL_W: f32 = 840.0;
const NOTIF_FULL_H: f32 = 520.0;
/* Expand halaman lain tetap di pill 680x364 (mockup ACC
   2026-12-26, sama preview); Notifications 840x520. */
const FULL_W: f32 = 680.0;
const FULL_H: f32 = 364.0;
const WM_TRAY: u32 = WM_APP + 1;

const PAGES: [&str; 17] = ["Music", "Pomodoro", "Water", "Shelf", "TodoList",
    "Ask AI", "Widgets", "Prayer", "Clipboard", "OCR", "Timer", "Calendar",
    "Notes", "Translate", "Today", "Notifications", "Settings"];
/* Warna dock aktif per halaman, sama preview notch-preview__5.html. */
const PAGE_COLORS: [(f32, f32, f32); 17] = [
    (0.98, 0.31, 0.42), (1.00, 0.27, 0.23), (0.30, 0.70, 1.00),
    (1.00, 0.62, 0.04), (0.19, 0.82, 0.35), (0.75, 0.35, 0.95),
    (0.39, 0.82, 1.00), (0.20, 0.83, 0.65), (0.56, 0.56, 0.58),
    (0.25, 0.78, 0.88), (1.00, 0.58, 0.00), (0.04, 0.52, 1.00),
    (1.00, 0.84, 0.04), (0.37, 0.36, 0.90), (1.00, 0.48, 0.35),
    (1.00, 0.41, 0.38), (0.78, 0.64, 0.29),
];


/* Siluet luar pill/panel. Classic (default) sejak v0.5.32
   memakai bahu atas CONCAVE ("beleber", ACC mockup Aru
   2027-01-01): panel nempel tepi atas layar, sisi atas
   melengkung MASUK ke badan panel (bukan sudut membulat
   keluar / kapsul pure-rounded), bawah membulat convex.
   Idle/toast/HUD: bahu 18, bawah 30. Panel expand:
   bahu 24, bawah 48. Keduanya morph mengikuti progres
   expand yang sama dengan animasi ukuran (termasuk
   reducedMotion/animSpeed lewat spring w/h). Floating
   tetap pure-rounded lama. Semua koordinat logis; skala
   universal diterapkan transform D2D + pembagian mouse,
   skala Notch size hanya mengalikan bentuk idle. */
#[derive(Clone, Copy)]
struct Silhouette {
    floating: bool,
    shoulder: f32, // radius bahu concave Classic (0 = Floating)
    bottom: f32,   // radius bawah convex / radius Floating
}
impl Silhouette {
    /* Bentuk sangat pendek (minimal 40 / almost-hidden 38)
       tidak muat bahu+bawah penuh: keduanya diskalakan
       proporsional supaya path tidak saling memotong.
       Bentuk normal (idle 55, toast 60, panel >=78) tidak
       terkena clamp ini. */
    fn fitted(self, w: f32, h: f32) -> Self {
        let mut sil = self;
        if !sil.floating && sil.shoulder + sil.bottom > h && h > 0.0 {
            let k = h / (sil.shoulder + sil.bottom);
            sil.shoulder *= k;
            sil.bottom *= k;
        }
        sil.bottom = sil.bottom.min((w / 2.0).max(0.0));
        sil
    }
    /* Titik lokal (relatif kiri-atas BADAN panel) di dalam
       siluet? Dipakai hover polling + WM_NCHITTEST supaya
       cutout bahu concave dan sudut bawah benar-benar
       click-through, bukan rect penuh. */
    fn contains(self, px: f32, py: f32, w: f32, h: f32) -> bool {
        let sil = self.fitted(w, h);
        if sil.floating {
            // Rect membulat lama: y 6..h, radius seragam.
            let (top, r) = (6.0f32, sil.bottom.min(((h - 6.0) / 2.0).max(0.0)));
            if px < 0.0 || px > w || py < top || py > h { return false; }
            let cx = px.clamp(r, (w - r).max(r));
            let cy = py.clamp(top + r, (h - r).max(top + r));
            return (px - cx).powi(2) + (py - cy).powi(2) <= r * r;
        }
        if py < 0.0 || py > h { return false; }
        let (s, r) = (sil.shoulder, sil.bottom);
        if py < s {
            // Bahu concave: batas kiri kurva lingkaran pusat
            // (-s, s); di y=0 badan melebar s ke tiap sisi
            // (menyatu tepi layar), di y=s tepat selebar badan.
            let dx = (s * s - (py - s).powi(2)).max(0.0).sqrt();
            return px >= -s + dx && px <= w + s - dx;
        }
        if px < 0.0 || px > w { return false; }
        if py > h - r {
            let cx = px.clamp(r, (w - r).max(r));
            return (px - cx).powi(2) + (py - (h - r)).powi(2) <= r * r;
        }
        true
    }
}


/* ===== Animasi tekan terpusat (v0.5.30, ACC Aru) =====
   Satu mekanisme untuk semua tombol/kontrol klik: saat draw,
   primitif rrect/circle berukuran tombol mendaftarkan kandidat
   rect-nya (kontrol tanpa latar mendaftarkan eksplisit lewat
   State::pressable); klik yang tertangani memilih kandidat
   terkecil yang memuat titik klik, lalu primitif di dalam rect
   itu menyusut membal (scale ±0,92 -> spring) + ring aksen
   mengembang memudar ±0,35 dtk. Aksi klik tetap jalan seketika,
   animasi murni visual, hit area tidak berubah. */
#[derive(Clone, Copy)]
pub struct PressRect {
    pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub r: f32,
    pub accent: (f32, f32, f32), pub explicit: bool,
}
#[derive(Clone, Copy)]
struct PressAnim {
    rect: PressRect, started: u64, dur: u64, surface: u8,
    page: usize, all_open: bool, settings_menu: usize, reduced: bool,
}
thread_local! {
    static PRESS: RefCell<Option<PressAnim>> = const { RefCell::new(None) };
    static PRESS_CANDIDATES: RefCell<[Vec<PressRect>; 2]> =
        const { RefCell::new([Vec::new(), Vec::new()]) };
    static DRAW_SURFACE: Cell<u8> = const { Cell::new(0) };
    static DRAW_CONTEXT: Cell<(usize, bool, usize)> = const { Cell::new((0, false, 0)) };
}
pub fn press_begin_draw(surface: u8, page: usize, all_open: bool, settings_menu: usize) {
    DRAW_SURFACE.with(|c| c.set(surface));
    DRAW_CONTEXT.with(|c| c.set((page, all_open, settings_menu)));
    PRESS_CANDIDATES.with(|c| {
        if let Ok(mut v) = c.try_borrow_mut() {
            v[surface as usize].clear();
        }
    });
}
pub fn press_register(rect: PressRect) {
    // Eksplisit = kontrol yang memang didaftarkan (boleh lebar,
    // mis. action Settings/Water ring); otomatis dari latar
    // dibatasi ukuran tombol supaya baris list panjang/panel
    // tidak ikut menyusut.
    let (max_w, max_h) = if rect.explicit { (560.0, 180.0) } else { (220.0, 64.0) };
    if rect.w < 14.0 || rect.h < 14.0 || rect.w > max_w || rect.h > max_h {
        return;
    }
    let surface = DRAW_SURFACE.with(|c| c.get()) as usize;
    PRESS_CANDIDATES.with(|c| {
        if let Ok(mut v) = c.try_borrow_mut() {
            let list = &mut v[surface];
            if list.len() < 600
                && !list.iter().any(|e| (e.x - rect.x).abs() < 0.5
                    && (e.y - rect.y).abs() < 0.5
                    && (e.w - rect.w).abs() < 0.5
                    && (e.h - rect.h).abs() < 0.5
                    && e.explicit == rect.explicit) {
                list.push(rect);
            }
        }
    });
}
fn press_progress(p: &PressAnim, now: u64) -> Option<f32> {
    let age = now.saturating_sub(p.started);
    if age >= p.dur { None } else { Some(age as f32 / p.dur as f32) }
}
pub fn press_active(surface: u8) -> bool {
    let now = full::now_tick();
    PRESS.with(|c| {
        let mut slot = c.borrow_mut();
        match *slot {
            Some(p) if press_progress(&p, now).is_some() => p.surface == surface,
            Some(_) => { *slot = None; false }
            None => false,
        }
    })
}
fn press_scale(p: &PressAnim, t: f32) -> f32 {
    let depth = if p.reduced { 0.02 } else { 0.08 };
    if t < 0.35 {
        let e = 1.0 - (1.0 - t / 0.35).powi(3);
        1.0 - depth * e
    } else {
        // Spring balik dengan overshoot kecil (easeOutBack).
        let u = (t - 0.35) / 0.65;
        let back = 1.0 + 2.2 * (u - 1.0).powi(3) + 1.2 * (u - 1.0).powi(2);
        1.0 - depth * (1.0 - back)
    }
}
/* Transform primitif di dalam rect tekan: Some((scale, cx, cy))
   bila bentuk berpusat di dalam rect dan tidak jauh lebih besar
   dari rect-nya (panel/kartu besar tidak ikut menyusut). */
fn press_transform(cx: f32, cy: f32, w: f32, h: f32) -> Option<(f32, f32, f32)> {
    let now = full::now_tick();
    let surface = DRAW_SURFACE.with(|c| c.get());
    let (page, all_open, settings_menu) = DRAW_CONTEXT.with(|c| c.get());
    PRESS.with(|c| {
        let slot = c.borrow();
        let p = (*slot)?;
        if p.surface != surface { return None; }
        // Konteks sama: sesudah navigasi halaman/menu, elemen baru
        // di rect lama tidak ikut menyusut (ring tetap tampil).
        let same_ctx = if surface == 1 {
            p.rect.x < 239.0 || p.settings_menu == settings_menu
        } else {
            p.page == page && p.all_open == all_open
        };
        if !same_ctx { return None; }
        let r = p.rect;
        if cx < r.x - 3.0 || cx > r.x + r.w + 3.0
            || cy < r.y - 3.0 || cy > r.y + r.h + 3.0
            || w > r.w * 1.3 + 10.0 || h > r.h * 1.3 + 10.0 {
            return None;
        }
        let t = press_progress(&p, now)?;
        Some((press_scale(&p, t), r.x + r.w / 2.0, r.y + r.h / 2.0))
    })
}
fn press_map(v: f32, center: f32, scale: f32) -> f32 {
    center + (v - center) * scale
}
/* Album art ter-decode: BGRA premultiplied 124x124, sudut
   membulat sudah dimask di piksel supaya DrawBitmap langsung rapi. */
struct Art {
    px: Vec<u8>,
    // Warna album untuk gradasi (sampleAlbumColor WebView).
    color: Option<(u8, u8, u8)>,
}
const ART_SIZE: u32 = 124;

#[derive(Clone, Default)]
struct MediaInfo {
    available: bool,
    title: String,
    artist: String,
    album: String,
    playing: bool,
    position: f64,
    duration: f64,
    art: Option<Arc<Art>>,
}

#[derive(PartialEq, Clone, Copy)]
enum Drag {
    None,
    Seek,
    Volume,
    NotifScroll,
    ListScroll,
    DockScroll,
    LyricScroll,
    NoteSelect, // drag block teks di editor Quick Notes
    ShelfDragOut, // kandidat/aktif drag file Shelf keluar (OLE)
    TranslatePicker, // drag scroll daftar bahasa Translate
}

/* Sesi drag file eksternal (OLE IDropTarget): snapshot
   keadaan sebelum drag supaya DragLeave/Esc/cancel bisa
   mengembalikan persis halaman/panel sebelumnya. */
#[derive(Clone, Copy)]
struct DropSession {
    expanded: bool,
    page: usize,
    all_open: bool,
    page_full: bool,
    notif_full: bool,
    ai_chat: bool,
    pinned: bool,
    focus: &'static str,
    route: u8, // 1 Shelf, 2 Ask AI, 3 OCR
    leave_at: u64, // 0 = kursor di zona; >0 = grace restore
}

struct State {
    factory: ID2D1Factory,
    dwrite: IDWriteFactory,
    rt: ID2D1DCRenderTarget,
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut u32,
    dib_w: i32, // ukuran fisik DIB = 900 x skala universal
    dib_h: i32,
    scale_at: u64, // cek ulang resolusi/DPI terakhir (tick)
    layered_fallback: bool,
    w: f32,
    h: f32,
    vw: f32,
    vh: f32,
    expanded: bool,
    pinned: bool,
    page: usize,
    page_t: f32,
    prev_page: Option<usize>, // halaman lama selama crossfade
    page_dir: f32, // arah slide mengikuti posisi dock (+1/-1)
    last_tick: u64,
    frame_ms: f32,
    second: u16,
    media: MediaInfo,
    media_rx: Receiver<MediaInfo>,
    media_at: u64,
    media_pending_seek: Option<media_clock::PendingSeek>,
    volume: f32,
    eq_smooth: [f32; 4], // level bar EQ hasil smoothing peak WASAPI
    eq_tick: u64,
    eq_at: u64, // poll peak terakhir (125ms, sama WebView)
    eq_retry_at: u64, // bila peak gagal, coba lagi setelah ini
    drag: Drag,
    pomo_focus: bool,
    pomo_left: f32,
    pomo_running: bool,
    pomo_sessions: u32,
    water_ml: u32,
    todos: Vec<(bool, String, i64)>, // done, task, tanggal (hari sejak epoch)
    notif_rx: Receiver<Vec<Notif>>,
    notifs: Vec<Notif>,
    seen_notif: std::collections::HashSet<u32>,
    notif_init: bool, // poll pertama selesai (seed, tanpa toast)
    toast: Option<(Notif, u32, u64)>, // notif, burst count, until tick
    // Toast charge/device persis preview (#mini-charge/#mini-device):
    // antre setelah notif, durasi 3,5 dtk, animasi masuk spring.
    charge_toast: Option<(bool, u8, u64, u64)>, // plugged, pct, start, until
    charge_queue: Option<bool>,
    charge_stable: Option<bool>, // status cas stabil terakhir
    charge_pending: Option<(bool, u64)>, // kandidat + sejak tick (debounce 1,2 dtk)
    device_toast: Option<(String, &'static str, bool, u64, u64)>, // nama, kind, connected, start, until
    device_queue: Vec<(String, &'static str, bool)>,
    known_devices: Option<Vec<DeviceInfo>>,
    pending_devices: std::collections::HashMap<String, u8>,
    device_rx: Receiver<Vec<DeviceInfo>>,
    device_poll_on: std::sync::Arc<std::sync::atomic::AtomicBool>,
    history: Vec<Notif>, // riwayat per app, terbaru dulu, maks 200
    notif_open: std::collections::HashSet<String>, // grup terbuka (bisa banyak, seperti preview)
    notif_scroll: f32,
    notif_scroll_target: f32,
    notif_full: bool, // expand 840x520 seperti preview
    page_full: bool, // expand 680x364 halaman Music/Pomodoro/Water/Todo
    ai_return_page: Option<usize>, // halaman sebelum Ask AI (tombol back preview)
    esc_down: bool, // edge-trigger Esc (jendela tidak fokus)
    notif_drag: Option<(f32, f32, f32, f32, bool)>, // start x,y, scroll awal, klik tertunda?
    hover_hold_h: f32,
    undo: Option<UndoClear>,
    icon_bmps: std::collections::HashMap<usize, ID2D1Bitmap>,
    lyrics_on: bool,
    lyric_key: String,
    lyric_state: &'static str, // "", "loading", "synced", "plain", "none"
    lyric_lines: Vec<(f64, String)>,
    lyric_tx: std::sync::mpsc::Sender<(String, &'static str, Vec<(f64, String)>)>,
    lyric_rx: Receiver<(String, &'static str, Vec<(f64, String)>)>,
    lyric_pill_line: String, // baris yang sudah diukur lebarnya
    lyric_pill_text: String, // teks tampil (di-ellipsis hanya bila > max)
    lyric_pill_w: f32,
    lyric_pill_prev: String, // baris sebelumnya untuk crossfade
    lyric_pill_fade: f32, // 0..1 progres crossfade baris lirik pill
    lyric_last_active: usize, // hysteresis: baris aktif terakhir
    lyric_active_key: String, // lagu pemilik lyric_last_active
    lyric_scroll: f32, // scroll daftar lirik panel
    lyric_hold_until: u64, // scroll manual: tahan auto-scroll 4 dtk
    hover_latch: bool, // latch: kursor diam tidak membuka ulang pill
    hover_hold_w: f32, // >0: tahan panel terbuka selebar ini (toggle lirik off)
    last_cursor: (i32, i32),
    last_interact: u64,
    fs_hidden: bool,
    art_bmp: Option<(usize, ID2D1Bitmap)>,
    // Gradasi album crossfade .85s (grad-layer WebView).
    grad_key: String,
    grad_from: Option<(f32, f32, f32)>,
    grad_to: Option<(f32, f32, f32)>,
    grad_start: u64,
    full: full::Full,
    main_hwnd: isize,
    drop_session: Option<DropSession>,
    drop_target: Option<windows::Win32::System::Ole::IDropTarget>,
    attach_bmps: std::collections::HashMap<u64, ID2D1Bitmap>,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    static CREATE_LOG: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
    /* HWND Settings di Cell terpisah: wndproc TIDAK boleh borrow
       STATE untuk mengeceknya. Pesan sinkron (WM_WINDOWPOSCHANGING
       dari SetWindowPos di tick/draw, WM_DESTROY dari DestroyWindow)
       masuk saat STATE sedang di-borrow_mut -> RefCell panic ->
       panic=abort + subsystem windows = proses mati diam-diam
       tanpa error (v0.4.0 tidak mau kebuka di PC Aru). */
    static SETTINGS_HWND: Cell<isize> = const { Cell::new(0) };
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
fn mix_color(c1: D2D1_COLOR_F, c2: D2D1_COLOR_F, t: f32) -> D2D1_COLOR_F {
    let t = t.clamp(0.0, 1.0);
    color(c1.r + (c2.r - c1.r) * t, c1.g + (c2.g - c1.g) * t,
          c1.b + (c2.b - c1.b) * t, c1.a + (c2.a - c1.a) * t)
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

/* Viewport vertikal lirik: selalu di bawah header dan di atas
   dock. Saat animasi panel masih sangat pendek (atau tinggi
   tidak valid), bottom dijepit ke top sehingga tingginya nol,
   bukan negatif dan bukan naik ke wilayah header. */
fn lyric_viewport(panel_h: f32) -> (f32, f32) {
    let top = LYRIC_VIEW_TOP;
    let bottom = if panel_h.is_finite() {
        (panel_h - LYRIC_VIEW_BOTTOM_PAD).max(top)
    } else {
        top
    };
    (top, bottom)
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
            // ACLineStatus: 0=baterai, 1=colok, 255=tidak diketahui
            // (pakai bit charging BatteryFlag saja bila 255).
            (pct, if s.ACLineStatus == 255 { s.BatteryFlag & 8 != 0 }
                  else { s.ACLineStatus == 1 })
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

/* ---- peak audio asli (WASAPI IAudioMeterInformation),
   port persis WebView lib.rs audio_peak: meter endpoint render
   default di-cache thread-local, error -> cache dibuang. ---- */
fn audio_peak() -> Option<f32> {
    thread_local! {
        static METER: RefCell<Option<IAudioMeterInformation>> = const { RefCell::new(None) };
    }
    METER.with(|cell| {
        let mut slot = cell.borrow_mut();
        if slot.is_none() {
            unsafe {
                let enumerator: IMMDeviceEnumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let device = enumerator.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
                *slot = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None).ok();
            }
        }
        let meter = slot.as_ref()?;
        match unsafe { meter.GetPeakValue() } {
            Ok(v) => Some(v.clamp(0.0, 1.0)),
            Err(_) => { *slot = None; None }
        }
    })
}

/* ---- media session Windows (GSMTC), poll di thread sendiri
   supaya RequestAsync tidak mengganjal animasi UI. ---- */
fn media_session() -> Option<windows::Media::Control::GlobalSystemMediaTransportControlsSession> {
    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionManager;
    let manager = GlobalSystemMediaTransportControlsSessionManager::RequestAsync().ok()?.get().ok()?;
    manager.GetCurrentSession().ok()
}
/* Baca thumbnail media session -> bytes gambar (JPEG/PNG). */
fn thumbnail_bytes(
    props: &windows::Media::Control::GlobalSystemMediaTransportControlsSessionMediaProperties,
) -> Option<Vec<u8>> {
    use windows::Storage::Streams::DataReader;
    let thumb = props.Thumbnail().ok()?;
    let stream = thumb.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()?;
    if size == 0 || size > 8_000_000 {
        return None;
    }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(size as u32).ok()?.get().ok()?;
    let mut bytes = vec![0u8; size as usize];
    reader.ReadBytes(&mut bytes).ok()?;
    Some(bytes)
}

/* Decode bytes gambar via WIC -> BGRA premultiplied, crop tengah
   persegi, resize ART_SIZE, mask sudut membulat. */
fn decode_art(bytes: &[u8]) -> Option<Arc<Art>> {
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPBGRA, IWICImagingFactory,
        WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::CLSCTX_INPROC_SERVER;
    use windows::Win32::UI::Shell::SHCreateMemStream;
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let stream = SHCreateMemStream(Some(bytes))?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        let converter = factory.CreateFormatConverter().ok()?;
        converter
            .Initialize(&frame, &GUID_WICPixelFormat32bppPBGRA,
                        WICBitmapDitherTypeNone, None, 1.0, WICBitmapPaletteTypeCustom)
            .ok()?;
        let (mut w, mut h) = (0u32, 0u32);
        converter.GetSize(&mut w, &mut h).ok()?;
        if w == 0 || h == 0 || w > 4096 || h > 4096 {
            return None;
        }
        let stride = w * 4;
        let mut src = vec![0u8; (stride * h) as usize];
        converter.CopyPixels(std::ptr::null(), stride, &mut src).ok()?;
        // Crop tengah persegi + resize bilinear sederhana.
        let side = w.min(h) as f32;
        let ox = (w as f32 - side) / 2.0;
        let oy = (h as f32 - side) / 2.0;
        let n = ART_SIZE as usize;
        let mut px = vec![0u8; n * n * 4];
        for y in 0..n {
            for x in 0..n {
                let sx = ox + (x as f32 + 0.5) / n as f32 * side - 0.5;
                let sy = oy + (y as f32 + 0.5) / n as f32 * side - 0.5;
                let x0 = sx.floor().clamp(0.0, (w - 1) as f32) as usize;
                let y0 = sy.floor().clamp(0.0, (h - 1) as f32) as usize;
                let x1 = (x0 + 1).min((w - 1) as usize);
                let y1 = (y0 + 1).min((h - 1) as usize);
                let fx = (sx - x0 as f32).clamp(0.0, 1.0);
                let fy = (sy - y0 as f32).clamp(0.0, 1.0);
                for c in 0..4 {
                    let p = |xx: usize, yy: usize| src[(yy * w as usize + xx) * 4 + c] as f32;
                    let v = p(x0, y0) * (1.0 - fx) * (1.0 - fy)
                        + p(x1, y0) * fx * (1.0 - fy)
                        + p(x0, y1) * (1.0 - fx) * fy
                        + p(x1, y1) * fx * fy;
                    px[(y * n + x) * 4 + c] = v.round() as u8;
                }
                // Mask sudut membulat (radius 24 di skala 124).
                let (cx, cy, r) = (x as f32, y as f32, 24.0f32);
                let dx = (r - cx).max(cx - (n as f32 - 1.0 - r)).max(0.0);
                let dy = (r - cy).max(cy - (n as f32 - 1.0 - r)).max(0.0);
                let d = (dx * dx + dy * dy).sqrt();
                if d > r {
                    let f = ((r + 1.0 - d).clamp(0.0, 1.0) * 255.0) as u32;
                    for c in 0..4 {
                        let i = (y * n + x) * 4 + c;
                        px[i] = (px[i] as u32 * f / 255) as u8;
                    }
                }
            }
        }
        /* Warna album persis sampleAlbumColor WebView: grid
           24x24 di area crop, rata-rata piksel jenuh
           (max-min>40, max>50); kalau tidak ada, semua piksel. */
        let color = {
            let (mut r, mut g, mut b, mut n) = (0f32, 0f32, 0f32, 0f32);
            let (mut r2, mut g2, mut b2, mut n2) = (0f32, 0f32, 0f32, 0f32);
            for gy in 0..24 {
                for gx in 0..24 {
                    let sx = (ox + (gx as f32 + 0.5) / 24.0 * side) as usize;
                    let sy = (oy + (gy as f32 + 0.5) / 24.0 * side) as usize;
                    let i = (sy.min((h - 1) as usize) * w as usize
                             + sx.min((w - 1) as usize)) * 4;
                    let (bb, gg, rr, aa) =
                        (src[i] as f32, src[i + 1] as f32, src[i + 2] as f32, src[i + 3] as f32);
                    if aa < 8.0 { continue; }
                    // BGRA premultiplied -> unpremultiply.
                    let (rr, gg, bb) = (rr * 255.0 / aa, gg * 255.0 / aa, bb * 255.0 / aa);
                    r2 += rr; g2 += gg; b2 += bb; n2 += 1.0;
                    let mx = rr.max(gg).max(bb);
                    let mn = rr.min(gg).min(bb);
                    if mx - mn > 40.0 && mx > 50.0 {
                        r += rr; g += gg; b += bb; n += 1.0;
                    }
                }
            }
            if n > 0.0 {
                Some(((r / n).round() as u8, (g / n).round() as u8, (b / n).round() as u8))
            } else if n2 > 0.0 {
                Some(((r2 / n2).round() as u8, (g2 / n2).round() as u8, (b2 / n2).round() as u8))
            } else { None }
        };
        Some(Arc::new(Art { px, color }))
    }
}

fn spawn_media_poll() -> Receiver<MediaInfo> {
    let (tx, rx) = channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut art_key = String::new();
        let mut art_cache: Option<Arc<Art>> = None;
        // Deteksi EndTime=Position (plugin AIMP): durasi ikut naik
        // persis mengikuti posisi, sisa waktu selalu ~0.
        let mut tl_key = String::new();
        let mut tl_prev_pos = 0.0f64;
        let mut tl_prev_dur = 0.0f64;
        let mut tl_track_count = 0u32;
        let mut tl_duration_unknown = false;
        loop {
            let mut info = MediaInfo::default();
            if let Some(session) = media_session() {
                info.available = true;
                if let Ok(props) = session.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
                    info.title = props.Title().map(|v| v.to_string()).unwrap_or_default();
                    info.artist = props.Artist().map(|v| v.to_string()).unwrap_or_default();
                    info.album = props.AlbumTitle().map(|v| v.to_string()).unwrap_or_default();
                    /* Album art asli: decode hanya saat lagu ganti. */
                    let key = format!("{}|{}|{}", info.title, info.artist, info.album);
                    if key != art_key {
                        art_key = key;
                        art_cache = thumbnail_bytes(&props).and_then(|b| decode_art(&b));
                    }
                    info.art = art_cache.clone();
                }
                if let Ok(pb) = session.GetPlaybackInfo() {
                    use windows::Media::Control::GlobalSystemMediaTransportControlsSessionPlaybackStatus as St;
                    info.playing = pb.PlaybackStatus().map(|s| s == St::Playing).unwrap_or(false);
                }
                if let Ok(tl) = session.GetTimelineProperties() {
                    let raw_pos = tl.Position().map(|p| p.Duration as f64 / 1e7).unwrap_or(0.0);
                    let start = tl.StartTime().map(|p| p.Duration as f64 / 1e7).unwrap_or(0.0);
                    let end = tl.EndTime().map(|p| p.Duration as f64 / 1e7).unwrap_or(0.0);
                    /* Position adalah snapshot per LastUpdatedTime, dan
                       banyak app (Chrome/Spotify) hanya memperbaruinya
                       sesekali. Umur snapshot ditambahkan di
                       normalize_timeline. Timeline rusak dari plugin
                       (EndTime kosong / = posisi / sangat kecil) jadi
                       durasi tidak diketahui (0) dan posisi TIDAK
                       dijepit ke 0 — itu penyebab lirik AIMP
                       maju-mundur-maju (sawtooth tiap poll). */
                    let age = if info.playing {
                        tl.LastUpdatedTime().ok().map(|updated| {
                            // DateTime: 100ns sejak 1601-01-01 UTC.
                            let updated_unix =
                                updated.UniversalTime as f64 / 1e7 - 11_644_473_600.0;
                            let now_unix = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH)
                                .map(|d| d.as_secs_f64()).unwrap_or(0.0);
                            now_unix - updated_unix
                        })
                    } else { None };
                    let norm = media_clock::normalize_timeline(
                        raw_pos, start, end, info.playing, age);
                    info.position = norm.position;
                    info.duration = norm.duration;
                    let key = format!("{}|{}|{}", info.title, info.artist, info.album);
                    if key != tl_key {
                        tl_key = key;
                        tl_prev_pos = 0.0;
                        tl_prev_dur = 0.0;
                        tl_track_count = 0;
                        tl_duration_unknown = false;
                    }
                    if tl_duration_unknown {
                        info.duration = 0.0;
                    } else if media_clock::duration_tracks_position(
                        tl_prev_pos, tl_prev_dur, info.position, info.duration)
                    {
                        tl_track_count += 1;
                        if tl_track_count >= 2 {
                            tl_duration_unknown = true;
                            info.duration = 0.0;
                        }
                    } else {
                        tl_track_count = 0;
                    }
                    tl_prev_pos = info.position;
                    if norm.duration > 0.0 {
                        tl_prev_dur = norm.duration;
                    }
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


/* ---- lirik sinkron LRCLIB via WinHTTP native ----
   Hanya judul/artis/album/durasi yang dikirim, sama seperti
   versi WebView2. Fetch di thread sendiri. */
fn url_encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            _ => out += &format!("%{b:02X}"),
        }
    }
    out
}

fn https_get(host: &str, path: &str) -> Option<String> {
    use windows::Win32::Networking::WinHttp::*;
    unsafe {
        let session = WinHttpOpen(
            w!("NotchNative/0.1"),
            WINHTTP_ACCESS_TYPE_DEFAULT_PROXY,
            None,
            None,
            0,
        );
        if session.is_null() {
            return None;
        }
        let _ = WinHttpSetTimeouts(session, 5000, 5000, 5000, 8000);
        let host_w: Vec<u16> = host.encode_utf16().chain(std::iter::once(0)).collect();
        let conn = WinHttpConnect(session, PCWSTR(host_w.as_ptr()), 443, 0);
        let mut body: Option<String> = None;
        if !conn.is_null() {
            let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
            let req = WinHttpOpenRequest(
                conn,
                w!("GET"),
                PCWSTR(path_w.as_ptr()),
                None,
                None,
                std::ptr::null(),
                WINHTTP_FLAG_SECURE,
            );
            if !req.is_null() {
                if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok()
                    && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok()
                {
                    let mut bytes: Vec<u8> = Vec::new();
                    loop {
                        let mut avail = 0u32;
                        if !WinHttpQueryDataAvailable(req, &mut avail).is_ok() || avail == 0 {
                            break;
                        }
                        let mut buf = vec![0u8; avail as usize];
                        let mut read = 0u32;
                        if !WinHttpReadData(
                            req,
                            buf.as_mut_ptr() as *mut std::ffi::c_void,
                            avail,
                            &mut read,
                        )
                        .is_ok()
                            || read == 0
                        {
                            break;
                        }
                        buf.truncate(read as usize);
                        bytes.extend_from_slice(&buf);
                        if bytes.len() > 2_000_000 {
                            break;
                        }
                    }
                    if !bytes.is_empty() {
                        body = Some(String::from_utf8_lossy(&bytes).into_owned());
                    }
                }
                let _ = WinHttpCloseHandle(req);
            }
            let _ = WinHttpCloseHandle(conn);
        }
        let _ = WinHttpCloseHandle(session);
        body
    }
}

/* Ambil nilai string JSON untuk key tertentu (unescape dasar).
   Toleran spasi pretty JSON ("text": "..." gaya Gemini/Google):
   dulu pola persis "\"text\":\"" tidak pernah ketemu di respons
   Gemini sehingga selalu "returned no text" dan pesan error asli
   ikut gagal parse. Kemunculan yang nilainya bukan string
   dilewati, cari kemunculan berikutnya. */
fn json_string(json: &str, key: &str) -> Option<String> {
    json_string_from(json, key, 0).map(|(s, _)| s)
}

/* Sama json_string, mulai dari offset + kembalikan offset akhir
   nilai (untuk menggabungkan semua part teks Gemini). */
fn json_string_from(json: &str, key: &str, from0: usize)
    -> Option<(String, usize)> {
    let pat = format!("\"{key}\"");
    let mut from = from0;
    let start = loop {
        let pos = from + json[from..].find(&pat)?;
        let rest = json[pos + pat.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            let rest = rest.trim_start();
            if let Some(rest) = rest.strip_prefix('"') {
                break json.len() - rest.len();
            }
        }
        from = pos + pat.len();
    };
    let mut out = String::new();
    let mut chars = json[start..].chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => return Some((out, json.len() - chars.as_str().len())),
            '\\' => match chars.next()? {
                'n' => out.push('\n'),
                'r' => out.push('\r'),
                't' => out.push('\t'),
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                '/' => out.push('/'),
                'u' => {
                    let hex: String = chars.by_ref().take(4).collect();
                    let mut code = u32::from_str_radix(&hex, 16).unwrap_or(0xFFFD);
                    if (0xD800..0xDC00).contains(&code) {
                        // surrogate pair
                        let mut it = chars.by_ref();
                        if it.next() == Some('\\') && it.next() == Some('u') {
                            let hex2: String = it.take(4).collect();
                            let lo = u32::from_str_radix(&hex2, 16).unwrap_or(0);
                            code = 0x10000 + ((code - 0xD800) << 10) + lo.saturating_sub(0xDC00);
                        }
                    }
                    out.push(char::from_u32(code).unwrap_or('\u{FFFD}'));
                }
                other => out.push(other),
            },
            _ => out.push(c),
        }
    }
    None
}

fn parse_lrc(text: &str) -> Vec<(f64, String)> {
    let mut lines = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if !line.starts_with('[') {
            continue;
        }
        if let Some(close) = line.find(']') {
            let stamp = &line[1..close];
            if let Some((mm, ss)) = stamp.split_once(':') {
                if let (Ok(m), Ok(sec)) = (mm.parse::<f64>(), ss.parse::<f64>()) {
                    lines.push((m * 60.0 + sec, line[close + 1..].trim().to_string()));
                }
            }
        }
    }
    lines.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
    lines
}

fn fetch_lyrics(
    tx: std::sync::mpsc::Sender<(String, &'static str, Vec<(f64, String)>)>,
    key: String,
    title: String,
    artist: String,
    album: String,
    duration: f64,
) {
    std::thread::spawn(move || {
        let mut q = format!(
            "/api/get?track_name={}&artist_name={}&album_name={}",
            url_encode(&title),
            url_encode(&artist),
            url_encode(&album)
        );
        if duration > 0.0 {
            q += &format!("&duration={}", duration.round() as i64);
        }
        let mut json = https_get("lrclib.net", &q);
        let has = |j: &Option<String>| {
            j.as_deref()
                .map(|t| t.contains("\"syncedLyrics\":\"") || t.contains("\"plainLyrics\":\""))
                .unwrap_or(false)
        };
        if !has(&json) {
            let s = format!(
                "/api/search?track_name={}&artist_name={}",
                url_encode(&title),
                url_encode(&artist)
            );
            json = https_get("lrclib.net", &s);
        }
        let (state, lines) = match json.as_deref() {
            Some(j) => {
                if let Some(synced) = json_string(j, "syncedLyrics") {
                    let lines = parse_lrc(&synced);
                    if lines.is_empty() {
                        ("none", Vec::new())
                    } else {
                        ("synced", lines)
                    }
                } else if let Some(plain) = json_string(j, "plainLyrics") {
                    let lines: Vec<(f64, String)> = plain
                        .lines()
                        .map(|t| t.trim().to_string())
                        .filter(|t| !t.is_empty())
                        .map(|t| (0.0, t))
                        .collect();
                    if lines.is_empty() {
                        ("none", Vec::new())
                    } else {
                        ("plain", lines)
                    }
                } else {
                    ("none", Vec::new())
                }
            }
            None => ("none", Vec::new()),
        };
        let _ = tx.send((key, state, lines));
    });
}

#[derive(Clone, Default)]
struct Notif {
    id: u32,
    app: String,
    title: String,
    body: String,
    created: i64, // unix seconds (CreationTime), 0 = tidak diketahui
    icon: Option<Arc<Art>>, // ikon app asli (GetLogo), cache per app
}
impl Notif {
    fn key(&self) -> String {
        format!("{}|{}|{}|{}", self.created, self.app, self.title, self.body)
    }
}
/* Snapshot clear untuk Undo 8 detik (hover toast = pause). */
struct UndoClear {
    removed: Vec<Notif>,
    label: String,
    until: u64,
    paused_remaining: Option<u64>,
}

/* Notifikasi Windows (UserNotificationListener), poll thread sendiri.
   Butuh izin akses notifikasi; bila ditolak, daftar kosong. */
#[derive(Clone, PartialEq)]
struct DeviceInfo { id: String, name: String, kind: &'static str }

/* Daftar device untuk toast connect/disconnect, sama WebView:
   endpoint audio aktif + Bluetooth terhubung + drive USB
   removable. Headset BT muncul dua kali (audio+BT): nama sama
   cukup satu, utamakan ikon Bluetooth. */
fn list_audio_usb() -> Vec<DeviceInfo> {
    let mut out: Vec<DeviceInfo> = Vec::new();
    // Audio endpoints aktif
    unsafe {
        use windows::core::GUID;
        use windows::Win32::Media::Audio::{eAll, DEVICE_STATE_ACTIVE};
        use windows::Win32::System::Com::{CoTaskMemFree, STGM_READ};
        // PROPERTYKEY: windows 0.61 di Win32::Foundation (glob di atas).
        let key = PROPERTYKEY { fmtid: GUID::from_u128(0xa45c254e_df1c_4efd_8020_67d146a850e0), pid: 14 };
        if let Ok(enumerator) = CoCreateInstance::<_, IMMDeviceEnumerator>(&MMDeviceEnumerator, None, CLSCTX_ALL) {
            if let Ok(collection) = enumerator.EnumAudioEndpoints(eAll, DEVICE_STATE_ACTIVE) {
                for i in 0..collection.GetCount().unwrap_or(0) {
                    let Ok(device) = collection.Item(i) else { continue };
                    let Ok(idp) = device.GetId() else { continue };
                    let id = idp.to_string().unwrap_or_default();
                    CoTaskMemFree(Some(idp.0 as *const _));
                    let mut name = String::new();
                    if let Ok(store) = device.OpenPropertyStore(STGM_READ) {
                        if let Ok(mut pv) = store.GetValue(&key) {
                            if let Ok(pw) = windows::Win32::System::Com::StructuredStorage::PropVariantToStringAlloc(&pv) {
                                name = pw.to_string().unwrap_or_default();
                                CoTaskMemFree(Some(pw.0 as *const _));
                            }
                            let _ = windows::Win32::System::Com::StructuredStorage::PropVariantClear(&mut pv);
                        }
                    }
                    if !name.is_empty() {
                        out.push(DeviceInfo { id: format!("audio:{id}"), name, kind: "audio" });
                    }
                }
            }
        }
    }
    // Drive USB removable
    unsafe {
        use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
        let mask = GetLogicalDrives();
        for i in 0..26u32 {
            if mask & (1 << i) == 0 { continue; }
            let letter = (b'A' + i as u8) as char;
            let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
            if GetDriveTypeW(PCWSTR(root.as_ptr())) != 2 { continue; } // DRIVE_REMOVABLE
            let mut label = [0u16; 261];
            let ok = GetVolumeInformationW(PCWSTR(root.as_ptr()), Some(&mut label), None, None, None, None);
            let name = if ok.is_ok() {
                let end = label.iter().position(|&c| c == 0).unwrap_or(label.len());
                String::from_utf16_lossy(&label[..end])
            } else { String::new() };
            let name = if name.trim().is_empty() { format!("USB Drive ({letter}:)") } else { name };
            out.push(DeviceInfo { id: format!("usb:{letter}"), name, kind: "usb" });
        }
    }
    out
}

/* Bluetooth terhubung (classic + LE). FindAllAsync bisa
   lambat/menggantung di sebagian PC; dipanggil dari thread
   terpisah dengan timeout di spawn_device_poll supaya daftar
   audio/USB tidak ikut tertahan (toast device tidak muncul
   sama sekali bila enumerasi BT macet). */
fn list_bluetooth() -> Vec<DeviceInfo> {
    let mut out: Vec<DeviceInfo> = Vec::new();
    use windows::Devices::Bluetooth::{BluetoothConnectionStatus, BluetoothDevice, BluetoothLEDevice};
    use windows::Devices::Enumeration::DeviceInformation;
    for selector in [
        BluetoothDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected),
        BluetoothLEDevice::GetDeviceSelectorFromConnectionStatus(BluetoothConnectionStatus::Connected),
    ].into_iter().flatten() {
        let Ok(op) = DeviceInformation::FindAllAsyncAqsFilter(&selector) else { continue };
        let Ok(list) = op.get() else { continue };
        for info in list {
            let name = info.Name().map(|v| v.to_string()).unwrap_or_default();
            let id = info.Id().map(|v| v.to_string()).unwrap_or_default();
            if !name.is_empty() && !id.is_empty() {
                out.push(DeviceInfo { id: format!("bt:{id}"), name, kind: "bluetooth" });
            }
        }
    }
    out
}

/* Gabung audio/USB + Bluetooth, dedup nama (headset BT muncul
   sebagai endpoint audio + device BT: cukup satu, ikon BT). */
fn merge_devices(mut out: Vec<DeviceInfo>, bt: Vec<DeviceInfo>) -> Vec<DeviceInfo> {
    out.extend(bt);
    out.sort_by_key(|d| if d.kind == "bluetooth" { 0 } else { 1 });
    let mut seen: Vec<String> = Vec::new();
    out.retain(|d| {
        let key = d.name.trim().to_lowercase();
        if key.is_empty() || seen.contains(&key) { false }
        else { seen.push(key); true }
    });
    out
}

/* Poll device 1 detik (BT 4 detik) di thread sendiri (FindAll BT bisa lambat),
   hanya jalan bila toggle deviceToast on (AtomicBool dari tick). */
fn spawn_device_poll(on: std::sync::Arc<std::sync::atomic::AtomicBool>) -> Receiver<Vec<DeviceInfo>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mut last_bt: Vec<DeviceInfo> = Vec::new();
        let mut poll_n: u64 = 0;
        loop {
            if on.load(std::sync::atomic::Ordering::Relaxed) {
                poll_n += 1;
                // BT di thread sendiri, timeout 2,5 dtk: bila
                // enumerasi BT macet, pakai daftar BT terakhir
                // dan audio/USB tetap terkirim tiap 4 dtk.
                // BT enumerasi berat: refresh tiap 4 poll
                // (4 dtk, sama WebView), audio/USB tiap 1 dtk
                // supaya toast headset tidak telat 8 dtk.
                if poll_n % 4 == 1 {
                    let (btx, brx) = channel();
                    std::thread::spawn(move || unsafe {
                        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                        let _ = btx.send(list_bluetooth());
                    });
                    if let Ok(bt) = brx.recv_timeout(
                        std::time::Duration::from_millis(2500)) {
                        last_bt = bt;
                    }
                }
                let list = merge_devices(list_audio_usb(), last_bt.clone());
                if tx.send(list).is_err() { return; }
            }
            std::thread::sleep(std::time::Duration::from_secs(1));
        }
    });
    rx
}

fn spawn_notif_poll() -> Receiver<Vec<Notif>> {
    let (tx, rx) = channel();
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        use windows::UI::Notifications::KnownNotificationBindings;
        use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
        use windows::UI::Notifications::NotificationKinds;
        let listener = match UserNotificationListener::Current() { Ok(l) => l, Err(_) => return };
        // Ikon app asli di-cache per nama app (decode sekali).
        let mut icon_cache: std::collections::HashMap<String, Option<Arc<Art>>> =
            std::collections::HashMap::new();
        let mut poll_n: u64 = 0;
        loop {
            poll_n += 1;
            // Izin akses notifikasi: bila belum Allowed (mis.
            // prompt pertama terlewat/ditolak), minta lagi tiap
            // ~30 dtk. Tanpa ini GetNotificationsAsync selalu
            // kosong dan tidak ada notif yang masuk sama sekali.
            if listener.GetAccessStatus().ok()
                != Some(UserNotificationListenerAccessStatus::Allowed)
                && (poll_n == 1 || poll_n % 10 == 0) {
                let _ = listener.RequestAccessAsync().and_then(|op| op.get());
            }
            let mut out = Vec::new();
            if let Ok(list) = listener.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.get()) {
                if let Ok(items) = list.First() {
                    // IVectorView iterable via IntoIterator in windows crate
                    let _ = items;
                }
                for n in list {
                    let display = n.AppInfo().and_then(|a| a.DisplayInfo()).ok();
                    let app = display.as_ref().and_then(|d| d.DisplayName().ok())
                        .map(|v| v.to_string()).unwrap_or_default();
                    if !app.is_empty() && !icon_cache.contains_key(&app) {
                        let icon = display.as_ref().and_then(|d| {
                            use windows::Foundation::Size;
                            use windows::Storage::Streams::DataReader;
                            let logo = d.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok()?;
                            let stream = logo.OpenReadAsync().ok()?.get().ok()?;
                            let size = stream.Size().ok()?;
                            if size == 0 || size > 4_000_000 { return None; }
                            let reader = DataReader::CreateDataReader(
                                &stream.GetInputStreamAt(0).ok()?).ok()?;
                            reader.LoadAsync(size as u32).ok()?.get().ok()?;
                            let mut bytes = vec![0u8; size as usize];
                            reader.ReadBytes(&mut bytes).ok()?;
                            decode_art(&bytes)
                        });
                        if icon_cache.len() >= 24 { icon_cache.clear(); }
                        icon_cache.insert(app.clone(), icon);
                    }
                    let icon = icon_cache.get(&app).cloned().flatten();
                    let mut texts = Vec::new();
                    if let Ok(visual) = n.Notification().and_then(|x| x.Visual()) {
                        if let Ok(binding) = visual.GetBinding(&KnownNotificationBindings::ToastGeneric().unwrap_or_default()) {
                            if let Ok(els) = binding.GetTextElements() {
                                for el in els {
                                    if let Ok(t) = el.Text() { texts.push(t.to_string()); }
                                }
                            }
                        }
                        // Fallback: sebagian app (termasuk WhatsApp
                        // versi tertentu) memakai binding lain;
                        // ambil teks dari binding mana pun yang ada.
                        if texts.iter().all(|t| t.trim().is_empty()) {
                            texts.clear();
                            if let Ok(bindings) = visual.Bindings() {
                                for binding in bindings {
                                    if let Ok(els) = binding.GetTextElements() {
                                        for el in els {
                                            if let Ok(t) = el.Text() {
                                                let t = t.to_string();
                                                if !t.trim().is_empty() { texts.push(t); }
                                            }
                                        }
                                    }
                                    if !texts.is_empty() { break; }
                                }
                            }
                        }
                    }
                    let created = n.CreationTime()
                        .map(|t| t.UniversalTime / 10_000_000 - 11_644_473_600)
                        .unwrap_or(0);
                    out.push(Notif {
                        id: n.Id().unwrap_or(0),
                        app,
                        title: texts.first().cloned().unwrap_or_default(),
                        body: texts.get(1).cloned().unwrap_or_default(),
                        created,
                        icon,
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
fn today_days() -> i64 {
    let lt = unsafe { GetLocalTime() };
    days_from_civil(lt.wYear as i64, lt.wMonth as i64, lt.wDay as i64)
}
fn load_state() -> (u32, Vec<(bool, String, i64)>) {
    let mut water = 0u32;
    let mut todos = Vec::new();
    if let Ok(text) = std::fs::read_to_string(state_path()) {
        for line in text.lines() {
            if let Some(v) = line.strip_prefix("water_ml=") {
                water = v.trim().parse().unwrap_or(0);
            } else if let Some(v) = line.strip_prefix("todo2=") {
                // Format baru: done|hari-epoch|task (task di-escape,
                // boleh mengandung | dan tab).
                let mut it = v.splitn(3, '|');
                let done = it.next().unwrap_or("0") == "1";
                let date = it.next().and_then(|d| d.parse::<i64>().ok())
                    .unwrap_or_else(today_days);
                let task = unesc_field(it.next().unwrap_or(""));
                if !task.trim().is_empty() {
                    todos.push((done, task, date));
                }
            } else if let Some(v) = line.strip_prefix("todo=") {
                // Format lama todo=done|task: migrasi ke hari ini.
                let (done, task) = v.split_once('|').unwrap_or(("0", v));
                if !task.trim().is_empty() {
                    todos.push((done == "1", task.to_string(), today_days()));
                }
            }
        }
    }
    (water, todos)
}
fn save_state(water_ml: u32, todos: &[(bool, String, i64)]) {
    let path = state_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut out = format!("water_ml={water_ml}\n");
    for (done, task, date) in todos {
        out += &format!("todo2={}|{}|{}\n", if *done { 1 } else { 0 }, date,
                        esc_field(task));
    }
    let _ = std::fs::write(path, out);
}

/* ---- riwayat notifikasi lokal: %APPDATA%\NotchNative\notifications.txt ----
   Tab-separated, field di-escape (\\, \t, \n). Ikon tidak disimpan;
   diambil lagi dari app saat notif berikutnya muncul, selain itu
   fallback inisial berwarna. Maks 200, terbaru dulu. */
fn history_path() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&base).join("NotchNative").join("notifications.txt")
}
fn esc_field(v: &str) -> String {
    v.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', " ")
}
fn unesc_field(v: &str) -> String {
    let mut out = String::new();
    let mut chars = v.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some(other) => out.push(other),
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}
fn load_history() -> Vec<Notif> {
    let mut out = Vec::new();
    if let Ok(text) = std::fs::read_to_string(history_path()) {
        for line in text.lines() {
            let f: Vec<&str> = line.split('\t').collect();
            if f.len() >= 4 {
                out.push(Notif {
                    id: 0,
                    created: f[0].trim().parse().unwrap_or(0),
                    app: unesc_field(f[1]),
                    title: unesc_field(f[2]),
                    body: unesc_field(f[3]),
                    icon: None,
                });
            }
        }
    }
    out.truncate(200);
    out
}
fn save_history(history: &[Notif]) {
    let path = history_path();
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut out = String::new();
    for n in history.iter().take(200) {
        out += &format!("{}\t{}\t{}\t{}\n", n.created,
                        esc_field(&n.app), esc_field(&n.title), esc_field(&n.body));
    }
    let _ = std::fs::write(path, out);
}
/* Waktu notif: jam bila hari ini (lokal), selain itu tanggal. */
fn fmt_notif_time(created: i64) -> String {
    if created <= 0 {
        return String::new();
    }
    // Offset lokal dari selisih jam lokal naif vs unix sekarang.
    let now_unix = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64).unwrap_or(0);
    let lt = unsafe { GetLocalTime() };
    let days = days_from_civil(lt.wYear as i64, lt.wMonth as i64, lt.wDay as i64);
    let local_naive = days * 86400 + lt.wHour as i64 * 3600
        + lt.wMinute as i64 * 60 + lt.wSecond as i64;
    let offset = local_naive - now_unix;
    let local = created + offset;
    let (y, m, d) = civil_from_days(local.div_euclid(86400));
    let secs = local.rem_euclid(86400);
    if (y, m, d) == (lt.wYear as i64, lt.wMonth as i64, lt.wDay as i64) {
        format!("{:02}:{:02}", secs / 3600, (secs % 3600) / 60)
    } else {
        const MON: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun",
                                 "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
        format!("{} {}", d, MON[((m.max(1) - 1) as usize).min(11)])
    }
}
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146097 + doe - 719468
}
fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719468;
    let era = z.div_euclid(146097);
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (if m <= 2 { y + 1 } else { y }, m, d)
}

impl State {
    /* Gradasi album persis applyAlbumGradient WebView (mockup
       ACC Aru 2026-12-27): radial-gradient(112% 190% at 50%
       134%, rgba(warna*.62,.19) 0%, .085 38%, .025 62%,
       transparan 82%), dominan hitam, aksen tipis dari bawah.
       Crossfade .85s antar lagu (dua grad-layer), expanded
       tidak masuk key supaya hover tidak berkedip. */
    fn grad_target(&self) -> Option<(f32, f32, f32)> {
        // Aru 2026-12-27: gradasi hanya di halaman Music saat
        // lagu playing. Pill/idle/halaman lain/pause/stop: tidak
        // ada gradasi (crossfade keluar lewat grad_update).
        if !self.expanded || self.page != 0
            || !self.media.available || !self.media.playing {
            return None;
        }
        // Fallback warna accent kalau album art tidak ada,
        // supaya gradasi tetap kelihatan.
        let c = self.media.art.as_ref().and_then(|a| a.color)
            .map(|(r, g, b)| (r as f32, g as f32, b as f32));
        c.or_else(|| Some(match self.full.value("accent").as_str() {
            "gold" => (255.0, 194.0, 51.0),
            "blue" => (10.0, 132.0, 255.0),
            "green" => (48.0, 209.0, 88.0),
            "purple" => (191.0, 90.0, 242.0),
            _ => (251.0, 79.0, 107.0),
        }))
    }
    fn grad_update(&mut self, now: u64) {
        let target = self.grad_target();
        let key = match target {
            Some((r, g, b)) => format!("{}|{}|{}|{r:.0},{g:.0},{b:.0}",
                self.media.title, self.media.artist, self.media.album),
            None => String::new(),
        };
        if key != self.grad_key {
            // Layer lama = warna tampil sekarang (hasil blend).
            self.grad_from = self.grad_blended(now);
            self.grad_to = target;
            self.grad_start = now;
            self.grad_key = key;
        }
    }
    fn grad_t(&self, now: u64) -> f32 {
        let t = ((now.saturating_sub(self.grad_start)) as f32 / 850.0).clamp(0.0, 1.0);
        // cubic-bezier(.4,0,.2,1) aproksimasi smoothstep.
        t * t * (3.0 - 2.0 * t)
    }
    fn grad_blended(&self, now: u64) -> Option<(f32, f32, f32)> {
        let t = self.grad_t(now);
        match (self.grad_from, self.grad_to) {
            (Some(f), Some(to)) => Some((
                f.0 + (to.0 - f.0) * t,
                f.1 + (to.1 - f.1) * t,
                f.2 + (to.2 - f.2) * t)),
            (Some(f), None) => if t >= 1.0 { None } else { Some(f) },
            (None, to) => to,
        }
    }
    /* Progres expand 0..1 dari tinggi saat ini (sumber yang
       sama dengan morph radius lama): spring w/h sudah
       menghormati reducedMotion/animSpeed, jadi bahu dan
       radius bawah ikut smooth tanpa timer baru. */
    fn open_fraction(&self) -> f32 {
        let idle_h = self.idle_h();
        ((self.h - idle_h) / (self.open_size().1 - idle_h).max(1.0))
            .clamp(0.0, 1.0)
    }
    fn silhouette_at(&self, open: f32) -> Silhouette {
        let floating = self.full.value("notchStyle") == "floating";
        let sc = self.idle_scale();
        if floating {
            Silhouette { floating: true, shoulder: 0.0,
                bottom: 30.0 * sc + (40.0 - 30.0 * sc) * open }
        } else {
            Silhouette { floating: false,
                shoulder: 18.0 * sc + (24.0 - 18.0 * sc) * open,
                bottom: 30.0 * sc + (48.0 - 30.0 * sc) * open }
        }
    }
    fn current_silhouette(&self) -> Silhouette {
        self.silhouette_at(self.open_fraction()).fitted(self.w, self.h)
    }
    /* Siluet tujuan hover: idle/toast/HUD (open=0) atau panel
       expand/Notifications/all-open (open=1). */
    fn target_silhouette(&self, expanded: bool) -> Silhouette {
        self.silhouette_at(if expanded { 1.0 } else { 0.0 })
    }
    /* Path geometry Classic persis siluet: garis atas selebar
       badan+2 bahu, busur concave turun ke sisi badan, sisi
       lurus, busur convex sudut bawah. Satu path ini dipakai
       fill bg, gradasi album, border glass, dan clip layer
       konten, jadi tidak ada kebocoran rect/rounded-rect. */
    fn classic_geometry(&self, x: f32, w: f32, h: f32,
                        sil: Silhouette) -> Option<ID2D1PathGeometry> {
        let sil = sil.fitted(w, h);
        let (s, r) = (sil.shoulder, sil.bottom);
        unsafe {
            let geom = self.factory.CreatePathGeometry().ok()?;
            let sink = geom.Open().ok()?;
            let pt = |px: f32, py: f32| Vector2 { X: px, Y: py };
            let arc = |sink: &ID2D1GeometrySink, px: f32, py: f32,
                       radius: f32, sweep: D2D1_SWEEP_DIRECTION| {
                sink.AddArc(&D2D1_ARC_SEGMENT {
                    point: pt(px, py),
                    size: D2D_SIZE_F { width: radius, height: radius },
                    rotationAngle: 0.0,
                    sweepDirection: sweep,
                    arcSize: D2D1_ARC_SIZE_SMALL,
                });
            };
            sink.BeginFigure(pt(x - s, 0.0), D2D1_FIGURE_BEGIN_FILLED);
            sink.AddLine(pt(x + w + s, 0.0));
            // Bahu kanan concave (pusat x+w+s, s).
            arc(&sink, x + w, s, s, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE);
            sink.AddLine(pt(x + w, h - r));
            arc(&sink, x + w - r, h, r, D2D1_SWEEP_DIRECTION_CLOCKWISE);
            sink.AddLine(pt(x + r, h));
            arc(&sink, x, h - r, r, D2D1_SWEEP_DIRECTION_CLOCKWISE);
            sink.AddLine(pt(x, s));
            // Bahu kiri concave (pusat x-s, s), tutup ke awal.
            arc(&sink, x - s, 0.0, s, D2D1_SWEEP_DIRECTION_COUNTER_CLOCKWISE);
            sink.EndFigure(D2D1_FIGURE_END_CLOSED);
            sink.Close().ok()?;
            Some(geom)
        }
    }
    fn fill_silhouette<P>(&self, geom: Option<&ID2D1PathGeometry>,
                          x: f32, w: f32, h: f32, sil: Silhouette,
                          brush: P)
    where P: Param<ID2D1Brush> {
        unsafe {
            if sil.floating {
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(x, 6.0, w, h - 6.0),
                        radiusX: sil.bottom, radiusY: sil.bottom },
                    brush);
            } else if let Some(g) = geom {
                self.rt.FillGeometry(g, brush, None);
            } else {
                // Fallback hanya bila factory gagal: bentuk
                // Classic lama (atas rata), jangan sampai kosong.
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(x, -sil.bottom, w, h + sil.bottom),
                        radiusX: sil.bottom, radiusY: sil.bottom },
                    brush);
            }
        }
    }
    fn stroke_silhouette<P>(&self, geom: Option<&ID2D1PathGeometry>,
                            x: f32, w: f32, h: f32, sil: Silhouette,
                            brush: P)
    where P: Param<ID2D1Brush> {
        unsafe {
            if sil.floating {
                self.rt.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT {
                        rect: rect(x, 6.0, w, h - 6.0),
                        radiusX: sil.bottom, radiusY: sil.bottom },
                    brush, 1.0, None);
            } else if let Some(g) = geom {
                self.rt.DrawGeometry(g, brush, 1.0, None);
            }
        }
    }
    fn draw_gradient_layer(&self, geom: Option<&ID2D1PathGeometry>,
                           x: f32, w: f32, h: f32, sil: Silhouette,
                           rgb: (f32, f32, f32), opacity: f32) {
        if opacity <= 0.003 { return; }
        // v0.5.12: Aru bilang masih samar-samar. Warna album
        // dinormalisasi (channel maks diangkat ke >=210, saturasi
        // dinaikkan) supaya album gelap/muted tetap kelihatan,
        // alpha dipertebal jelas dari bawah, teks putih tetap
        // terbaca karena pusat gradasi di bawah panel.
        let mx = rgb.0.max(rgb.1).max(rgb.2).max(1.0);
        let lift = (200.0 / mx).clamp(1.0, 2.6);
        let avg = (rgb.0 + rgb.1 + rgb.2) / 3.0;
        let sat = |v: f32| ((avg + (v - avg) * 1.30) * lift).clamp(0.0, 255.0);
        let (r, g, b) = (sat(rgb.0) / 255.0, sat(rgb.1) / 255.0, sat(rgb.2) / 255.0);
        let stops = [
            D2D1_GRADIENT_STOP { position: 0.0, color: color(r, g, b, 0.52 * opacity) },
            D2D1_GRADIENT_STOP { position: 0.34, color: color(r, g, b, 0.32 * opacity) },
            D2D1_GRADIENT_STOP { position: 0.58, color: color(r, g, b, 0.13 * opacity) },
            D2D1_GRADIENT_STOP { position: 0.80, color: color(r, g, b, 0.0) },
        ];
        unsafe {
            let rt = self.rt.cast::<ID2D1RenderTarget>().unwrap();
            if let Ok(coll) = rt.CreateGradientStopCollection(
                &stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP) {
                let top_y = if sil.floating { 6.0 } else { 0.0 };
                let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                    center: Vector2 { X: x + w / 2.0, Y: top_y + (h - top_y) * 1.04 },
                    gradientOriginOffset: Vector2 { X: 0.0, Y: 0.0 },
                    radiusX: w * 1.05,
                    radiusY: h * 1.28,
                };
                if let Ok(brush) = rt.CreateRadialGradientBrush(&props, None, &coll) {
                    // Gradasi mengikuti path siluet yang sama
                    // dengan bg (bahu concave tidak bocor).
                    self.fill_silhouette(geom, x, w, h, sil, &brush);
                }
            }
        }
    }
    /* Teks lirik adaptif WebView: luminansi efektif bg blend
       (warna x .62 x .19/.21) > .30 -> teks gelap #161616,
       dim rgba(22,22,22,.55); selain itu putih / krem .42. */
    fn album_bright(&self) -> bool {
        let Some((r, g, b)) = self.grad_target() else { return false };
        let lin = |v: f32| {
            let v = (v * 0.62 * 0.19 / 0.21).min(255.0) / 255.0;
            if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b) > 0.30
    }
    fn lyric_fg(&self, a: f32) -> D2D1_COLOR_F {
        if self.album_bright() { color(0.086, 0.086, 0.086, a) }
        else { color(1.0, 1.0, 1.0, a) }
    }
    fn lyric_dim(&self, a: f32) -> D2D1_COLOR_F {
        if self.album_bright() { color(0.086, 0.086, 0.086, a * 0.55) }
        else { color(0.914, 0.894, 0.847, a * 0.42) }
    }
    fn brush(&self, c: D2D1_COLOR_F) -> ID2D1SolidColorBrush {
        unsafe { self.rt.cast::<ID2D1RenderTarget>().unwrap().CreateSolidColorBrush(&c, None).unwrap() }
    }
    fn text(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool, c: D2D1_COLOR_F, align: DWRITE_TEXT_ALIGNMENT) {
        let (x, y, w, size) = match press_transform(x + w / 2.0, y + size * 0.8, w, size * 1.6) {
            Some((sc, cx, cy)) => (press_map(x, cx, sc), press_map(y, cy, sc), w * sc, size * sc),
            None => (x, y, w, size),
        };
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
    /* Lebar teks asli menurut DirectWrite (font/ukuran sama
       dengan yang digambar), untuk pill yang melebar otomatis. */
    fn measure_text(&self, s: &str, size: f32, bold: bool) -> f32 {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            if let Ok(fmt) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"),
            ) {
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP);
                let wide: Vec<u16> = s.encode_utf16().collect();
                if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &fmt, 10000.0, size * 1.6) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut m).is_ok() && m.width > 0.0 {
                        return m.width;
                    }
                }
            }
        }
        s.chars().count() as f32 * size * 0.52
    }

    /* Ellipsis berdasarkan lebar piksel asli (bukan jumlah
       karakter): teks panjang dipotong + "…" tepat di dalam
       kotak, tidak pernah kepotong keras di tepi pill. */
    fn ellipsize(&self, s: &str, size: f32, bold: bool, max_w: f32) -> String {
        let flat: String = s.chars()
            .map(|c| if c == '\n' || c == '\r' || c == '\t' { ' ' } else { c })
            .collect();
        let flat = flat.trim();
        if max_w <= 8.0 || self.measure_text(flat, size, bold) <= max_w {
            return flat.to_string();
        }
        /* Binary search prefix terpanjang yang muat (body WA
           bisa ratusan karakter; pop satu-satu tiap frame
           toast = ratusan layout DirectWrite per frame). */
        let chars: Vec<char> = flat.chars().collect();
        let (mut lo, mut hi) = (0usize, chars.len());
        while lo < hi {
            let mid = (lo + hi + 1) / 2;
            let cand = chars[..mid].iter().collect::<String>()
                .trim_end().to_string() + "…";
            if self.measure_text(&cand, size, bold) <= max_w {
                lo = mid;
            } else { hi = mid - 1; }
        }
        if lo == 0 { return "…".to_string(); }
        chars[..lo].iter().collect::<String>().trim_end().to_string() + "…"
    }
    /* Label + snippet toast notif, dipakai SAMA oleh pengukur
       lebar pill dan penggambar supaya tidak beda hitungan. */
    fn notif_toast_texts(&self, n: &Notif, count: u32) -> (String, String) {
        let label = if count > 1 {
            format!("{} · {} new", n.app, count)
        } else { n.app.clone() };
        let snippet = if self.full.on("notifPreview") {
            match (n.title.trim(), n.body.trim()) {
                ("", "") => "New notification".to_string(),
                (t, "") => t.to_string(),
                ("", b) => b.to_string(),
                (t, b) => format!("{t} {b}"),
            }
        } else { "New notification".to_string() };
        (label, snippet)
    }

    /* Teks membungkus (judul/isi notif di grup terbuka, seperti
       preview white-space normal). Return tinggi terpakai. */
    fn text_wrap(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool,
                 c: D2D1_COLOR_F) -> f32 {
        let (x, y, w, size) = match press_transform(x + w / 2.0, y + size * 0.8, w, size * 1.6) {
            Some((sc, cx, cy)) => (press_map(x, cx, sc), press_map(y, cy, sc), w * sc, size * sc),
            None => (x, y, w, size),
        };
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            if let Ok(fmt) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"),
            ) {
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let wide: Vec<u16> = s.encode_utf16().collect();
                if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &fmt, w, 400.0) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let h = if layout.GetMetrics(&mut m).is_ok() { m.height } else { size * 1.35 };
                    self.rt.DrawTextLayout(
                        Vector2 { X: x, Y: y }, &layout, &self.brush(c),
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                    return h;
                }
            }
        }
        size * 1.35
    }
    /* Seperti text_wrap tapi rata tengah (status OCR). */
    fn text_wrap_c(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool,
                   c: D2D1_COLOR_F) -> f32 {
        let (x, y, w, size) = match press_transform(x + w / 2.0, y + size * 0.8, w, size * 1.6) {
            Some((sc, cx, cy)) => (press_map(x, cx, sc), press_map(y, cy, sc), w * sc, size * sc),
            None => (x, y, w, size),
        };
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            if let Ok(fmt) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"),
            ) {
                let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let wide: Vec<u16> = s.encode_utf16().collect();
                if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &fmt, w, 400.0) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    let h = if layout.GetMetrics(&mut m).is_ok() { m.height } else { size * 1.35 };
                    self.rt.DrawTextLayout(
                        Vector2 { X: x, Y: y }, &layout, &self.brush(c),
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    );
                    return h;
                }
            }
        }
        size * 1.35
    }
    fn wrap_height(&self, s: &str, w: f32, size: f32, bold: bool) -> f32 {
        if s.is_empty() { return 0.0; }
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            if let Ok(fmt) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"),
            ) {
                let _ = fmt.SetWordWrapping(DWRITE_WORD_WRAPPING_WRAP);
                let wide: Vec<u16> = s.encode_utf16().collect();
                if let Ok(layout) = self.dwrite.CreateTextLayout(&wide, &fmt, w, 400.0) {
                    let mut m = DWRITE_TEXT_METRICS::default();
                    if layout.GetMetrics(&mut m).is_ok() {
                        return m.height;
                    }
                }
            }
        }
        size * 1.35
    }
    /* Ukuran panel terbuka per halaman (Notifications 560x330 /
       expand 840x520, Music lirik 650, lain 494x252). */
    fn open_size(&self) -> (f32, f32) {
        if self.full.all_open {
            return (FULL_W, FULL_H);
        }
        if self.page == 15 {
            if self.notif_full { (NOTIF_FULL_W, NOTIF_FULL_H) } else { (NOTIF_W, NOTIF_H) }
        } else if self.page == 5 && !self.full.ai_chat {
            (720.0, 78.0)
        } else if self.page_full {
            (FULL_W, FULL_H)
        } else if self.page == 0 && self.lyrics_on {
            (LYRICS_W, OPEN_H)
        } else {
            match self.page {
                2 | 3 => (OPEN_W, 266.0),
                4 => (840.0, 338.0),
                5 => (FULL_W, FULL_H),
                6 => (OPEN_W, 306.0),
                7 => (620.0, 350.0),
                9 | 11 => (OPEN_W, 336.0),
                8 | 10 | 12 => (OPEN_W, 306.0),
                13 => (OPEN_W, 330.0),
                14 => (680.0, 330.0),
                _ => (OPEN_W, OPEN_H),
            }
        }
    }
    /* Expand aktif halaman ini (Notifications 840x520, lain 680x364). */
    fn is_full(&self) -> bool {
        if self.page == 15 { self.notif_full }
        else if self.page == 5 { self.full.ai_chat }
        else { self.page_full }
    }
    /* Konten halaman 680x364 digeser turun supaya di tengah area
       antara header dan dock, bukan nempel atas. */
    fn full_y(&self) -> f32 {
        if self.page_full && self.page != 15 { 64.0 } else { 0.0 }
    }
    /* Layout daftar Notifications sama preview: kartu per app,
       grup terbuka menampilkan item di dalam kartu yang sama.
       Return (tinggi konten, daftar (y, tinggi, app, terbuka)). */
    fn notif_card_h(&self, app: &str, items: &[Notif], card_w: f32) -> f32 {
        let mut h = 46.0;
        if self.notif_open.contains(app) {
            let text_w = (card_w - 54.0 - 72.0).max(80.0);
            for n in items {
                let title = if n.title.is_empty() { app } else { &n.title };
                let (ts, bs) = if self.notif_full { (14.5, 13.5) } else { (12.5, 12.0) };
                h += 14.0 + self.wrap_height(title, text_w, ts, true)
                    + if n.body.is_empty() { 0.0 }
                      else { 1.0 + self.wrap_height(&n.body, text_w, bs, false) };
            }
            h += 6.0;
        }
        h
    }
    fn notif_groups_full(&self) -> Vec<(String, Vec<Notif>)> {
        let mut groups: Vec<(String, Vec<Notif>)> = Vec::new();
        for n in &self.history {
            if let Some(g) = groups.iter_mut().find(|g| g.0 == n.app) {
                g.1.push(n.clone());
            } else {
                groups.push((n.app.clone(), vec![n.clone()]));
            }
        }
        groups
    }
    fn notif_max_scroll(&self) -> f32 {
        let (ow, oh) = self.open_size();
        let pad = if self.notif_full { 34.0 } else { 26.0 };
        let card_w = ow - pad * 2.0;
        let groups = self.notif_groups_full();
        let mut content = 0.0f32;
        for (i, (app, items)) in groups.iter().enumerate() {
            if i > 0 { content += 8.0; }
            content += self.notif_card_h(app, items, card_w);
        }
        let view_h = (oh - 72.0) - 88.0;
        (content - view_h).max(0.0)
    }
    /* Skala pill idle dari setting Notch size (auto/100=1,
       115/130/150). Diterapkan ke seluruh pill idle (lebar,
       tinggi, padding, maskot, ring, font, eq, pill lirik);
       panel terbuka tetap ukuran terkunci preview. */
    /* Teks kanan HUD pill idle persis preview: volume/
       brightness persen saja, Caps/language/Wi-Fi teks penuh
       (showHudText), bukan potongan sesudah spasi pertama. */
    fn hud_right(label: &str) -> String {
        if label.starts_with("Volume ") || label.starts_with("Brightness ") {
            label.split_once(' ').map(|(_, r)| r.to_string())
                .unwrap_or_else(|| label.to_string())
        } else { label.to_string() }
    }
    fn idle_scale(&self) -> f32 {
        match self.full.value("notchSize").as_str() {
            "115" => 1.15,
            "130" => 1.30,
            "150" => 1.50,
            _ => 1.0,
        }
    }
    /* Minimal notch (toggle "minimal") persis WebView
       body.minimal-notch: pill idle tinggi 40, padding 18,
       jam 18, maskot scale .82. Beda dari Display mode
       Minimalistic (cat only 64x55 / almost hidden 132x38).
       Dulu toggle minimal tidak dibaca sama sekali di native,
       jadi ON pun pill tetap full. */
    fn minimal_notch(&self) -> bool { self.full.on("minimal") }
    fn minimalistic(&self) -> bool {
        self.full.value("displayMode") == "minimalistic"
    }
    fn idle_h(&self) -> f32 {
        let base = if self.minimalistic()
            && self.full.value("minimalStyle") == "hidden"
            && self.toast.is_none() && self.charge_toast.is_none()
            && self.device_toast.is_none() && self.full.hud.is_none()
            && self.full.pill_toast.is_none()
            && !(self.lyrics_on && self.media.playing && self.full.on("lyricPill")) {
            38.0
        } else if self.minimal_notch() && self.toast.is_none()
            && self.charge_toast.is_none() && self.device_toast.is_none()
            && self.full.hud.is_none()
            && self.full.pill_toast.is_none() {
            40.0
        } else if self.full.pill_toast.as_ref()
            .map(|t| t.action.is_some()).unwrap_or(false) {
            60.0 // toast aksi: nyaris pill biasa (55), ACC Aru
        } else { IDLE_H };
        base * self.idle_scale()
    }
    /* Lebar pill idle fit-content preview: padding 26, gap 8,
       maskot 42, ring 22, persen 12.5, jam 24, eq 25 (hanya
       saat play + toggle equalizer), min 210. Toggle maskot/
       baterai (ringMode off) / eq dihormati. Pill lirik:
       thumb 30 + teks 16 + pad total 123, maks 643, min 210. */
    fn idle_width(&mut self) -> f32 {
        let sc = self.idle_scale();
        /* Toast notif: pill MELEBAR mengikuti label/snippet
           terukur (dulu jatuh ke lebar idle jam ~210, teks
           38 karakter kepotong di tepi pill). Teks dibatasi
           420, sisanya ellipsis saat digambar. */
        if let Some((n, count, _)) = self.toast.clone() {
            let (label, snippet) = self.notif_toast_texts(&n, count);
            let text_w = self.measure_text(&label, 13.0, true)
                .max(self.measure_text(&snippet, 12.5, false))
                .min(NOTIF_TOAST_TEXT_MAX_W);
            return (NOTIF_TOAST_OVERHEAD + text_w)
                .clamp(NOTIF_TOAST_MIN_W,
                       NOTIF_TOAST_OVERHEAD + NOTIF_TOAST_TEXT_MAX_W) * sc;
        }
        // Toast pill: aksi = lebar terukur teks+tombol maks
        // 520; polos (feedback/Shelf) pola toast notif lama.
        if let Some(t) = self.full.pill_toast.clone() {
            if t.action.is_some() {
                return self.action_toast_width(&t) * sc;
            }
            let text_w = self.measure_text(&t.title, 13.0, true)
                .max(self.measure_text(&t.body, 12.5, false))
                .min(NOTIF_TOAST_TEXT_MAX_W);
            return (NOTIF_TOAST_OVERHEAD + text_w)
                .clamp(NOTIF_TOAST_MIN_W,
                       NOTIF_TOAST_OVERHEAD + NOTIF_TOAST_TEXT_MAX_W) * sc;
        }
        // Toast charge preview: pad 26x2 + ring 36 + gap 10 +
        // baterai 34+cap 6 + gap 10 + "82%" 17 + gap 7 + label 14.
        if let Some((plugged, pct, _, _)) = self.charge_toast {
            let label = if plugged { "Charging" } else { "Battery power" };
            let w = 52.0 + 36.0 + 10.0 + 40.0 + 10.0
                + self.measure_text(&format!("{pct}%"), 17.0, true) + 7.0
                + self.measure_text(label, 14.0, false);
            return w.max(IDLE_W) * sc;
        }
        // HUD preview #mini-hud: pad 26x2 + ikon 24 + gap 10
        // + bar 130 + gap 10 + label kanan.
        if self.toast.is_none() && self.charge_toast.is_none()
            && self.device_toast.is_none() {
            if let Some((label, _, _)) = self.full.hud.clone() {
                let right = Self::hud_right(&label);
                let bar = if label.starts_with("Caps") { 0.0 }
                          else { 130.0 + 10.0 };
                let w = 52.0 + 24.0 + 10.0 + bar
                    + self.measure_text(&right, 14.0, true);
                return w.max(IDLE_W) * sc;
            }
        }
        // Toast device preview: pad 26x2 + ikon 36 + gap 10 +
        // nama 15 bold (maks 460) + gap 7 + label 14.
        if let Some((name, _, connected, _, _)) = self.device_toast.clone() {
            let label = if connected { "Connected" } else { "Disconnected" };
            let w = 52.0 + 36.0 + 10.0
                + self.measure_text(&name, 15.0, true).min(460.0) + 7.0
                + self.measure_text(label, 14.0, false);
            return w.max(IDLE_W) * sc;
        }
        if self.toast.is_some() || !self.lyrics_on || !self.media.playing
            || !self.full.on("lyricPill") {
            let mini = self.minimal_notch() && self.toast.is_none();
            let mut w = if mini { 36.0 } else { 52.0 }; // padding 18/26 x2
            let mut parts = 0;
            if self.full.on("mascot") {
                w += if mini { 42.0 * 0.82 } else { 42.0 }; parts += 1;
            }
            let (pct, _) = battery();
            if pct.is_some() && self.full.value("ringMode") != "off" {
                w += 22.0;
                if self.full.on("batteryPct") {
                    w += 8.0 + self.measure_text(
                        &format!("{}%", pct.unwrap()), 12.5, true);
                }
                parts += 1;
            }
            let lt = unsafe { GetLocalTime() };
            let clock = format!("{:02}:{:02}", lt.wHour, lt.wMinute);
            w += self.measure_text(&clock, if mini { 18.0 } else { 24.0 }, true);
            parts += 1;
            if self.media.playing && self.full.on("equalizer") {
                w += 25.0; parts += 1;
            }
            w += 8.0 * (parts - 1).max(0) as f32;
            return (w.max(if mini { 150.0 } else { IDLE_W })) * sc;
        }
        let Some((idx, active)) = self.lyric_active() else {
            return IDLE_W * sc;
        };
        let line = self.lyric_lines[idx[active]].1.trim().to_string();
        if line.is_empty() {
            return IDLE_W * sc;
        }
        if line != self.lyric_pill_line {
            let max_text = LYRIC_PILL_MAX_W - LYRIC_PILL_PAD;
            let mut text = line.clone();
            if self.measure_text(&text, 16.0, true) > max_text {
                let mut chars: Vec<char> = line.chars().collect();
                while chars.len() > 8 {
                    chars.pop();
                    text = chars.iter().collect::<String>().trim_end().to_string() + "…";
                    if self.measure_text(&text, 16.0, true) <= max_text {
                        break;
                    }
                }
            }
            self.lyric_pill_w = (self.measure_text(&text, 16.0, true) + LYRIC_PILL_PAD)
                .clamp(IDLE_W, LYRIC_PILL_MAX_W);
            if !self.expanded && !self.lyric_pill_text.is_empty() {
                self.lyric_pill_prev = std::mem::replace(&mut self.lyric_pill_text, text);
                self.lyric_pill_fade = 0.0;
            } else {
                self.lyric_pill_text = text;
                self.lyric_pill_prev.clear();
                self.lyric_pill_fade = 1.0;
            }
            self.lyric_pill_line = line;
        }
        self.lyric_pill_w * sc
    }
    /* Daftarkan kontrol tanpa latar rrect/circle (dock slot,
       ikon Music, copy/× Shelf, segmented non-aktif, dsb.) ke
       mekanisme animasi tekan terpusat. */
    pub fn pressable(&self, x: f32, y: f32, w: f32, h: f32, r: f32,
                     accent: (f32, f32, f32)) {
        press_register(PressRect { x, y, w, h, r, accent, explicit: true });
    }
    fn press_default_accent(&self) -> (f32, f32, f32) {
        if DRAW_SURFACE.with(|c| c.get()) == 1 {
            let c = self.accent_color(1.0);
            (c.r, c.g, c.b)
        } else {
            PAGE_COLORS[self.page.min(16)]
        }
    }
    pub fn anim_dur_ms(&self) -> u64 {
        if self.full.on("reducedMotion") { 140 }
        else { match self.full.value("animSpeed").as_str() {
            "slow" => 500, "fast" => 230, _ => 350,
        } }
    }
    /* Picu animasi tekan untuk klik yang SUDAH tertangani aksi
       aslinya (animasi tidak menunda/mengulang aksi). Kandidat
       eksplisit didahulukan, lalu latar tombol terkecil; tanpa
       kandidat dipakai rect fallback di titik klik. */
    pub fn trigger_press(&self, surface: u8, cx: f32, cy: f32,
                         page: usize, all_open: bool, settings_menu: usize) {
        let accent = self.press_default_accent();
        let chosen = PRESS_CANDIDATES.with(|c| {
            let lists = c.borrow();
            let mut best: Option<PressRect> = None;
            for e in &lists[surface as usize] {
                if cx < e.x - 3.0 || cx > e.x + e.w + 3.0
                    || cy < e.y - 3.0 || cy > e.y + e.h + 3.0 {
                    continue;
                }
                if !e.explicit && e.w * e.h < 600.0 { continue; }
                let better = match best {
                    None => true,
                    Some(b) => (e.explicit && !b.explicit)
                        || (e.explicit == b.explicit && e.w * e.h < b.w * b.h),
                };
                if better { best = Some(*e); }
            }
            best
        });
        let rect = chosen.unwrap_or(PressRect {
            x: cx - 23.0, y: cy - 19.0, w: 46.0, h: 38.0, r: 19.0,
            accent, explicit: false,
        });
        PRESS.with(|c| {
            *c.borrow_mut() = Some(PressAnim {
                rect, started: full::now_tick(), dur: self.anim_dur_ms(),
                surface, page, all_open, settings_menu,
                reduced: self.full.on("reducedMotion"),
            });
        });
        // Kandidat frame ini sudah dipakai; frame berikut daftar
        // dibangun ulang dari draw (rect sesudah aksi).
        PRESS_CANDIDATES.with(|c| {
            if let Ok(mut v) = c.try_borrow_mut() {
                v[surface as usize].clear();
            }
        });
    }
    /* Ring ripple aksen mengembang memudar di atas kontrol.
       Digambar langsung (bukan rrect_stroke) supaya tidak ikut
       terdaftar/tertransformasi mekanisme tekan sendiri. */
    pub fn draw_press_ring(&self, surface: u8) {
        let now = full::now_tick();
        let anim = PRESS.with(|c| *c.borrow());
        let Some(p) = anim else { return };
        if p.surface != surface { return; }
        let Some(t) = press_progress(&p, now) else { return };
        let e = 1.0 - (1.0 - t).powi(3);
        let grow = if p.reduced { 2.0 } else { 7.0 } * e;
        let alpha = (1.0 - t) * 0.85;
        let r = p.rect;
        unsafe {
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT {
                    rect: rect(r.x - grow, r.y - grow,
                               r.w + grow * 2.0, r.h + grow * 2.0),
                    radiusX: r.r + grow, radiusY: r.r + grow,
                },
                &self.brush(color(r.accent.0, r.accent.1, r.accent.2, alpha)),
                2.0, None,
            );
        }
    }
    fn rrect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: D2D1_COLOR_F) {
        press_register(PressRect { x, y, w, h, r,
            accent: self.press_default_accent(), explicit: false });
        let (x, y, w, h, r) = match press_transform(x + w / 2.0, y + h / 2.0, w, h) {
            Some((sc, cx, cy)) => (press_map(x, cx, sc), press_map(y, cy, sc),
                                   w * sc, h * sc, r * sc),
            None => (x, y, w, h, r),
        };
        unsafe {
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(x, y, w, h), radiusX: r, radiusY: r },
                &self.brush(c),
            );
        }
    }
    fn rrect_stroke(&self, x: f32, y: f32, w: f32, h: f32, r: f32, c: D2D1_COLOR_F, sw: f32) {
        let (x, y, w, h, r, sw) = match press_transform(x + w / 2.0, y + h / 2.0, w, h) {
            Some((sc, cx, cy)) => (press_map(x, cx, sc), press_map(y, cy, sc),
                                   w * sc, h * sc, r * sc, sw * sc),
            None => (x, y, w, h, r, sw),
        };
        unsafe {
            self.rt.DrawRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(x, y, w, h), radiusX: r, radiusY: r },
                &self.brush(c), sw, None,
            );
        }
    }
    fn circle(&self, cx: f32, cy: f32, r: f32, c: D2D1_COLOR_F, fill: bool) {
        press_register(PressRect { x: cx - r, y: cy - r, w: r * 2.0, h: r * 2.0,
            r, accent: self.press_default_accent(), explicit: false });
        let (cx, cy, r) = match press_transform(cx, cy, r * 2.0, r * 2.0) {
            Some((sc, pcx, pcy)) => (press_map(cx, pcx, sc), press_map(cy, pcy, sc), r * sc),
            None => (cx, cy, r),
        };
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
        let (x1, y1, x2, y2, width) =
            match press_transform((x1 + x2) / 2.0, (y1 + y2) / 2.0,
                                  (x2 - x1).abs(), (y2 - y1).abs()) {
                Some((sc, cx, cy)) => (press_map(x1, cx, sc), press_map(y1, cy, sc),
                                       press_map(x2, cx, sc), press_map(y2, cy, sc),
                                       width * sc),
                None => (x1, y1, x2, y2, width),
            };
        unsafe {
            self.rt.DrawLine(Vector2 { X: x1, Y: y1 }, Vector2 { X: x2, Y: y2 },
                             &self.brush(c), width, None);
        }
    }
    fn tri(&self, cx: f32, cy: f32, s: f32, dir: f32, c: D2D1_COLOR_F) {
        let (cx, cy, s) = match press_transform(cx, cy, s * 1.6, s * 2.0) {
            Some((sc, pcx, pcy)) => (press_map(cx, pcx, sc), press_map(cy, pcy, sc), s * sc),
            None => (cx, cy, s),
        };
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
    /* Logo kucing persis SVG mockup preview (viewBox 44x34):
       path kepala+telinga menyatu, fur #26262b, garis #fb4f6b,
       telinga dalam, mata putih, hidung, mulut, kumis, ekor
       melengkung. Dipakai di SEMUA tempat (idle, Ask AI, toast,
       Settings, minimal) supaya tidak ada versi outline beda. */
    pub fn accent_color(&self, a: f32) -> D2D1_COLOR_F {
        match self.full.value("accent").as_str() {
            "gold" => color(0.784, 0.635, 0.294, a),
            "blue" => color(0.20, 0.55, 1.00, a),
            "green" => color(0.19, 0.82, 0.35, a),
            "purple" => color(0.65, 0.35, 0.95, a),
            _ => color(0.984, 0.310, 0.420, a), // pink #fb4f6b
        }
    }
    fn cat_svg(&self, x: f32, y: f32, w: f32, a: f32) {
        let s = w / 44.0;
        let pt = |px: f32, py: f32| Vector2 { X: x + px * s, Y: y + py * s };
        let pink = self.accent_color(a);
        let fur = match self.full.value("catFur").as_str() {
            "white" => color(0.93, 0.93, 0.95, a),
            "orange" => color(0.95, 0.55, 0.20, a),
            "grey" => color(0.45, 0.45, 0.50, a),
            _ => color(0.149, 0.149, 0.169, a), // #26262b
        };
        unsafe {
            // Ekor: M34 27 c5-1 7-5 6-10 (cubic, stroke 3)
            if let Ok(geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(34.0, 27.0), D2D1_FIGURE_BEGIN_HOLLOW);
                    sink.AddBezier(&D2D1_BEZIER_SEGMENT {
                        point1: pt(39.0, 26.0), point2: pt(41.0, 22.0),
                        point3: pt(40.0, 17.0),
                    });
                    sink.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = sink.Close();
                    self.rt.DrawGeometry(&geo, &self.brush(pink), 3.0 * s, None);
                }
            }
            // Kepala: M10 13 8 4l7 4.2a13 13 0 0 1 8 0L30 4l-2 9
            //         a12.5 12.5 0 1 1-18 0z
            if let Ok(geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(10.0, 13.0), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(8.0, 4.0));
                    sink.AddLine(pt(15.0, 8.2));
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(23.0, 8.2),
                        size: D2D_SIZE_F { width: 13.0 * s, height: 13.0 * s },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_SMALL,
                    });
                    sink.AddLine(pt(30.0, 4.0));
                    sink.AddLine(pt(28.0, 13.0));
                    // SVG a12.5 12.5 0 1 1: large-arc + sweep=1.
                    // Sweep SVG (y ke bawah) = CLOCKWISE di D2D;
                    // counter-clockwise membuat arc dagu melengkung
                    // ke atas menembus kepala -> kucing kepotong bawah.
                    sink.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(10.0, 13.0),
                        size: D2D_SIZE_F { width: 12.5 * s, height: 12.5 * s },
                        rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: D2D1_ARC_SIZE_LARGE,
                    });
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    self.rt.FillGeometry(&geo, &self.brush(fur), None);
                    self.rt.DrawGeometry(&geo, &self.brush(pink), 1.8 * s, None);
                }
            }
        }
        // Telinga dalam
        for (x1,y1,x2,y2,x3,y3) in [(11.5,10.0,10.6,6.4,14.0,8.4),
                                     (26.5,10.0,27.4,6.4,24.0,8.4)] {
            self.line(x + x1*s, y + y1*s, x + x2*s, y + y2*s, 1.4*s, pink);
            self.line(x + x2*s, y + y2*s, x + x3*s, y + y3*s, 1.4*s, pink);
        }
        // Mata putih mengikuti kursor (offset pupil preview:
        // maks 1.7 x 1.15 unit viewBox, di-lerp di step).
        let (pux, puy) = if self.full.on("reducedMotion") {
            (0.0, 0.0)
        } else {
            self.full.pupil
        };
        let eye = match self.full.value("catEyes").as_str() {
            "green" => color(0.19, 0.82, 0.35, a),
            "blue" => color(0.25, 0.55, 1.00, a),
            "amber" => color(1.00, 0.70, 0.10, a),
            _ => color(1.0, 1.0, 1.0, a),
        };
        for ex in [15.0, 23.0] {
            self.circle(x + (ex + pux)*s, y + (17.0 + puy)*s, 1.7*s,
                        eye, true);
        }
        // Aksesori kucing (Settings > Appearance).
        match self.full.value("catAccessory").as_str() {
            "bow" => {
                self.circle(x + 27.0*s, y + 6.0*s, 2.6*s, pink, true);
                self.circle(x + 31.5*s, y + 6.0*s, 2.6*s, pink, true);
                self.circle(x + 29.2*s, y + 6.0*s, 1.4*s,
                            color(1.0,1.0,1.0,a), true);
            }
            "hat" => {
                self.rrect(x + 12.0*s, y + 1.0*s, 14.0*s, 3.0*s, 1.5*s, pink);
                self.rrect(x + 15.0*s, y - 4.0*s, 8.0*s, 6.0*s, 1.5*s, pink);
            }
            "glasses" => {
                self.circle(x + 15.0*s, y + 17.0*s, 4.2*s, pink, false);
                self.circle(x + 23.0*s, y + 17.0*s, 4.2*s, pink, false);
                self.line(x + 19.2*s, y + 17.0*s, x + 18.8*s, y + 17.0*s,
                          1.2*s, pink);
            }
            _ => {}
        }
        // Hidung M18.2 20.4h1.6l-.8 1z
        unsafe {
            if let Ok(geo) = self.factory.CreatePathGeometry() {
                if let Ok(sink) = geo.Open() {
                    sink.BeginFigure(pt(18.2, 20.4), D2D1_FIGURE_BEGIN_FILLED);
                    sink.AddLine(pt(19.8, 20.4));
                    sink.AddLine(pt(19.0, 21.4));
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = sink.Close();
                    self.rt.FillGeometry(&geo, &self.brush(pink), None);
                }
            }
        }
        // Mulut + kumis
        let white = color(1.0, 1.0, 1.0, a);
        self.line(x+19.0*s, y+21.4*s, x+16.3*s, y+21.8*s, 1.2*s, white);
        self.line(x+19.0*s, y+21.4*s, x+21.7*s, y+21.8*s, 1.2*s, white);
        let whisk = color(1.0, 1.0, 1.0, 0.65 * a);
        for (x1,y1,x2,y2) in [(7.0,19.5,12.0,20.0),(7.6,23.0,12.2,21.8),
                               (31.0,19.5,26.0,20.0),(30.4,23.0,25.8,21.8)] {
            self.line(x+x1*s, y+y1*s, x+x2*s, y+y2*s, 1.1*s, whisk);
        }
    }
    /* Kompatibilitas pemanggil lama (cx,cy,s): s=1 -> lebar 38
       (viewBox 44 diskala 38/44, sama .ai-eyes 38x30 preview). */
    fn cat(&self, cx: f32, cy: f32, s: f32, a: f32) {
        let cs = match self.full.value("catSize").as_str() {
            "80" => 0.8, "120" => 1.2, _ => 1.0,
        };
        let w = 38.0 * s * cs;
        self.cat_svg(cx - w / 2.0, cy - (w * 34.0 / 44.0) / 2.0, w, a);
    }
    fn cat_preview(&self, x: f32, cy: f32, a: f32, s: f32) {
        // Idle preview terukur (Playwright): pill 271x55, maskot
        // slot 42x34 di y=9, svg 44x34 overflow visible di y=9
        // (tengah maskot 26, pill tengah 27.5). Dulu y=18 ->
        // kucing 9px terlalu bawah, pill terasa tidak pas.
        let cs = match self.full.value("catSize").as_str() {
            "80" => 0.8, "120" => 1.2, _ => 1.0,
        };
        self.cat_svg(x + 22.0 * s * (1.0 - cs), cy - 18.5 * s * cs,
                     44.0 * s * cs, a);
    }
    /* Ring baterai idle persis preview: lingkaran hijau redup,
       arc terang sebanding persen, petir di tengah. */
    fn batt_ring(&self, cx: f32, cy: f32, pct: u8, charging: bool, a: f32, s: f32) {
        let r = 9.5 * s; // diameter luar 22 (ring preview)
        unsafe {
            let e = D2D1_ELLIPSE { point: Vector2 { X: cx, Y: cy }, radiusX: r, radiusY: r };
            self.rt.DrawEllipse(&e, &self.brush(color(0.19,0.82,0.35,0.25*a)), 3.2 * s, None);
        }
        let steps = ((pct as f32 / 100.0) * 40.0).ceil() as i32;
        for i in 0..steps {
            let t0 = -std::f32::consts::FRAC_PI_2 + (i as f32 / 40.0) * std::f32::consts::TAU;
            let t1 = -std::f32::consts::FRAC_PI_2 + ((i + 1) as f32 / 40.0) * std::f32::consts::TAU;
            self.line(cx + r * t0.cos(), cy + r * t0.sin(),
                      cx + r * t1.cos(), cy + r * t1.sin(), 3.2 * s,
                      color(0.19, 0.82, 0.35, a));
        }
        if charging {
            self.text("⚡", cx - 7.0 * s, cy - 7.0 * s, 14.0 * s, 11.0 * s, true,
                      color(0.19, 0.82, 0.35, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
    }
    fn eq(&self, x: f32, cy: f32, a: f32, s: f32) {
        // Preview: 4 bar lebar 4, gap 3 (total 25), tinggi maks 20,
        // align-items flex-end: dasar bar rata di cy+10, bukan
        // tengah (bar pendek dulu melayang seperti titik pause).
        // Tinggi bar dari eq_smooth: peak WASAPI asli yang
        // di-smoothing persis WebView (bukan sinus simulasi).
        for i in 0..4 {
            let h = (3.0 + self.eq_smooth[i].clamp(0.0, 1.0) * 17.0) * s;
            self.rrect(x + i as f32 * 7.0 * s, cy + 10.0 * s - h, 4.0 * s, h,
                       2.0 * s, color(1.0, 1.0, 1.0, 0.9 * a));
        }
    }
    /* Poll peak 125ms + smoothing persis WebView main.js:
       factors [0.55,1,0.72,0.88], target level*f*(0.85+0.3*
       sin(tick/3+i*1.7)), smooth=max(target, smooth*0.72),
       level=min(1, peak*1.6). Peak gagal -> fallback gerak
       WebView, dicoba lagi tiap 5 dtk (WebView berhenti total;
       retry supaya ganti device output tidak mematikan EQ). */
    fn eq_step(&mut self, now: u64) {
        if now.saturating_sub(self.eq_at) < 125 { return; }
        self.eq_at = now;
        self.eq_tick += 1;
        let tick = self.eq_tick as f32;
        let level = if !self.media.playing || !self.full.on("equalizer") {
            0.0
        } else if now >= self.eq_retry_at {
            match audio_peak() {
                Some(peak) => (peak * 1.6).min(1.0),
                None => {
                    self.eq_retry_at = now + 5000;
                    0.45 + 0.35 * (tick / 2.3).sin().abs()
                }
            }
        } else {
            0.45 + 0.35 * (tick / 2.3).sin().abs()
        };
        const FACTORS: [f32; 4] = [0.55, 1.0, 0.72, 0.88];
        for i in 0..4 {
            let target = (level * FACTORS[i]
                * (0.85 + 0.3 * (tick / 3.0 + i as f32 * 1.7).sin()))
                .clamp(0.0, 1.0);
            self.eq_smooth[i] = target.max(self.eq_smooth[i] * 0.72);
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
            0 => {
                self.circle(cx - 3.0, cy + 5.0, 3.4, c, true);
                self.line(cx + 0.4, cy + 5.0, cx + 0.4, cy - 7.0, 2.0, c);
                self.line(cx + 0.4, cy - 7.0, cx + 6.0, cy - 5.0, 2.4, c);
            }
            1 | 10 => {
                self.circle(cx, cy + 1.0, 7.0, c, false);
                self.line(cx, cy + 1.0, cx, cy - 3.5, 1.8, c);
                self.line(cx, cy + 1.0, cx + 3.5, cy + 2.5, 1.8, c);
                self.line(cx - 3.0, cy - 9.0, cx + 3.0, cy - 9.0, 2.0, c);
            }
            2 => {
                self.tri(cx, cy - 2.0, 5.0, 1.0, c);
                self.circle(cx, cy + 3.0, 5.0, c, true);
            }
            3 => {
                self.line(cx - 8.0, cy - 2.0, cx - 5.0, cy - 8.0, 2.0, c);
                self.line(cx + 8.0, cy - 2.0, cx + 5.0, cy - 8.0, 2.0, c);
                self.line(cx - 5.0, cy - 8.0, cx + 5.0, cy - 8.0, 2.0, c);
                self.line(cx - 8.0, cy - 2.0, cx - 8.0, cy + 7.0, 2.0, c);
                self.line(cx + 8.0, cy - 2.0, cx + 8.0, cy + 7.0, 2.0, c);
                self.line(cx - 8.0, cy + 7.0, cx + 8.0, cy + 7.0, 2.0, c);
                self.line(cx - 3.0, cy + 2.0, cx + 3.0, cy + 2.0, 2.0, c);
            }
            4 => {
                self.rrect(cx - 7.0, cy - 8.0, 14.0, 16.0, 3.0,
                           color(c.r, c.g, c.b, c.a * 0.25));
                self.line(cx - 4.0, cy + 0.5, cx - 1.0, cy + 3.5, 2.2, c);
                self.line(cx - 1.0, cy + 3.5, cx + 4.5, cy - 3.5, 2.2, c);
            }
            5 => {
                self.tri(cx, cy - 3.0, 4.0, 1.0, c);
                self.tri(cx, cy + 3.0, 4.0, -1.0, c);
                self.circle(cx, cy, 2.2, c, true);
                self.circle(cx + 7.0, cy + 6.0, 1.6, c, true);
            }
            6 => {
                for (ox, oy) in [(-7.0, -7.0), (1.0, -7.0), (-7.0, 1.0), (1.0, 1.0)] {
                    self.rrect(cx + ox, cy + oy, 6.0, 6.0, 2.0, c);
                }
            }
            7 => {
                self.circle(cx - 1.0, cy, 7.5, c, false);
                self.circle(cx + 3.0, cy - 2.0, 6.0, color(0.11, 0.11, 0.12, c.a), true);
            }
            8 => {
                self.rrect(cx - 6.0, cy - 7.0, 12.0, 15.0, 3.0,
                           color(c.r, c.g, c.b, c.a * 0.25));
                self.line(cx - 3.0, cy - 1.0, cx + 3.0, cy - 1.0, 1.8, c);
                self.line(cx - 3.0, cy + 3.0, cx + 1.0, cy + 3.0, 1.8, c);
            }
            9 => {
                for (sx, sy) in [(-1.0f32, -1.0f32), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                    self.line(cx + sx * 8.0, cy + sy * 4.0, cx + sx * 8.0, cy + sy * 8.0, 2.0, c);
                    self.line(cx + sx * 8.0, cy + sy * 8.0, cx + sx * 4.0, cy + sy * 8.0, 2.0, c);
                }
                self.line(cx - 8.0, cy, cx + 8.0, cy, 1.8, c);
            }
            11 | 14 => {
                self.rrect(cx - 8.0, cy - 6.0, 16.0, 14.0, 3.0,
                           color(c.r, c.g, c.b, c.a * 0.25));
                self.line(cx - 8.0, cy - 1.0, cx + 8.0, cy - 1.0, 1.8, c);
                self.line(cx - 4.0, cy - 9.0, cx - 4.0, cy - 5.0, 2.0, c);
                self.line(cx + 4.0, cy - 9.0, cx + 4.0, cy - 5.0, 2.0, c);
            }
            12 => {
                self.rrect(cx - 6.0, cy - 8.0, 12.0, 16.0, 3.0,
                           color(c.r, c.g, c.b, c.a * 0.25));
                self.line(cx - 3.0, cy - 2.0, cx + 3.0, cy - 2.0, 1.8, c);
                self.line(cx - 3.0, cy + 2.0, cx + 3.0, cy + 2.0, 1.8, c);
            }
            13 => {
                self.text("文A", cx - 10.0, cy - 9.0, 20.0, 13.0, true, c,
                          DWRITE_TEXT_ALIGNMENT_CENTER);
            }
            15 => {
                self.circle(cx, cy - 1.0, 6.0, c, false);
                self.line(cx - 6.0, cy + 4.0, cx + 6.0, cy + 4.0, 2.2, c);
                self.circle(cx, cy + 7.0, 1.8, c, true);
            }
            _ => {
                self.circle(cx, cy, 3.2, c, false);
                for i in 0..8 {
                    let ang = i as f32 * std::f32::consts::PI / 4.0;
                    self.line(cx + ang.cos() * 5.5, cy + ang.sin() * 5.5,
                              cx + ang.cos() * 8.5, cy + ang.sin() * 8.5, 2.4, c);
                }
            }
        }
    }

    /* Geometri kontrol Music dalam koordinat jendela (dipakai
       draw + hit-test supaya tidak pernah beda). */
    fn music_geom(&self) -> MusicGeom {
        let x = (WIN_W as f32 - self.w) / 2.0;
        /* Mode lirik: kolom musik 336px di kiri, lirik di kanan
           (panel melebar ke 650), sama seperti versi WebView2. */
        let col = if self.lyrics_on { 336.0f32.min(self.w) } else { self.w };
        /* Mode lirik kolom musik menyempit ke 336: kontrol dirapatkan
           (jarak 40, bukan 52) dan slider volume dipendekkan supaya
           track-nya tidak menimpa glyph next. Mode lirik: next di
           x+208 (glyph berakhir ±218), slider x+234..286, speaker
           di x+302 — semua berjarak, tidak ada yang bertabrakan. */
        let full = self.page_full;
        let (seek_y, ctrl_y) = if full { (196.0, 228.0) } else { (130.0, 156.0) };
        let (gap, vol) = if self.lyrics_on {
            (40.0, (x + 234.0, ctrl_y, 52.0))
        } else {
            (52.0, (x + col - 118.0, ctrl_y, 72.0))
        };
        MusicGeom {
            x,
            col,
            seek: (x + 92.0, seek_y, (col - 184.0).max(40.0)),
            prev: (x + col / 2.0 - gap, ctrl_y),
            play: (x + col / 2.0, ctrl_y),
            next: (x + col / 2.0 + gap, ctrl_y),
            vol,
            pin: (x + 24.0, 24.0),
            lyric_btn: (x + 52.0, ctrl_y),
            lyric_col: (x + 352.0, (self.w - 352.0 - 18.0).max(0.0)), // divider x336, list x352 preview
        }
    }

    /* Bitmap D2D dari album art, dibuat sekali per lagu. */
    fn art_bitmap(&mut self) -> Option<ID2D1Bitmap> {
        let art = self.media.art.clone()?;
        let key = Arc::as_ptr(&art) as usize;
        if let Some((k, bmp)) = &self.art_bmp {
            if *k == key {
                return Some(bmp.clone());
            }
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bmp = self.rt.cast::<ID2D1RenderTarget>().ok()?.CreateBitmap(
                D2D_SIZE_U { width: ART_SIZE, height: ART_SIZE },
                Some(art.px.as_ptr() as *const std::ffi::c_void),
                ART_SIZE * 4,
                &props,
            ).ok()?;
            self.art_bmp = Some((key, bmp.clone()));
            Some(bmp)
        }
    }

    fn bitmap_for(&mut self, art: &Arc<Art>) -> Option<ID2D1Bitmap> {
        let key = Arc::as_ptr(art) as usize;
        if let Some(bmp) = self.icon_bmps.get(&key) {
            return Some(bmp.clone());
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let bmp = self.rt.cast::<ID2D1RenderTarget>().ok()?.CreateBitmap(
                D2D_SIZE_U { width: ART_SIZE, height: ART_SIZE },
                Some(art.px.as_ptr() as *const std::ffi::c_void),
                ART_SIZE * 4,
                &props,
            ).ok()?;
            if self.icon_bmps.len() >= 32 { self.icon_bmps.clear(); }
            self.icon_bmps.insert(key, bmp.clone());
            Some(bmp)
        }
    }
    /* Ikon app asli; fallback lingkaran inisial berwarna. */
    fn draw_notif_icon(&mut self, n: &Notif, x: f32, y: f32, size: f32, a: f32) {
        if let Some(icon) = n.icon.clone() {
            if let Some(bmp) = self.bitmap_for(&icon) {
                unsafe {
                    self.rt.DrawBitmap(&bmp, Some(&rect(x, y, size, size)), a,
                                       D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                }
                return;
            }
        }
        self.circle(x + size / 2.0, y + size / 2.0, size / 2.0, page_color(4, a), true);
        let initial: String = n.app.chars().take(1).collect();
        self.text(&initial, x, y + size / 2.0 - 8.0, size, 14.0, true,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_CENTER);
    }
    /* Grup riwayat per app: (app, jumlah, notif terbaru), urut
       grup dengan notif terbaru paling atas. */
    fn notif_groups(&self) -> Vec<(String, usize, Notif)> {
        let mut groups: Vec<(String, usize, Notif)> = Vec::new();
        for n in &self.history {
            if let Some(g) = groups.iter_mut().find(|g| g.0 == n.app) {
                g.1 += 1;
            } else {
                groups.push((n.app.clone(), 1, n.clone()));
            }
        }
        groups
    }
    fn clear_notifs(&mut self, app: Option<&str>) {
        // Animasi hapus: ghost kartu vacuum berurutan ke tombol
        // Clear all / trash grup (lurus, tanpa muter, sama WebView).
        if self.expanded && self.page == 15 {
            let pad = if self.notif_full { 34.0 } else { 26.0 };
            let px = (WIN_W as f32 - self.w) / 2.0;
            let list_x = px + pad;
            let list_w = self.w - pad * 2.0;
            let now = crate::full::now_tick();
            let mut cy = 88.0 - self.notif_scroll;
            let mut idx = 0u64;
            for (gapp, items) in self.notif_groups_full() {
                let card_h = self.notif_card_h(&gapp, &items, list_w);
                if app.map(|a| a == gapp).unwrap_or(true)
                    && cy + card_h >= 84.0 && cy <= self.h - 68.0 {
                    let (tx, ty) = match app {
                        Some(_) => (list_x + list_w - 23.0, cy + 22.0),
                        None => (list_x + list_w - 40.0, 67.0),
                    };
                    self.full.ghosts.push((
                        gapp.clone(), list_x, cy, list_w, card_h,
                        tx, ty, now + idx * 60,
                    ));
                    idx += 1;
                }
                cy += card_h + 8.0;
            }
        }
        let (removed, kept): (Vec<Notif>, Vec<Notif>) = self.history.drain(..)
            .partition(|n| app.map(|a| n.app == a).unwrap_or(true));
        self.history = kept;
        if removed.is_empty() {
            return;
        }
        if let Some(a) = app {
            self.notif_open.remove(a);
        } else {
            self.notif_open.clear();
        }
        save_history(&self.history);
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        // Clear berurutan digabung satu snapshot, satu Undo.
        let mut all = self.undo.take().map(|u| u.removed).unwrap_or_default();
        all.extend(removed);
        let label = match app {
            Some(a) if all.iter().all(|n| n.app == a) =>
                format!("{} notifications cleared ({})", a, all.len()),
            _ => format!("All notifications cleared ({})", all.len()),
        };
        self.undo = Some(UndoClear {
            removed: all, label, until: now + 8000, paused_remaining: None,
        });
    }
    fn undo_clear(&mut self) {
        if let Some(u) = self.undo.take() {
            for n in u.removed {
                if !self.history.iter().any(|h| h.key() == n.key()) {
                    self.history.push(n);
                }
            }
            self.history.sort_by(|a, b| b.created.cmp(&a.created));
            self.history.truncate(200);
            save_history(&self.history);
        }
    }

    fn draw_art(&mut self, x: f32, y: f32, size: f32, a: f32) -> bool {
        if let Some(bmp) = self.art_bitmap() {
            unsafe {
                self.rt.DrawBitmap(&bmp, Some(&rect(x, y, size, size)), a,
                                   D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
            }
            true
        } else {
            false
        }
    }

    /* Indeks baris bermakna + baris aktif (logika sama WebView2:
       jeda instrumental kosong tidak jadi baris aktif). */
    fn lyric_active(&self) -> Option<(Vec<usize>, usize)> {
        let idx: Vec<usize> = self.lyric_lines.iter().enumerate()
            .filter(|(_, (_, t))| t.chars().any(|c| c.is_alphanumeric()))
            .map(|(i, _)| i).collect();
        if idx.is_empty() {
            return None;
        }
        if self.lyric_state != "synced" {
            return Some((idx, 0));
        }
        let pos = self.media_position();
        let mut active = 0usize;
        for (n, &i) in idx.iter().enumerate() {
            if self.lyric_lines[i].0 <= pos + self.full.value("lyricOffset").parse::<f64>().unwrap_or(0.3) {
                active = n;
            }
        }
        if let Some(&next) = idx.get(active + 1) {
            let cur_t = self.lyric_lines[idx[active]].0;
            let next_t = self.lyric_lines[next].0;
            if pos - cur_t > 6.0 && next_t - pos < pos - cur_t {
                active += 1;
            }
        }
        /* Hysteresis: baris aktif tidak mundur hanya karena posisi
           sumber berosilasi di sekitar batas baris (flip-flop dua
           baris + lebar pill ikut berosilasi). Mundur hanya bila
           posisi benar-benar jauh sebelum baris terakhir (seek
           mundur sungguhan). */
        if self.lyric_active_key == self.lyric_key
            && active < self.lyric_last_active
            && self.lyric_last_active < idx.len()
        {
            let last_t = self.lyric_lines[idx[self.lyric_last_active]].0;
            if pos > last_t - 4.0 {
                active = self.lyric_last_active;
            }
        }
        Some((idx, active))
    }

    /* Baris lirik panel: (indeks lyric_lines, y relatif, tinggi).
       Semua baris bermakna, wrap (tidak truncate), font 16.5,
       padding 7/11 preview. Satu sumber geometri draw+klik. */
    fn lyric_rows(&self) -> Vec<(usize, f32, f32)> {
        let (_, lw) = self.music_geom().lyric_col;
        let text_w = (lw - 22.0).max(40.0);
        let mut rows = Vec::new();
        let mut y = 0.0f32;
        for (i, (_, t)) in self.lyric_lines.iter().enumerate() {
            if !t.chars().any(|c| c.is_alphanumeric()) {
                continue;
            }
            let h = self.wrap_height(t.trim(), text_w, 16.5, true) + 14.0;
            rows.push((i, y, h));
            y += h;
        }
        rows
    }
    fn lyric_view(&self) -> (f32, f32, f32, f32) {
        // (list_x, list_w, top, bottom) divider 336, list x352.
        // Satu sumber geometri draw/clip/hover/klik/wheel/seek:
        // top di bawah header, bottom di atas dock.
        let (lx, lw) = self.music_geom().lyric_col;
        let (top, bottom) = lyric_viewport(self.h);
        (lx, lw, top, bottom)
    }
    fn draw_lyrics(&mut self, a: f32) {
        let (lx, lw, top, bottom) = self.lyric_view();
        if lw < 80.0 || bottom <= top {
            return;
        }
        let x = (WIN_W as f32 - self.w) / 2.0;
        self.line(x + 336.0, top, x + 336.0, bottom, 1.0,
                  color(1.0, 1.0, 1.0, a * 0.12));
        let status = if !self.media.available {
            Some("Lyrics will appear here")
        } else if self.lyric_state == "loading" || self.lyric_state.is_empty() {
            Some("Finding lyrics…")
        } else if self.lyric_state == "none" {
            Some("Lyrics not found")
        } else {
            None
        };
        if let Some(text) = status {
            self.text(text, lx, (top + bottom) / 2.0 - 11.0, lw, 16.0, true,
                      self.lyric_dim(a),
                      DWRITE_TEXT_ALIGNMENT_CENTER);
            return;
        }
        let rows = self.lyric_rows();
        if rows.is_empty() {
            return;
        }
        let total = rows.last().map(|r| r.1 + r.2).unwrap_or(0.0);
        let view_h = bottom - top;
        let max_scroll = (total - view_h).max(0.0);
        let synced = self.lyric_state == "synced";
        let active_row = if synced {
            self.lyric_active().and_then(|(idx, active)| {
                let line_idx = idx[active];
                rows.iter().position(|r| r.0 == line_idx)
            })
        } else {
            None // plain: tanpa highlight/seek salah
        };
        // Auto-scroll center baris aktif, kecuali hold manual 4 dtk.
        let now = unsafe {
            windows::Win32::System::SystemInformation::GetTickCount64()
        };
        if let Some(ar) = active_row {
            if now >= self.lyric_hold_until {
                let (_, ry, rh) = rows[ar];
                let target = (ry + rh / 2.0 - view_h / 2.0).clamp(0.0, max_scroll);
                self.lyric_scroll += (target - self.lyric_scroll) * 0.22;
                if (target - self.lyric_scroll).abs() < 0.5 {
                    self.lyric_scroll = target;
                }
            }
        }
        if !self.lyric_scroll.is_finite() {
            self.lyric_scroll = 0.0;
        }
        self.lyric_scroll = self.lyric_scroll.clamp(0.0, max_scroll);
        let scroll = self.lyric_scroll;
        let (mx, my) = self.full.mouse;
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(lx, top, lw, view_h), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        for (n, &(i, ry, rh)) in rows.iter().enumerate() {
            let y = top + ry - scroll;
            if y + rh < top || y > bottom {
                continue;
            }
            let is_active = Some(n) == active_row;
            let hover = mx >= lx && mx <= lx + lw
                && my >= top && my <= bottom
                && my >= y && my <= y + rh;
            if is_active {
                self.rrect(lx, y, lw, rh, 10.0, color(0.0, 0.0, 0.0, a * 0.55));
            } else if hover {
                self.rrect(lx, y, lw, rh, 10.0, color(1.0, 1.0, 1.0, a * 0.07));
            }
            let c = if is_active { self.lyric_fg(a) } else { self.lyric_dim(a) };
            self.text_wrap(self.lyric_lines[i].1.trim(), lx + 11.0, y + 7.0,
                           lw - 22.0, 16.5, true, c);
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
    }

    fn draw_music(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let g = self.music_geom();
        let m = self.media.clone();
        let w = g.col;
        let full = self.page_full;
        let (art_s, art_y) = if full { (104.0, 56.0) } else if self.lyrics_on { (74.0, 42.0) } else { (78.0, 40.0) };
        if !self.draw_art(x + 40.0 + slide, art_y, art_s, a) {
            self.rrect(x + 40.0 + slide, art_y, art_s, art_s, 18.0, color(0.16, 0.16, 0.18, a));
            self.text("♪", x + 40.0 + slide, art_y + art_s / 2.0 - 18.0, art_s, 36.0, false,
                      color(0.98, 0.31, 0.42, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        let tx = x + 40.0 + art_s + 16.0;
        let text_w = (w - (tx - x) - 32.0).max(40.0);
        let title_size = if full { 24.0 } else { 18.0 };
        let artist_size = if full { 15.0 } else { 14.0 };
        // Ellipsis menurut lebar piksel asli: di mode lirik kolom
        // musik menyempit, potongan per jumlah karakter bisa
        // berakhir keras di divider. Layout tidak digeser.
        let (title, artist) = if m.available {
            (self.ellipsize(&m.title, title_size, true, text_w),
             self.ellipsize(&m.artist, artist_size, false, text_w))
        } else {
            ("No music playing".into(),
             self.ellipsize("Play a song in Spotify, YouTube, or another app",
                            artist_size, false, text_w))
        };
        self.text(&title, tx + slide, if full { 76.0 } else { 52.0 }, text_w,
                  title_size, true,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.text(&artist, tx + slide, if full { 108.0 } else { 78.0 }, text_w,
                  artist_size, false,
                  color(0.62, 0.62, 0.66, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        // Seek + waktu.
        let pos = self.media_position();
        let frac = if m.duration > 0.0 { ((pos / m.duration) as f32).clamp(0.0, 1.0) } else { 0.0 };
        self.text(&fmt_time(pos), x + 40.0, g.seek.1 - 10.0, 48.0, 14.0, false,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        self.slider(g.seek.0, g.seek.1, g.seek.2, frac, a);
        let remaining = if m.duration > 0.0 {
            format!("-{}", fmt_time((m.duration - pos).max(0.0)))
        } else {
            "--:--".to_string()
        };
        self.text(&remaining,
                  x + w - 88.0, g.seek.1 - 10.0, 48.0, 14.0, false,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
        // Kontrol tengah + volume kanan (slider selalu tampil).
        for c in [g.prev, g.play, g.next, g.lyric_btn] {
            self.pressable(c.0 - 19.0, c.1 - 19.0, 38.0, 38.0, 19.0,
                           PAGE_COLORS[0]);
        }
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
        // Tombol toggle lirik (quote) kiri: aktif = aksen Music.
        let lc = if self.lyrics_on { page_color(0, a) } else { color(0.75, 0.75, 0.78, a) };
        if self.lyrics_on {
            self.circle(g.lyric_btn.0, g.lyric_btn.1, 17.0, color(0.98, 0.31, 0.42, a * 0.18), true);
        }
        self.circle(g.lyric_btn.0 - 4.0, g.lyric_btn.1 - 3.0, 3.4, lc, true);
        self.circle(g.lyric_btn.0 + 4.0, g.lyric_btn.1 - 3.0, 3.4, lc, true);
        self.line(g.lyric_btn.0 - 4.0, g.lyric_btn.1, g.lyric_btn.0 - 5.0, g.lyric_btn.1 + 6.0, 2.2, lc);
        self.line(g.lyric_btn.0 + 4.0, g.lyric_btn.1, g.lyric_btn.0 + 3.0, g.lyric_btn.1 + 6.0, 2.2, lc);
        if self.lyrics_on {
            self.draw_lyrics(a);
        }
    }

    fn media_position(&self) -> f64 {
        let mut pos = self.media.position;
        if self.media.playing {
            let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
            pos += now.saturating_sub(self.media_at) as f64 / 1000.0;
        }
        if self.media.duration > 0.0 {
            pos.min(self.media.duration)
        } else {
            pos
        }
    }

    /* Halaman Notifications sama preview: panel 560x330 (expand
       840x520), "History by app" + hitungan + Clear all, kartu per
       app bisa dibuka inline (banyak sekaligus), daftar scroll
       (wheel/drag) dengan fade bawah, trash per grup, Undo toast. */
    fn draw_notifications(&mut self, x: f32, w: f32, a: f32, slide: f32) {
        let full = self.notif_full;
        let pad = if full { 34.0 } else { 26.0 };
        let list_x = x + pad + slide;
        let list_w = w - pad * 2.0;
        let list_top = 88.0f32;
        let list_bottom = self.h - 72.0;
        // Kepala daftar.
        self.text("History by app", list_x + 2.0, 58.0, 180.0,
                  if full { 17.0 } else { 15.0 }, true,
                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
        let groups = self.notif_groups_full();
        if !self.history.is_empty() {
            let count = format!("{} · {} {}",
                self.history.len(), groups.len(),
                if groups.len() == 1 { "app" } else { "apps" });
            let clear_w = self.measure_text("Clear all", 11.5, true) + 22.0;
            let clear_x = list_x + list_w - clear_w;
            self.text(&count, clear_x - 170.0, 62.0, 160.0, 11.5, false,
                      color(0.56, 0.56, 0.58, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
            self.rrect(clear_x, 56.0, clear_w, 23.0, 11.5,
                       color(1.0, 1.0, 1.0, a * 0.08));
            self.text("Clear all", clear_x, 61.0, clear_w, 11.5, true,
                      color(0.91, 0.91, 0.93, a), DWRITE_TEXT_ALIGNMENT_CENTER);
        }
        if self.history.is_empty() {
            self.text_wrap(
                "No notifications yet. New Windows notifications will be grouped here by app.",
                list_x + 2.0, list_top + 8.0, list_w - 4.0, 13.0, false,
                color(0.56, 0.56, 0.58, a));
            return;
        }
        let max_scroll = self.notif_max_scroll();
        self.notif_scroll_target = self.notif_scroll_target.clamp(0.0, max_scroll);
        self.notif_scroll = self.notif_scroll.clamp(0.0, max_scroll.max(self.notif_scroll));
        let scroll = self.notif_scroll;
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(list_x - 2.0, list_top, list_w + 4.0, list_bottom - list_top),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let icon = if full { 40.0 } else { 34.0 };
        let mut cy = list_top - scroll;
        for (app, items) in &groups {
            let card_h = self.notif_card_h(app, items, list_w);
            if cy + card_h >= list_top - 4.0 && cy <= list_bottom + 4.0 {
                let open = self.notif_open.contains(app);
                self.rrect(list_x, cy, list_w, card_h, 16.0,
                           color(1.0, 1.0, 1.0, a * 0.055));
                let latest = items[0].clone();
                self.draw_notif_icon(&latest, list_x + 10.0, cy + 6.0, icon, a);
                let text_x = list_x + 10.0 + icon + 10.0;
                // Meta kanan: waktu, badge, chevron, trash.
                let trash_cx = list_x + list_w - 23.0;
                let chev_cx = trash_cx - 26.0;
                let mut meta_right = chev_cx - 12.0;
                if items.len() > 1 {
                    let bw = (self.measure_text(&items.len().to_string(), 11.0, true) + 14.0).max(20.0);
                    self.rrect(meta_right - bw, cy + 13.0, bw, 20.0, 10.0,
                               color(1.0, 1.0, 1.0, a * 0.14));
                    self.text(&items.len().to_string(), meta_right - bw, cy + 17.0, bw,
                              11.0, true, color(1.0, 1.0, 1.0, a),
                              DWRITE_TEXT_ALIGNMENT_CENTER);
                    meta_right -= bw + 7.0;
                }
                let when = fmt_notif_time(latest.created);
                let when_w = self.measure_text(&when, 11.0, false) + 4.0;
                self.text(&when, meta_right - when_w, cy + 16.0, when_w, 11.0, false,
                          color(0.56, 0.56, 0.58, a), DWRITE_TEXT_ALIGNMENT_TRAILING);
                // Chevron bawah / atas saat terbuka.
                let grey = color(0.56, 0.56, 0.58, a);
                if open {
                    self.line(chev_cx - 4.0, cy + 25.0, chev_cx, cy + 20.0, 2.0, grey);
                    self.line(chev_cx, cy + 20.0, chev_cx + 4.0, cy + 25.0, 2.0, grey);
                } else {
                    self.line(chev_cx - 4.0, cy + 20.0, chev_cx, cy + 25.0, 2.0, grey);
                    self.line(chev_cx, cy + 25.0, chev_cx + 4.0, cy + 20.0, 2.0, grey);
                }
                // Ikon trash per grup (sama preview, bukan x).
                let tc = color(0.56, 0.56, 0.58, a);
                self.line(trash_cx - 7.0, cy + 18.0, trash_cx + 7.0, cy + 18.0, 1.9, tc);
                self.line(trash_cx - 3.0, cy + 18.0, trash_cx - 3.0, cy + 15.0, 1.9, tc);
                self.line(trash_cx + 3.0, cy + 18.0, trash_cx + 3.0, cy + 15.0, 1.9, tc);
                self.line(trash_cx - 3.0, cy + 15.0, trash_cx + 3.0, cy + 15.0, 1.9, tc);
                self.line(trash_cx - 5.5, cy + 18.0, trash_cx - 4.5, cy + 30.0, 1.9, tc);
                self.line(trash_cx + 5.5, cy + 18.0, trash_cx + 4.5, cy + 30.0, 1.9, tc);
                self.line(trash_cx - 4.5, cy + 30.0, trash_cx + 4.5, cy + 30.0, 1.9, tc);
                let main_w = (meta_right - when_w - 8.0 - text_x).max(60.0);
                self.text(app, text_x, cy + 7.0, main_w,
                          if full { 15.5 } else { 13.5 }, true,
                          color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                if !open {
                    let snippet = if self.full.on("notifPreview") {
                        [latest.title.clone(), latest.body.clone()]
                            .into_iter().filter(|t| !t.is_empty())
                            .collect::<Vec<_>>().join(": ")
                    } else { String::new() };
                    self.text(if snippet.is_empty() { "New notification" } else { &snippet },
                              text_x, cy + 26.0, main_w + when_w,
                              if full { 13.5 } else { 12.0 }, false,
                              color(0.65, 0.65, 0.67, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                } else {
                    let item_x = list_x + 54.0;
                    let text_w = (list_w - 54.0 - 72.0).max(80.0);
                    let mut iy = cy + 46.0;
                    for n in items {
                        self.line(item_x, iy, list_x + list_w - 12.0, iy, 1.0,
                                  color(1.0, 1.0, 1.0, a * 0.07));
                        let title = if n.title.is_empty() { app.as_str() } else { &n.title };
                        let th = self.text_wrap(title, item_x, iy + 7.0, text_w,
                            if full { 14.5 } else { 12.5 }, true,
                            color(1.0, 1.0, 1.0, a));
                        let mut used = 7.0 + th;
                        if !n.body.is_empty() && self.full.on("notifPreview") {
                            let bh = self.text_wrap(&n.body, item_x, iy + used + 1.0, text_w,
                                if full { 13.5 } else { 12.0 }, false,
                                color(0.78, 0.78, 0.80, a));
                            used += 1.0 + bh;
                        }
                        self.text(&fmt_notif_time(n.created),
                                  list_x + list_w - 76.0, iy + 7.0, 64.0, 11.0, false,
                                  color(0.56, 0.56, 0.58, a),
                                  DWRITE_TEXT_ALIGNMENT_TRAILING);
                        iy += used + 7.0;
                    }
                }
            }
            cy += card_h + 8.0;
        }
        // Fade bawah seperti mask preview bila masih bisa scroll.
        if scroll < max_scroll - 1.0 {
            for i in 0..5 {
                let fy = list_bottom - 20.0 + i as f32 * 4.0;
                unsafe {
                    self.rt.FillRectangle(
                        &rect(list_x - 2.0, fy, list_w + 4.0, 4.0),
                        &self.brush(color(0.0, 0.0, 0.0, a * 0.16 * (i as f32 + 1.0))));
                }
            }
        }
        unsafe { self.rt.PopAxisAlignedClip(); }
    }

    /* Transisi ganti halaman persis preview: halaman lama
       overlay crossfade + geser keluar -dir*16px scale .995,
       halaman baru masuk dari +dir*22px, durasi .36 dtk
       spring-soft (pageSpringSmooth/pageLeaveSmooth).
       Arah dir mengikuti posisi ikon di dock (goto).
       Dulu hanya halaman baru fade/slide +26 satu arah dan
       halaman lama langsung hilang (terasa tidak ada animasi).
       Konten di-clip ke panel supaya slide tidak tumpah
       keluar pill ke desktop. */
    fn page_ease(&self) -> f32 {
        let t = self.page_t.clamp(0.0, 1.0);
        1.0 - (1.0 - t).powi(3)
    }
    fn draw_page_of(&mut self, page: usize, x: f32, w: f32, a: f32, slide: f32) {
        match page {
            0 => self.draw_music(x, w, a, slide),
            15 => self.draw_notifications(x, w, a, slide),
            _ => self.draw_full_page(page, x, w, a, slide),
        }
    }
    fn draw_page(&mut self, x: f32, w: f32, a: f32) {
        if self.full.all_open {
            self.draw_all_pages(x, w, a);
            return;
        }
        let e = self.page_ease();
        unsafe {
            self.rt.PushAxisAlignedClip(
                &rect(x, 0.0, w, self.h),
                D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        if let Some(prev) = self.prev_page {
            if self.page_t < 1.0 && prev != self.page {
                let blur = self.full.on("motionBlur");
                self.draw_page_of(prev, x, w,
                                  a * (1.0 - e) * if blur { 0.55 } else { 1.0 },
                                  -self.page_dir * if blur { 30.0 } else { 16.0 } * e);
            }
        }
        let slide = self.page_dir * 22.0 * (1.0 - e);
        self.draw_page_of(self.page, x, w, a * e, slide);
        unsafe { self.rt.PopAxisAlignedClip(); }
    }

    fn draw(&mut self, hwnd: HWND) {
        press_begin_draw(0, self.page, self.full.all_open,
                         self.full.settings_menu);
        let (w, h) = (self.w, self.h);
        let x = (WIN_W as f32 - w) / 2.0;
        let open = self.open_fraction();
        unsafe {
            let rc = RECT { left: 0, top: 0, right: self.dib_w, bottom: self.dib_h };
            let _ = self.rt.BindDC(self.mem_dc, &rc);
            self.rt.BeginDraw();
            // Koordinat logis tetap; presentasi diskalakan universal.
            self.rt.SetTransform(&scale_matrix(ui_scale()));
            self.rt.Clear(Some(&color(0.0, 0.0, 0.0, 0.0)));
            // Siluet v0.5.32: Classic bahu concave "beleber"
            // 18->24 + bawah convex 30->48 (morph ikut open);
            // Floating pure-rounded lama. Satu path geometry
            // dipakai bg + gradasi + clip konten + border.
            let sil = self.current_silhouette();
            let geom = if sil.floating { None }
                else { self.classic_geometry(x, w, h, sil) };
            // Appearance: Glass = permukaan tembus cahaya,
            // Soft background = abu lembut, Floating = sudut
            // atas ikut membulat + garis tepi.
            let bg = if self.full.on("glass") {
                color(0.10, 0.10, 0.13, 0.72)
            } else if self.full.on("softBg") {
                color(0.09, 0.09, 0.11, 0.96)
            } else {
                color(0.0, 0.0, 0.0, 0.96)
            };
            self.fill_silhouette(geom.as_ref(), x, w, h, sil,
                                 &self.brush(bg));
            // Gradasi album di atas bg, di bawah semua konten.
            // Hanya halaman Music saat playing (grad_target);
            // vis memudarkan ikut transisi halaman + collapse
            // ke pill supaya tidak bocor ke permukaan lain.
            {
                let now_g = windows::Win32::System::SystemInformation::GetTickCount64();
                self.grad_update(now_g);
                let t = self.grad_t(now_g);
                let e = self.page_ease();
                let page_vis = if self.full.all_open { 0.0 }
                    else if self.page == 0 { e }
                    else if self.prev_page == Some(0) && self.page_t < 1.0 { 1.0 - e }
                    else { 0.0 };
                let vis = open * page_vis;
                if vis > 0.003 {
                    if let Some(f) = self.grad_from {
                        self.draw_gradient_layer(geom.as_ref(), x, w, h, sil, f, (1.0 - t) * vis);
                    }
                    if let Some(to) = self.grad_to {
                        self.draw_gradient_layer(geom.as_ref(), x, w, h, sil, to, t * vis);
                    }
                }
            }
            // Clip semua konten ke path siluet Classic supaya
            // tidak ada gambar/teks bocor ke cutout bahu atau
            // sudut bawah. Border digambar sesudah PopLayer
            // (di akhir draw) supaya garisnya utuh 1px.
            let clip_layer = if sil.floating { None } else {
                geom.as_ref().and_then(|g| {
                    let layer = self.rt.cast::<ID2D1RenderTarget>().ok()?
                        .CreateLayer(None).ok()?;
                    let mut params = D2D1_LAYER_PARAMETERS {
                        contentBounds: rect(x - sil.shoulder, 0.0,
                                            w + sil.shoulder * 2.0, h),
                        geometricMask: std::mem::ManuallyDrop::new(
                            g.cast::<ID2D1Geometry>().ok()),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        opacityBrush: std::mem::ManuallyDrop::new(None),
                        layerOptions: D2D1_LAYER_OPTIONS_NONE,
                    };
                    self.rt.PushLayer(&params, &layer);
                    // Struct C memakai ManuallyDrop: lepas ref
                    // mask kita sendiri (PushLayer menahan
                    // ref-nya), jangan bocor tiap frame.
                    std::mem::ManuallyDrop::drop(&mut params.geometricMask);
                    std::mem::ManuallyDrop::drop(&mut params.opacityBrush);
                    Some(layer)
                })
            };
            let now = GetLocalTime();
            let clock = format!("{:02}:{:02}", now.wHour, now.wMinute);
            let t = windows::Win32::System::SystemInformation::GetTickCount64() as f32 / 1000.0;
            if open < 0.55 {
                let a = 1.0 - open / 0.55;
                if let Some((n, count, _)) = self.toast.clone() {
                    /* Skala notch + ellipsis piksel: selama pill
                       masih animasi melebar, teks menyesuaikan
                       lebar saat ini, tidak kepotong di tepi. */
                    let sc = self.idle_scale();
                    self.draw_notif_icon(&n, x + 16.0 * sc, h / 2.0 - 13.0 * sc, 26.0 * sc, a);
                    let (label, snippet) = self.notif_toast_texts(&n, count);
                    let avail = (w - NOTIF_TOAST_OVERHEAD * sc).max(40.0);
                    self.text(&self.ellipsize(&label, 13.0 * sc, true, avail),
                              x + 52.0 * sc, h / 2.0 - 17.0 * sc, avail, 13.0 * sc, true,
                              color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                    self.text(&self.ellipsize(&snippet, 12.5 * sc, false, avail),
                              x + 52.0 * sc, h / 2.0 + 1.0 * sc, avail, 12.5 * sc, false,
                              color(0.75, 0.75, 0.78, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                } else if let Some(t) = self.full.pill_toast.clone() {
                    let sc = self.idle_scale();
                    if t.action.is_some() {
                        // Toast aksi satu baris setinggi pill biasa.
                        self.draw_action_toast(x, 0.0, w, h, sc, a, &t);
                    } else {
                        // Toast polos (feedback/Shelf): kucing +
                        // judul/isi, ellipsis piksel.
                        self.cat(x + 29.0 * sc, h / 2.0, 0.62 * sc, a);
                        let avail = (w - NOTIF_TOAST_OVERHEAD * sc).max(40.0);
                        self.text(&self.ellipsize(&t.title, 13.0 * sc, true, avail),
                                  x + 52.0 * sc, h / 2.0 - 17.0 * sc, avail, 13.0 * sc, true,
                                  color(1.0, 1.0, 1.0, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.text(&self.ellipsize(&t.body, 12.5 * sc, false, avail),
                                  x + 52.0 * sc, h / 2.0 + 1.0 * sc, avail, 12.5 * sc, false,
                                  color(0.75, 0.75, 0.78, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                } else if self.charge_toast.is_some() || self.device_toast.is_some() {
                    /* Toast charge/device persis preview: masuk
                       toastSpringSmooth .4s (opacity 0, naik 6px,
                       scale .985), keluar fade+naik 260ms terakhir.
                       Isi charge: ring 36 arc + petir pulse, baterai
                       34x17 fill, persen + label; arc+fill animasi
                       .9s cubic ke persen. Device: lingkaran ikon
                       36 pulse saat connected, nama + label. */
                    let sc = self.idle_scale();
                    let now_ms = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
                    let (start, until) = if let Some((_, _, st, un)) = self.charge_toast {
                        (st, un)
                    } else if let Some((_, _, _, st, un)) = self.device_toast {
                        (st, un)
                    } else { (now_ms, now_ms) };
                    let tin = ((now_ms.saturating_sub(start)) as f32 / 400.0).clamp(0.0, 1.0);
                    let ein = 1.0 - (1.0 - tin).powi(3);
                    let tout = ((until.saturating_sub(now_ms)) as f32 / 260.0).clamp(0.0, 1.0);
                    let ta = a * ein * tout;
                    let dy = (-6.0 * (1.0 - ein) - 4.0 * (1.0 - tout)) * sc;
                    let cy = h / 2.0 + dy;
                    if let Some((plugged, pct, _, _)) = self.charge_toast {
                        let col = if plugged { color(0.19, 0.82, 0.35, ta) }
                                  else { color(1.0, 0.84, 0.04, ta) };
                        let prog = ((now_ms.saturating_sub(start)) as f32 / 900.0).clamp(0.0, 1.0);
                        let eprog = 1.0 - (1.0 - prog).powi(3);
                        let frac = pct as f32 / 100.0 * eprog;
                        let rcx = x + (26.0 + 18.0) * sc;
                        // Ring: bg putih .16, fg arc dari atas searah jarum jam.
                        unsafe {
                            let e = D2D1_ELLIPSE { point: Vector2 { X: rcx, Y: cy },
                                radiusX: 15.5 * sc, radiusY: 15.5 * sc };
                            self.rt.DrawEllipse(&e, &self.brush(color(1.0, 1.0, 1.0, 0.16 * ta)), 3.5 * sc, None);
                        }
                        let steps = (frac * 48.0).ceil() as i32;
                        for i in 0..steps {
                            let t0 = -std::f32::consts::FRAC_PI_2 + (i as f32 / 48.0) * std::f32::consts::TAU;
                            let t1 = -std::f32::consts::FRAC_PI_2
                                + ((i + 1) as f32 / 48.0).min(frac) * std::f32::consts::TAU;
                            self.line(rcx + 15.5 * sc * t0.cos(), cy + 15.5 * sc * t0.sin(),
                                      rcx + 15.5 * sc * t1.cos(), cy + 15.5 * sc * t1.sin(),
                                      3.5 * sc, col);
                        }
                        // Petir tengah, pulse .8s alternate saat plugged.
                        let pulse = if plugged {
                            1.0 + 0.18 * (0.5 + 0.5 * (t * std::f32::consts::PI / 0.8).sin())
                        } else { 1.0 };
                        self.text("⚡", rcx - 10.0 * sc, cy - 10.0 * sc * pulse,
                                  20.0 * sc, 14.0 * sc * pulse, true, col,
                                  DWRITE_TEXT_ALIGNMENT_CENTER);
                        // Baterai 34x17 + cap, fill animasi sama.
                        let bx = x + (26.0 + 36.0 + 10.0) * sc;
                        self.rrect_stroke(bx, cy - 8.5 * sc, 34.0 * sc, 17.0 * sc, 5.0 * sc,
                                          color(1.0, 1.0, 1.0, 0.55 * ta), 2.0 * sc);
                        self.rrect(bx + 34.0 * sc + 2.0 * sc, cy - 3.5 * sc, 3.0 * sc, 7.0 * sc,
                                   2.0 * sc, color(1.0, 1.0, 1.0, 0.55 * ta));
                        if frac > 0.0 {
                            self.rrect(bx + 2.0 * sc, cy - 6.5 * sc,
                                       (30.0 * frac).max(3.0) * sc, 13.0 * sc, 2.0 * sc, col);
                        }
                        let tx = bx + (40.0 + 10.0) * sc;
                        let pct_s = format!("{pct}%");
                        let pct_w = self.measure_text(&pct_s, 17.0, true) * sc;
                        self.text(&pct_s, tx, cy - 12.0 * sc, pct_w + 4.0, 17.0 * sc, true,
                                  color(1.0, 1.0, 1.0, ta), DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.text(if plugged { "Charging" } else { "Battery power" },
                                  tx + pct_w + 7.0 * sc, cy - 9.0 * sc, 140.0 * sc, 14.0 * sc,
                                  false, color(0.78, 0.78, 0.80, ta),
                                  DWRITE_TEXT_ALIGNMENT_LEADING);
                    } else if let Some((name, kind, connected, _, _)) = self.device_toast.clone() {
                        let col = if connected { color(0.19, 0.82, 0.35, ta) }
                                  else { color(1.0, 0.84, 0.04, ta) };
                        let bg = if connected { color(0.19, 0.82, 0.35, 0.16 * ta) }
                                 else { color(1.0, 0.84, 0.04, 0.14 * ta) };
                        let pulse = if connected {
                            1.0 + 0.10 * (0.5 + 0.5 * (t * std::f32::consts::PI / 0.8).sin())
                        } else { 1.0 };
                        let icx = x + (26.0 + 18.0) * sc;
                        self.circle(icx, cy, 18.0 * sc * pulse, bg, true);
                        // Glyph per kind (SVG preview 20x20 stroke 1.8).
                        let g = sc * 20.0 / 24.0;
                        let (gx, gy) = (icx - 10.0 * sc, cy - 10.0 * sc);
                        let pt = |px: f32, py: f32| (gx + px * g, gy + py * g);
                        match kind {
                            "bluetooth" => {
                                for (x1, y1, x2, y2) in [(7.0,7.0,17.0,17.0),(17.0,17.0,12.0,22.0),
                                    (12.0,22.0,12.0,2.0),(12.0,2.0,17.0,7.0),(17.0,7.0,7.0,17.0)] {
                                    let (ax, ay) = pt(x1, y1); let (bx2, by2) = pt(x2, y2);
                                    self.line(ax, ay, bx2, by2, 1.8 * g, col);
                                }
                            }
                            "audio" => {
                                // Headphone: arc atas + dua earcup + mic.
                                for i in 0..16 {
                                    let a0 = std::f32::consts::PI + (i as f32 / 16.0) * std::f32::consts::PI;
                                    let a1 = std::f32::consts::PI + ((i + 1) as f32 / 16.0) * std::f32::consts::PI;
                                    let (ax, ay) = pt(12.0 + 8.0 * a0.cos(), 13.0 + 8.0 * a0.sin());
                                    let (bx2, by2) = pt(12.0 + 8.0 * a1.cos(), 13.0 + 8.0 * a1.sin());
                                    self.line(ax, ay, bx2, by2, 1.8 * g, col);
                                }
                                self.rrect_stroke(gx + 2.5 * g, gy + 14.0 * g, 4.0 * g, 7.0 * g, 1.6 * g, col, 1.8 * g);
                                self.rrect_stroke(gx + 17.5 * g, gy + 14.0 * g, 4.0 * g, 7.0 * g, 1.6 * g, col, 1.8 * g);
                                let (ax, ay) = pt(20.0, 21.0); let (bx2, by2) = pt(16.0, 21.0);
                                self.line(ax, ay, bx2, by2, 1.8 * g, col);
                            }
                            _ => {
                                // USB: panah atas + cabang + lingkaran/kotak.
                                for (x1, y1, x2, y2) in [(12.0,3.0,12.0,15.0),(12.0,3.0,9.5,5.5),
                                    (12.0,3.0,14.5,5.5),(7.0,8.0,7.0,12.0),(7.0,12.0,10.0,14.0),
                                    (17.0,6.0,17.0,11.0),(17.0,11.0,14.0,13.0)] {
                                    let (ax, ay) = pt(x1, y1); let (bx2, by2) = pt(x2, y2);
                                    self.line(ax, ay, bx2, by2, 1.8 * g, col);
                                }
                                let (ccx, ccy) = pt(12.0, 17.5);
                                self.circle(ccx, ccy, 2.5 * g, col, false);
                                self.rrect_stroke(gx + 5.5 * g, gy + 5.0 * g, 3.0 * g, 3.0 * g, 0.5 * g, col, 1.8 * g);
                                let (dcx, dcy) = pt(17.0, 4.5);
                                self.circle(dcx, dcy, 1.5 * g, col, false);
                            }
                        }
                        let tx = x + (26.0 + 36.0 + 10.0) * sc;
                        let name_w = self.measure_text(&name, 15.0, true).min(460.0) * sc;
                        self.text(&self.ellipsize(&name, 15.0 * sc, true, 460.0 * sc), tx, cy - 11.0 * sc, name_w + 4.0,
                                  15.0 * sc, true, color(1.0, 1.0, 1.0, ta),
                                  DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.text(if connected { "Connected" } else { "Disconnected" },
                                  tx + name_w + 7.0 * sc, cy - 9.0 * sc, 140.0 * sc, 14.0 * sc,
                                  false, color(0.78, 0.78, 0.80, ta),
                                  DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                } else if self.full.hud.is_some() {
                    /* HUD pill idle persis preview #mini-hud:
                       ikon 17 + bar 130x6 #2c2c2e fill putih
                       + persen/label kanan, gap 10. */
                    let sc = self.idle_scale();
                    let (label, _target, _) = self.full.hud.clone().unwrap();
                    let frac = self.full.hud_disp;
                    let icon = if label.starts_with("Brightness") { "☀️" }
                        else if label.starts_with("Caps") { "Aa" }
                        else if label.starts_with("Wi-Fi") { "📶" }
                        else if label.starts_with("Input") { "文A" }
                        else if frac <= 0.0 { "🔇" }
                        else if frac < 0.5 { "🔉" } else { "🔊" };
                    let cy = h / 2.0;
                    self.text(icon, x + 26.0 * sc, cy - 11.0 * sc, 24.0 * sc,
                              17.0 * sc, false, color(1.0, 1.0, 1.0, a),
                              DWRITE_TEXT_ALIGNMENT_CENTER);
                    let bx = x + (26.0 + 24.0 + 10.0) * sc;
                    // Caps on/off: ikon Aa + teks, tanpa slider
                    // (pilihan Aru; preview slider 100%).
                    let caps = label.starts_with("Caps");
                    if !caps {
                        self.rrect(bx, cy - 3.0 * sc, 130.0 * sc, 6.0 * sc,
                                   3.0 * sc, color(0.17, 0.17, 0.18, a));
                        if frac > 0.0 {
                            self.rrect(bx, cy - 3.0 * sc,
                                       (130.0 * frac.clamp(0.0, 1.0)).max(6.0) * sc,
                                       6.0 * sc, 3.0 * sc,
                                       color(1.0, 1.0, 1.0, a));
                        }
                    }
                    let right = if label.starts_with("Volume")
                        || label.starts_with("Brightness") {
                        format!("{}%", (frac * 100.0).round() as i32)
                    } else { Self::hud_right(&label) };
                    let tx = if caps { bx } else { bx + 140.0 * sc };
                    self.text(&right, tx, cy - 10.0 * sc,
                              (w - (bx - x) - 140.0 * sc).max(30.0),
                              14.0 * sc, true, color(1.0, 1.0, 1.0, a),
                              DWRITE_TEXT_ALIGNMENT_LEADING);
                } else if self.lyrics_on && self.media.playing
                    && self.full.on("lyricPill")
                    && self.lyric_active().is_some()
                {
                    /* Pill lirik preview: thumb 30 r8, teks 16,
                       pad total 123, eq 25 kanan, padding 26. */
                    let sc = self.idle_scale();
                    let line = self.lyric_active()
                        .map(|(idx, active)| self.lyric_lines[idx[active]].1.clone())
                        .unwrap_or_default();
                    let shown = if self.lyric_pill_line == line.trim()
                        && !self.lyric_pill_text.is_empty() {
                        self.lyric_pill_text.clone()
                    } else { line };
                    if self.full.on("albumArtPill") {
                        self.rrect(x + 26.0 * sc, h / 2.0 - 15.0 * sc, 30.0 * sc, 30.0 * sc,
                                   8.0 * sc, color(0.16, 0.16, 0.18, a));
                        if !self.draw_art(x + 26.0 * sc, h / 2.0 - 15.0 * sc, 30.0 * sc, a) {
                            self.cat(x + 41.0 * sc, h / 2.0, 0.8 * sc, a);
                        }
                    } else {
                        self.cat(x + 41.0 * sc, h / 2.0, 0.8 * sc, a);
                    }
                    let f = self.lyric_pill_fade.clamp(0.0, 1.0);
                    let e = f * f * (3.0 - 2.0 * f);
                    if f < 1.0 && !self.lyric_pill_prev.is_empty() {
                        self.text(&self.lyric_pill_prev.clone(), x + 64.0 * sc,
                                  h / 2.0 - 11.0 * sc - e * 8.0 * sc,
                                  (w - LYRIC_PILL_PAD * sc).max(0.0),
                                  16.0 * sc, true, self.lyric_fg(a * (1.0 - e)),
                                  DWRITE_TEXT_ALIGNMENT_LEADING);
                    }
                    self.text(&shown, x + 64.0 * sc,
                              h / 2.0 - 11.0 * sc + (1.0 - e) * 8.0 * sc,
                              (w - LYRIC_PILL_PAD * sc).max(0.0), 16.0 * sc, true,
                              self.lyric_fg(a * e),
                              DWRITE_TEXT_ALIGNMENT_LEADING);
                    if self.full.on("equalizer") {
                        self.eq(x + w - 51.0 * sc, h / 2.0, a, sc);
                    }
                } else if self.minimalistic() || w < 100.0 {
                    // Cat only / almost hidden: hanya kucing tengah,
                    // walau toggle Mascot off (persis WebView).
                    let cs = if h < 45.0 { 0.8 } else { 1.0 };
                    self.cat(x + w / 2.0, h / 2.0, cs * self.idle_scale(), a);
                } else {
                /* Idle skala preview: padding 26, gap 8, maskot
                   42x34, ring 22, persen 12.5 #7ee2a8, jam 24,
                   eq 25x20 hanya saat play. Semua x skala
                   Notch size. Lebar fit-content (idle_width). */
                let sc = self.idle_scale();
                let mini = self.minimal_notch();
                let mut cx = x + (if mini { 18.0 } else { 26.0 }) * sc;
                let mut first = true;
                if self.full.on("mascot") {
                    // cat_preview basis 34 lebar -> skala 42/34;
                    // minimal notch maskot scale .82 (WebView).
                    let ms = if mini { sc * 0.82 } else { sc };
                    self.cat_preview(cx, h / 2.0, a, ms);
                    cx += 42.0 * ms;
                    first = false;
                }
                let (pct, charging) = battery();
                if let Some(p) = pct {
                    if self.full.value("ringMode") != "off" {
                        if !first { cx += 8.0 * sc; }
                        // Ring mode: water = % goal, todo = % tugas
                        // hari ini selesai, auto/battery = baterai.
                        let ring_pct = match self.full.value("ringMode").as_str() {
                            "water" => {
                                let goal: u32 = self.full.value("waterGoal")
                                    .parse().unwrap_or(1500).max(1);
                                ((self.water_ml * 100) / goal).min(100) as u8
                            }
                            "todo" => {
                                let today = today_days();
                                let tot = self.todos.iter()
                                    .filter(|t| t.2 == today).count();
                                let dn = self.todos.iter()
                                    .filter(|t| t.2 == today && t.0).count();
                                if tot == 0 { 0 } else { (dn * 100 / tot) as u8 }
                            }
                            _ => p,
                        };
                        self.batt_ring(cx + 11.0 * sc, h / 2.0, ring_pct,
                                       charging
                                       && self.full.value("ringMode") != "water"
                                       && self.full.value("ringMode") != "todo",
                                       a, sc);
                        cx += 22.0 * sc;
                        if self.full.on("batteryPct") {
                            cx += 8.0 * sc;
                            let pct_s = format!("{}%", p);
                            let pct_w = self.measure_text(&pct_s, 12.5, true) * sc;
                            self.text(&pct_s, cx, h / 2.0 - 8.0 * sc, pct_w + 4.0,
                                      12.5 * sc, true,
                                      color(0.494, 0.886, 0.659, a),
                                      DWRITE_TEXT_ALIGNMENT_LEADING);
                            cx += pct_w;
                        }
                        first = false;
                    }
                }
                if !first { cx += 8.0 * sc; }
                let clock_size = if mini { 18.0 } else { 24.0 };
                let clock_w = self.measure_text(&clock, clock_size, true) * sc;
                self.text(&clock, cx, h / 2.0 - clock_size * 0.625 * sc,
                          clock_w + 4.0, clock_size * sc, true,
                          color(1.0, 1.0, 1.0, a),
                          DWRITE_TEXT_ALIGNMENT_LEADING);
                cx += clock_w;
                if self.media.playing && self.full.on("equalizer") {
                    self.eq(cx + 8.0 * sc, h / 2.0, a, sc);
                }
                if self.full.on("bellBadge") && !self.history.is_empty() {
                    // Lonceng kuning + titik merah: ada riwayat notif.
                    let bx = x + w - 16.0 * sc;
                    self.circle(bx, 14.0 * sc, 5.0 * sc,
                                color(1.0, 0.84, 0.04, a), true);
                    self.circle(bx + 4.0 * sc, 10.0 * sc, 2.6 * sc,
                                color(1.0, 0.27, 0.23, a), true);
                }
                }
            }
            if open > 0.35 {
                let a = ((open - 0.35) / 0.65).clamp(0.0, 1.0);
                let ha = if self.page == 5 || self.full.all_open { 0.0 } else { a }; // Ask AI: header generik mati (pill + chat preview)
                // Pin kiri atas: aktif = lingkaran aksen penuh.
                let g = self.music_geom();
                self.pressable(g.pin.0 - 15.0, g.pin.1 - 15.0, 30.0, 30.0,
                               15.0, PAGE_COLORS[self.page.min(16)]);
                if self.page != 5 {
                    self.pressable(x + w - 42.0, 9.0, 32.0, 32.0, 16.0,
                                   PAGE_COLORS[self.page.min(16)]);
                }
                if self.pinned {
                    // Warna pin ikut crossfade halaman lama->baru.
                    let pc = match self.prev_page {
                        Some(prev) if self.page_t < 1.0 =>
                            mix_color(page_color(prev, ha),
                                      page_color(self.page, ha),
                                      self.page_ease()),
                        _ => page_color(self.page, ha),
                    };
                    self.circle(g.pin.0, g.pin.1, 13.0, pc, true);
                } else {
                    self.circle(g.pin.0, g.pin.1, 13.0, color(0.4, 0.4, 0.43, ha), false);
                }
                self.circle(g.pin.0, g.pin.1 - 2.0, 3.2,
                            color(1.0, 1.0, 1.0, ha), true);
                self.line(g.pin.0, g.pin.1 + 1.0, g.pin.0, g.pin.1 + 7.0, 2.0,
                          color(1.0, 1.0, 1.0, ha));
                // Header anti-tabrakan (v0.4.2): judul halaman di kiri
                // direservasi selebar teks aslinya, tanggal lengkap +
                // baterai + jam hanya digambar di ruang tersisa antara
                // judul dan kontrol kanan (eq + tombol expand), dengan
                // ukuran font diturunkan bertahap sampai muat menurut
                // ukuran DirectWrite. Tanggal tidak pernah disingkat
                // dan tidak pernah menimpa judul di lebar panel mana
                // pun (494/560/620/650/680/720/840).
                let (pct, _charging) = battery();
                // Persis mockup: petir hanya di ring, persen polos.
                let batt = if self.full.on("batteryPct") {
                    pct.map(|p| format!("{}%  ", p))
                        .unwrap_or_default()
                } else { String::new() };
                let mut head_left = x + 46.0;
                if !self.full.all_open {
                    // Judul header ikut crossfade+slide halaman
                    // (di preview pg-head bagian dari halaman):
                    // judul lama memudar geser keluar, judul baru
                    // masuk dari arah dock. Warna judul inline
                    // preview (bukan warna dock): Prayer/OCR biru,
                    // Clipboard/Notes/Notifications kuning,
                    // Calendar merah, Translate hijau, Timer oranye.
                    let title_of = |pg: usize| match pg {
                        9 => "Screenshot OCR",
                        12 => "Quick Notes",
                        _ => PAGES[pg],
                    };
                    let title_col = |pg: usize, alpha: f32| match pg {
                        7 | 9 => color(0.39, 0.82, 1.0, alpha),
                        8 | 12 | 15 => color(1.0, 0.84, 0.04, alpha),
                        11 => color(1.0, 0.27, 0.23, alpha),
                        13 => color(0.19, 0.82, 0.35, alpha),
                        10 => color(1.0, 0.62, 0.04, alpha),
                        _ => color(1.0, 1.0, 1.0, alpha),
                    };
                    let title_size = if self.is_full() { 20.0 } else { 18.0 };
                    let e = self.page_ease();
                    let mut titles: Vec<(usize, f32, f32)> = Vec::new();
                    if let Some(prev) = self.prev_page {
                        if self.page_t < 1.0 && prev != 0 && prev != 5 {
                            titles.push((prev, ha * (1.0 - e),
                                         -self.page_dir * 16.0 * e));
                        }
                    }
                    if self.page != 0 && self.page != 5 {
                        let alpha = if self.prev_page.is_some()
                            && self.page_t < 1.0 { ha * e } else { ha };
                        let off = if self.prev_page.is_some()
                            && self.page_t < 1.0 {
                            self.page_dir * 22.0 * (1.0 - e)
                        } else { 0.0 };
                        titles.push((self.page, alpha, off));
                    }
                    for (pg, alpha, off) in &titles {
                        let title = title_of(*pg);
                        let tw = self.measure_text(title, title_size, true);
                        self.text(title, x + 52.0 + off, 12.0, tw + 4.0,
                                  title_size, true,
                                  title_col(*pg, *alpha),
                                  DWRITE_TEXT_ALIGNMENT_LEADING);
                        head_left = head_left.max(x + 52.0 + tw + 14.0);
                    }
                }
                // Kontrol kanan: expand di x+w-26 (r14), eq tepat di
                // kirinya bila musik play.
                let head_right = if self.media.playing && self.full.on("equalizer") { x + w - 78.0 } else { x + w - 48.0 };
                // Warna header persis mockup: ring + persen
                // baterai hijau #7ee2a8, tanggal #e9e4d8,
                // jam bold #e9e4d8 (bukan putih semua).
                let date = if self.full.on("datetime") { full_date() }
                           else { String::new() };
                let clock_s = if self.full.on("datetime") { clock.clone() }
                              else { String::new() };
                let avail = (head_right - head_left).max(40.0);
                let mut head_size = 9.5f32;
                for cand in [14.5f32, 13.5, 12.5, 11.5, 10.5] {
                    let tw = 30.0 + self.measure_text(&batt, cand, true)
                        + self.measure_text(&date, cand, false)
                        + self.measure_text(&clock_s, cand, true) + 28.0;
                    if tw <= avail {
                        head_size = cand;
                        break;
                    }
                }
                let bw = self.measure_text(&batt, head_size, true);
                let dw = self.measure_text(&date, head_size, false);
                let cw = self.measure_text(&clock_s, head_size, true);
                let ring_w = if batt.is_empty() { 0.0 } else { 30.0 };
                let total = ring_w + bw + dw + cw
                    + if date.is_empty() { 0.0 } else { 28.0 };
                let mut hx = head_left + (avail - total).max(0.0) / 2.0;
                let hy = 14.0 + (14.5 - head_size) * 0.5;
                if !batt.is_empty() {
                    self.circle(hx + 11.0, 24.0, 10.0,
                                color(0.49, 0.89, 0.66, ha * 0.35), false);
                    self.circle(hx + 11.0, 24.0, 10.0,
                                color(0.49, 0.89, 0.66, ha), false);
                    self.text("⚡", hx + 3.0, 17.0, 16.0, 11.0, false,
                              color(0.49, 0.89, 0.66, ha),
                              DWRITE_TEXT_ALIGNMENT_CENTER);
                    hx += ring_w;
                    self.text(&batt, hx, hy, bw + 4.0, head_size, true,
                              color(0.49, 0.89, 0.66, ha),
                              DWRITE_TEXT_ALIGNMENT_LEADING);
                    hx += bw + 10.0;
                }
                if !date.is_empty() {
                    self.text(&date, hx, hy, dw + 4.0, head_size, false,
                              color(0.91, 0.89, 0.85, ha),
                              DWRITE_TEXT_ALIGNMENT_LEADING);
                    hx += dw + 18.0;
                    self.text(&clock_s, hx, hy, cw + 4.0, head_size, true,
                              color(0.91, 0.89, 0.85, ha),
                              DWRITE_TEXT_ALIGNMENT_LEADING);
                }
                if self.media.playing && self.full.on("equalizer") {
                    self.eq(x + w - 68.0, 24.0, ha, 1.0);
                }
                if self.page != 5 {
                    // Tombol expand/collapse kanan atas semua halaman
                    // (28px, preview): 680x364, Notifications 840x520.
                    let (bx, by) = (x + w - 26.0, 25.0);
                    if self.is_full() {
                        let pc = match self.prev_page {
                            Some(prev) if self.page_t < 1.0 =>
                                mix_color(page_color(prev, ha),
                                          page_color(self.page, ha),
                                          self.page_ease()),
                            _ => page_color(self.page, ha),
                        };
                        self.circle(bx, by, 14.0, pc, true);
                    } else {
                        self.circle(bx, by, 14.0, color(1.0, 1.0, 1.0, ha * 0.08), true);
                        self.circle(bx, by, 14.0, color(1.0, 1.0, 1.0, ha * 0.16), false);
                    }
                    let ec = if self.is_full() { color(1.0, 1.0, 1.0, ha) }
                             else { color(0.82, 0.82, 0.84, ha) };
                    // Panah expand dua sudut / collapse saat full.
                    let d = if self.is_full() { -1.0 } else { 1.0 };
                    for (sx, sy) in [(1.0f32, -1.0f32), (-1.0, 1.0)] {
                        let (px2, py2) = (bx + sx * 5.0 * d, by + sy * 5.0 * d);
                        self.line(px2 - sx * 4.0, py2, px2, py2, 2.0, ec);
                        self.line(px2, py2, px2, py2 - sy * 4.0, 2.0, ec);
                        self.line(bx + sx * 1.5, by + sy * 1.5, px2, py2, 2.0, ec);
                    }
                }
                self.draw_page(x, w, a);
                // Toast Undo clear, melayang di atas dock.
                if self.page == 15 {
                    if let Some(u) = &self.undo {
                        let uy = h - 104.0;
                        let label_w = self.measure_text(&u.label, 13.0, true).min(w - 220.0);
                        let tw2 = label_w + 128.0;
                        let tx = x + (w - tw2) / 2.0;
                        self.rrect(tx, uy, tw2, 38.0, 19.0,
                                   color(0.14, 0.14, 0.16, a * 0.97));
                        self.text(&u.label, tx + 16.0, uy + 11.0, label_w, 13.0, true,
                                  color(0.95, 0.95, 0.96, a), DWRITE_TEXT_ALIGNMENT_LEADING);
                        self.rrect(tx + tw2 - 102.0, uy + 6.0, 58.0, 26.0, 13.0,
                                   color(1.0, 0.84, 0.04, a * 0.18));
                        self.text("Undo", tx + tw2 - 102.0, uy + 11.0, 58.0, 13.0, true,
                                  color(1.0, 0.84, 0.04, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                        self.pressable(tx + tw2 - 40.0, uy + 5.0, 28.0, 28.0,
                                       14.0, (1.0, 0.84, 0.04));
                        self.text("×", tx + tw2 - 38.0, uy + 9.0, 26.0, 16.0, false,
                                  color(0.65, 0.65, 0.68, a), DWRITE_TEXT_ALIGNMENT_CENTER);
                    }
                }
                if self.page != 5 {
                    self.draw_dock(x, w, h, a);
                }
                self.draw_overlays(x, w, h, a);
            }
            self.draw_press_ring(0);
            if clip_layer.is_some() {
                self.rt.PopLayer();
            }
            if sil.floating || self.full.on("glass") {
                self.stroke_silhouette(geom.as_ref(), x, w, h, sil,
                    &self.brush(color(1.0, 1.0, 1.0, 0.14)));
            }
            let _ = self.rt.EndDraw(None, None);

            if !self.bits.is_null() {
                let sc = ui_scale();
                let (pw, ph) = (self.dib_w, self.dib_h);
                let px = std::slice::from_raw_parts_mut(self.bits, (pw * ph) as usize);
                let cx = pw / 2;
                let cy = ((h * sc / 2.0) as i32).clamp(0, ph - 1);
                let center = px[(cy * pw + cx) as usize];
                if center >> 24 == 0 {
                    // Fallback alpha hanya di dalam siluet:
                    // cutout bahu concave + sudut bawah harus
                    // tetap transparan (tidak bocor rect).
                    let x0 = ((x - sil.shoulder) * sc).max(0.0) as i32;
                    let x1 = ((x + w + sil.shoulder) * sc).min(pw as f32) as i32;
                    let y1 = (h * sc).min(ph as f32) as i32;
                    for yy in 0..y1 {
                        for xx in x0..x1 {
                            let lx = (xx as f32 + 0.5) / sc - x;
                            let ly = (yy as f32 + 0.5) / sc;
                            if sil.contains(lx, ly, w, h) {
                                let p = &mut px[(yy * pw + xx) as usize];
                                if *p >> 24 == 0 { *p |= 0xF5 << 24; }
                            }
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
            let mut size = SIZE { cx: self.dib_w, cy: self.dib_h };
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

    /* Rect pill di koordinat layar FISIK (hover/hit-test global):
       ukuran logis x skala universal. */
    fn pill_rect(&self, hwnd: HWND) -> (f32, f32, f32, f32) {
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(hwnd, &mut wr);
        }
        let sc = ui_scale();
        let x = wr.left as f32 + (WIN_W as f32 - self.w) / 2.0 * sc;
        (x, wr.top as f32, self.w * sc, self.h * sc)
    }

    /* Terapkan skala universal monitor saat ini bila berubah
       (resolusi/DPI/monitor berubah): buat ulang DIB fisik,
       resize + pusatkan jendela di atas monitor itu, resize
       Settings yang terbuka (posisi dipertahankan, di-clamp
       ke work area). Return true bila skala berubah. */
    fn apply_ui_scale(&mut self, hwnd: HWND) -> bool {
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let (new_scale, mi) = monitor_ui_scale(monitor, GetDpiForWindow(hwnd));
            if (new_scale - ui_scale()).abs() < 0.002 {
                return false;
            }
            let old_scale = ui_scale();
            set_ui_scale(new_scale);
            let (pw, ph) = (win_phys_w(), win_phys_h());
            // DIB baru dulu; gagal = kembali ke skala lama.
            let mem_dc = CreateCompatibleDC(None);
            let mut bmi = BITMAPINFO::default();
            bmi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = pw;
            bmi.bmiHeader.biHeight = -ph;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB.0;
            bmi.bmiHeader.biSizeImage = (pw * ph * 4) as u32;
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS,
                                       &mut bits, None, 0);
            let dib = match dib {
                Ok(h) if !h.is_invalid() && !bits.is_null() => h,
                _ => {
                    set_ui_scale(old_scale);
                    let _ = DeleteDC(mem_dc);
                    return false;
                }
            };
            SelectObject(mem_dc, dib.into());
            let (old_dc, old_dib) = (self.mem_dc, self.dib);
            self.mem_dc = mem_dc;
            self.dib = dib;
            self.bits = bits as *mut u32;
            self.dib_w = pw;
            self.dib_h = ph;
            // Bitmap D2D lama terikat DC/device lama: buat ulang.
            self.art_bmp = None;
            self.icon_bmps.clear();
            self.attach_bmps.clear();
            let _ = DeleteDC(old_dc);
            let _ = DeleteObject(old_dib.into());
            // Jendela pill: tengah atas monitor yang sama.
            let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
            let win_x = mi.rcMonitor.left + (mon_w - pw) / 2;
            let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), win_x,
                                 mi.rcMonitor.top, pw, ph,
                                 SWP_NOACTIVATE);
            // Settings terbuka: resize, posisi di-clamp work area.
            if self.full.settings_hwnd != 0 {
                let sh = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
                let (sw, shh) = (settings_phys_w(), settings_phys_h());
                let mut wr = RECT::default();
                let _ = GetWindowRect(sh, &mut wr);
                let sx = wr.left.clamp(mi.rcWork.left,
                                       (mi.rcWork.right - sw).max(mi.rcWork.left));
                let sy = wr.top.clamp(mi.rcWork.top,
                                      (mi.rcWork.bottom - shh).max(mi.rcWork.top));
                let _ = SetWindowPos(sh, Some(HWND_TOPMOST), sx, sy, sw, shh,
                                     SWP_NOACTIVATE);
                self.draw_settings(sh);
            }
            self.full.needs_draw = true;
            true
        }
    }

    fn step(&mut self, hwnd: HWND) {
        /* Skala universal: cek resolusi/DPI monitor tiap detik
           (ganti resolusi, scaling Windows, pindah monitor)
           tanpa restart; WM_DPICHANGED juga memicunya. */
        {
            let now = unsafe {
                windows::Win32::System::SystemInformation::GetTickCount64()
            };
            if now.saturating_sub(self.scale_at) >= 1000 {
                self.scale_at = now;
                if self.apply_ui_scale(hwnd) {
                    self.draw(hwnd);
                }
            }
        }
        /* Hover polling kursor global (jendela layered + pill
           WebView2 di atasnya bisa menelan WM_MOUSEMOVE). Pin
           menahan panel tetap terbuka. */
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let (px, py, pw, _ph) = self.pill_rect(hwnd);
                let (open_w, open_h) = self.open_size();
                let sc = ui_scale();
                // Hover mengikuti siluet, bukan rect: cutout bahu
                // concave + sudut bawah tidak membuka/menahan
                // panel. Koordinat fisik -> logis (skala
                // universal), target terpusat sama seperti badan.
                let center_x = px + pw / 2.0;
                let local = |hw: f32| (
                    (pt.x as f32 - center_x) / sc + hw / 2.0,
                    (pt.y as f32 - py) / sc);
                let in_current = {
                    let (lx, ly) = local(self.w);
                    self.current_silhouette().contains(lx, ly, self.w, self.h)
                };
                let idle_target_w = self.idle_width();
                let idle_target_h = self.idle_h();
                let in_shape = |hw: f32, hh: f32, expanded: bool| {
                    let (lx, ly) = local(hw);
                    self.target_silhouette(expanded).contains(lx, ly, hw, hh)
                };
                let inside_pill = in_current;
                // Siluet pill idle tujuan (bisa lebih lebar dari
                // panel saat lirik panjang): latch baru lepas
                // setelah kursor benar-benar keluar dari bentuk
                // ini, jadi pill yang melebar saat collapse /
                // ganti baris tidak membuka lagi kursor diam.
                let inside_idle = in_shape(idle_target_w, idle_target_h, false);
                if self.expanded {
                    /* Toggle lirik off: panel menyusut 650->494
                       terpusat, tepi kiri geser kanan melewati
                       kursor yang diam di tombol lirik sehingga
                       terbaca hover-keluar dan panel langsung hide.
                       Hold menahan panel tetap terbuka selama kursor
                       masih di area panel lama; lepas begitu kursor
                       masuk panel baru (hover normal) atau keluar
                       dari area lama (collapse seperti biasa). */
                    let inside_target = in_shape(open_w, open_h, true);
                    if self.hover_hold_w > 0.0
                        && (inside_target
                            || !in_shape(self.hover_hold_w, self.hover_hold_h.max(OPEN_H), true)) {
                        self.hover_hold_w = 0.0;
                        self.hover_hold_h = 0.0;
                    }
                    // Quick Notes: selesai paste/edit lalu kursor
                    // keluar panel = blur, supaya auto-hide jalan
                    // (fokus "note" sebelumnya menahan panel selamanya).
                    if self.full.focus == "note" && !inside_target
                        && self.hover_hold_w == 0.0
                        && self.drag == Drag::None && !self.pinned {
                        self.full.focus = "";
                    }
                    self.expanded = inside_target || self.hover_hold_w > 0.0
                        || self.pinned || self.drag != Drag::None
                        || self.drop_session.is_some()
                        || !self.full.focus.is_empty() || self.full.all_open;
                    if !self.expanded {
                        self.hover_latch = true;
                    }
                } else {
                    self.hover_hold_w = 0.0;
                    self.hover_hold_h = 0.0;
                    self.notif_full = false;
                    self.page_full = false;
                    if !inside_idle {
                        self.hover_latch = false;
                    }
                    // Pill yang melebar ke bawah kursor diam (ganti
                    // baris lirik) tidak membuka panel; kursor harus
                    // bergerak masuk sendiri.
                    let moved = self.last_cursor != (pt.x, pt.y);
                    let hover_opens = self.full.value("openMode") != "click";
                    // Toast aksi: hover tidak membuka panel
                    // (tombol harus bisa diklik); latch ditahan
                    // supaya sesudah toast hilang kursor yang
                    // masih di pill tidak langsung membuka.
                    let action_toast = self.full.pill_toast.as_ref()
                        .map(|t| t.action.is_some()).unwrap_or(false);
                    if action_toast { self.hover_latch = true; }
                    self.expanded = (hover_opens && inside_pill
                        && !self.hover_latch && moved && !action_toast)
                        || self.pinned || self.drag != Drag::None
                        || self.drop_session.is_some()
                        || !self.full.focus.is_empty();
                }
                if self.expanded && self.last_cursor != (pt.x, pt.y) {
                    self.full.needs_draw = true; // hover X/baris lirik
                }
                // Pupil kucing mengikuti kursor global (preview:
                // target clamp(dx/260)*1.7, clamp(dy/220)*1.15
                // dari tengah maskot idle, lerp 0.14). Kucing
                // terlihat di pill idle + halaman Ask AI.
                if self.full.on("mascot") && !self.full.on("reducedMotion")
                    && (!self.expanded || self.page == 5) {
                    let cat_cx = px + 47.0 * self.idle_scale() * sc;
                    let cat_cy = py + self.idle_h() * sc / 2.0;
                    let tx = ((pt.x as f32 - cat_cx) / (260.0 * sc)).clamp(-1.0, 1.0) * 1.7;
                    let ty = ((pt.y as f32 - cat_cy) / (220.0 * sc)).clamp(-1.0, 1.0) * 1.15;
                    let (ox, oy) = self.full.pupil;
                    let nx = ox + (tx - ox) * 0.14;
                    let ny = oy + (ty - oy) * 0.14;
                    if (nx - ox).abs() > 0.005 || (ny - oy).abs() > 0.005 {
                        self.full.pupil = (nx, ny);
                        self.full.needs_draw = true;
                    }
                }
                if self.last_cursor != (pt.x, pt.y) || self.expanded {
                    self.last_interact = unsafe {
                        windows::Win32::System::SystemInformation::GetTickCount64()
                    };
                }
                self.last_cursor = (pt.x, pt.y);
                let mut wr2 = RECT::default();
                let _ = GetWindowRect(hwnd, &mut wr2);
                self.full.mouse = ((pt.x - wr2.left) as f32 / sc,
                                   (pt.y - wr2.top) as f32 / sc);
                /* Click-through idle: WM_NCHITTEST HTTRANSPARENT
                   membuat OLE drag manager melewati pill.
                   Selama tombol kiri turun (drag file dari
                   Explorer) dan kursor di siluet, hit-test
                   jadi HTCLIENT khusus area pill supaya
                   IDropTarget ditemukan; klik biasa tidak
                   berubah karena tombol belum turun saat
                   hit-test klik. */
                let ldown = GetAsyncKeyState(0x01) < 0;
                self.full.drop_probe = ldown
                    && !self.full.shelf_ole_started
                    && (in_current || self.drop_session.is_some());
            }
        }
        // Grace restore drag eksternal: kursor keluar zona
        // tapi masih di jendela transparan >350ms = batal,
        // kembalikan snapshot (DragLeave juga mengembalikan).
        if let Some(sess) = self.drop_session {
            if sess.leave_at > 0 {
                let now = full::now_tick();
                if now.saturating_sub(sess.leave_at) > 350 {
                    self.restore_drop_session();
                }
            }
        }
        /* Esc = collapse expand (mockup). Jendela tidak fokus
           (noactivate) jadi WM_KEYDOWN tidak sampai; poll
           GetAsyncKeyState edge-triggered. Panel tetap terbuka. */
        {
            // Selama drag-out OLE modal, Esc milik DoDragDrop
            // (cancel drag), bukan collapse panel.
            let esc = !self.full.shelf_ole_started
                && self.drop_session.is_none()
                && unsafe { GetAsyncKeyState(VK_ESCAPE.0 as i32) } < 0;
            if esc && !self.esc_down && self.page == 13
                && self.full.tr_picker != 0 {
                self.tr_close_picker();
            } else if esc && !self.esc_down && self.full.focus == "todo" {
                // Esc batalkan Add/Edit inline, panel tetap terbuka.
                self.full.todo_adding = false;
                self.full.todo_edit = None;
                self.full.todo_input.clear();
                self.full.focus = "";
                self.full.needs_draw = true;
            } else if esc && !self.esc_down && self.expanded && self.page == 5 {
                if self.full.ai_chat {
                    self.full.ai_chat = false;
                    self.hover_hold_w = 720.0;
                    self.hover_hold_h = FULL_H;
                } else {
                    self.ai_go_back();
                }
            } else if esc && !self.esc_down && self.expanded && self.is_full() {
                if self.page == 15 {
                    self.notif_full = false;
                    self.hover_hold_w = NOTIF_FULL_W;
                    self.hover_hold_h = NOTIF_FULL_H;
                } else {
                    self.page_full = false;
                    self.hover_hold_w = FULL_W;
                    self.hover_hold_h = FULL_H;
                }
            }
            self.esc_down = esc;
        }
        while let Ok(info) = self.media_rx.try_recv() {
            /* Jam playback monoton (media_clock): selama lagu sama
               dan tetap playing, posisi tampil tidak pernah mundur
               karena snapshot plugin yang stale/reset/beku. Seek
               besar sungguhan diterima setelah terkonfirmasi poll
               berikutnya yang ikut bergerak. */
            let same_track = info.available && self.media.available
                && !info.title.is_empty()
                && info.title == self.media.title
                && info.artist == self.media.artist;
            let prev_pos = self.media_position();
            let prev_playing = self.media.playing;
            let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
            let (pos, pending) = media_clock::reconcile_position(
                prev_pos, same_track, prev_playing,
                info.position, info.playing, now,
                self.media_pending_seek);
            self.media = info;
            self.media.position = pos;
            self.media_at = now;
            self.media_pending_seek = pending;
        }
        /* Lirik hanya dicari setelah toggle dinyalakan (aturan
           toggle-only), dan dicari ulang tiap lagu ganti. */
        if self.lyrics_on && self.media.available && !self.media.title.is_empty() {
            let key = format!("{}|{}", self.media.title, self.media.artist);
            if key != self.lyric_key {
                self.lyric_key = key.clone();
                self.lyric_state = "loading";
                self.lyric_lines.clear();
                fetch_lyrics(self.lyric_tx.clone(), key,
                             self.media.title.clone(), self.media.artist.clone(),
                             self.media.album.clone(), self.media.duration);
            }
        }
        while let Ok((key, state, lines)) = self.lyric_rx.try_recv() {
            if key == self.lyric_key {
                self.lyric_state = state;
                self.lyric_lines = lines;
                self.lyric_last_active = 0;
                self.lyric_active_key.clear();
                self.lyric_scroll = 0.0;
                self.lyric_hold_until = 0;
            }
        }
        if self.lyrics_on {
            if let Some((_, active)) = self.lyric_active() {
                self.lyric_last_active = active;
                self.lyric_active_key = self.lyric_key.clone();
            }
        }
        while let Ok(list) = self.notif_rx.try_recv() {
        let now0 = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let fresh: Vec<Notif> = list.iter()
            .filter(|n| !self.seen_notif.contains(&n.id)).cloned().collect();
        let first = !self.notif_init;
        self.notif_init = true;
        for n in &list { self.seen_notif.insert(n.id); }
        if !fresh.is_empty() && !first {
            // Burst merge: satu pill per app, teks terbaru + count.
            let latest = fresh.last().unwrap().clone();
            let count = fresh.iter().filter(|n| n.app == latest.app).count() as u32;
            if self.full.on("windowsToast") {
                self.toast = Some((latest, count, now0 + 4500));
            }
        }
        /* Riwayat: semua notif yang terlihat dicatat sekali
           (dedup app+judul+isi+waktu), termasuk yang sudah ada
           saat start. Ikon app yang baru ketahuan ditempel ke
           riwayat lama app yang sama. */
        let mut changed = false;
        for n in &list {
            if n.icon.is_some() {
                for h in self.history.iter_mut() {
                    if h.app == n.app && h.icon.is_none() {
                        h.icon = n.icon.clone();
                    }
                }
            }
            if !self.history.iter().any(|h| h.key() == n.key()) {
                self.history.push(n.clone());
                changed = true;
            }
        }
        if changed {
            self.history.sort_by(|a, b| b.created.cmp(&a.created));
            self.history.truncate(200);
            save_history(&self.history);
        }
        self.notifs = list.into_iter().rev().take(50).collect();
    }
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        if let Some((_, _, until)) = self.toast {
            if now > until { self.toast = None; }
        }
        /* Animasi charge preview: colok/cabut cas -> toast pill
           3,5 dtk. Debounce status stabil 1,2 dtk supaya kontak
           longgar tidak berkedip. Default off (batteryToast),
           pilihan tersimpan dipertahankan. */
        {
            let (_, charging) = battery();
            if !self.full.on("batteryToast") {
                self.charge_stable = Some(charging);
                self.charge_pending = None;
                self.charge_queue = None;
            } else if self.charge_stable.is_none() {
                self.charge_stable = Some(charging);
            } else if Some(charging) != self.charge_stable {
                match self.charge_pending {
                    Some((p, since)) if p == charging => {
                        if now.saturating_sub(since) >= 1200 {
                            self.charge_stable = Some(charging);
                            self.charge_pending = None;
                            self.charge_queue = Some(charging);
                        }
                    }
                    _ => self.charge_pending = Some((charging, now)),
                }
            } else {
                self.charge_pending = None;
            }
        }
        /* Animasi device connect preview: poll 4 dtk, perubahan
           harus terlihat 2 poll beruntun (anti flap), antre
           setelah notif + charge. Default off (deviceToast). */
        self.device_poll_on.store(
            self.full.on("deviceToast") || self.full.on("hudBluetooth"),
            std::sync::atomic::Ordering::Relaxed);
        while let Ok(list) = self.device_rx.try_recv() {
            if !self.full.on("deviceToast") && !self.full.on("hudBluetooth") {
                self.known_devices = None;
                continue;
            }
            let Some(known) = self.known_devices.clone() else {
                self.known_devices = Some(list);
                continue;
            };
            let mut diffs: Vec<(DeviceInfo, bool)> = Vec::new();
            for d in &list {
                if !known.iter().any(|k| k.id == d.id) { diffs.push((d.clone(), true)); }
            }
            for d in &known {
                if !list.iter().any(|k| k.id == d.id) { diffs.push((d.clone(), false)); }
            }
            if !diffs.is_empty() {
                // Device berubah: tahan HUD volume 4 dtk dan
                // buang HUD volume yang sudah tampil/antre,
                // toast device yang menang (tidak dobel).
                self.full.vol_hud_suppress_until = now + 4000;
                if self.full.hud.as_ref()
                    .map(|(l, _, _)| l.starts_with("Volume"))
                    .unwrap_or(false) { self.full.hud = None; }
                if self.full.hud_pending.as_ref()
                    .map(|(l, _, _)| l.starts_with("Volume"))
                    .unwrap_or(false) { self.full.hud_pending = None; }
            }
            let mut seen: Vec<String> = Vec::new();
            for (dev, connected) in diffs {
                let key = format!("{}|{}", dev.id, connected);
                seen.push(key.clone());
                let count = self.pending_devices.get(&key).copied().unwrap_or(0) + 1;
                if count >= 2 {
                    self.pending_devices.remove(&key);
                    if let Some(k) = &mut self.known_devices {
                        if connected { k.push(dev.clone()); }
                        else { k.retain(|x| x.id != dev.id); }
                    }
                    // Flap saat toast tampil / antre berlawanan: abaikan/niadakan.
                    let cur_same = self.device_toast.as_ref()
                        .map(|(n, _, c, _, _)| n == &dev.name && *c != connected)
                        .unwrap_or(false);
                    if !cur_same {
                        if let Some(i) = self.device_queue.iter()
                            .position(|(n, _, c)| n == &dev.name && *c != connected) {
                            self.device_queue.remove(i);
                        } else if !self.device_queue.iter()
                            .any(|(n, _, c)| n == &dev.name && *c == connected) {
                            let allowed = if dev.kind == "bluetooth" {
                                self.full.on("hudBluetooth")
                                    || self.full.on("deviceToast")
                            } else { self.full.on("deviceToast") };
                            if allowed {
                                self.device_queue.push(
                                    (dev.name.clone(), dev.kind, connected));
                            }
                        }
                    }
                } else {
                    self.pending_devices.insert(key, count);
                }
            }
            self.pending_devices.retain(|k, _| seen.contains(k));
        }
        // Tampilkan toast charge/device bergantian, tidak menimpa
        // notif / panel terbuka (preview: antre).
        if let Some((_, _, _, until)) = self.charge_toast {
            if now > until { self.charge_toast = None; }
        }
        if let Some((_, _, _, _, until)) = self.device_toast {
            if now > until { self.device_toast = None; }
        }
        if !self.expanded && self.toast.is_none()
            && self.charge_toast.is_none() && self.device_toast.is_none()
            && self.full.pill_toast.is_none() && self.full.hud.is_none() {
            if let Some(plugged) = self.charge_queue.take() {
                let pct = battery().0.unwrap_or(0);
                self.charge_toast = Some((plugged, pct, now, now + 3500));
            } else if !self.device_queue.is_empty() {
                let (name, kind, connected) = self.device_queue.remove(0);
                self.device_toast = Some((name, kind, connected, now, now + 3500));
                self.full.vol_hud_suppress_until = now + 4000;
                if self.full.hud.as_ref()
                    .map(|(l, _, _)| l.starts_with("Volume"))
                    .unwrap_or(false) { self.full.hud = None; }
                if self.full.hud_pending.as_ref()
                    .map(|(l, _, _)| l.starts_with("Volume"))
                    .unwrap_or(false) { self.full.hud_pending = None; }
            }
        }
        if self.undo.is_some() {
            // Hover toast Undo = pause timer 8 detik.
            let mut pt = POINT::default();
            let (px, py, pw, ph) = self.pill_rect(hwnd);
            let hovering = unsafe { GetCursorPos(&mut pt) }.is_ok() && {
                let sc = ui_scale();
                let ux = px + 40.0 * sc;
                let uy = py + ph - 104.0 * sc;
                (pt.x as f32) >= ux && (pt.x as f32) <= ux + pw - 80.0 * sc
                    && (pt.y as f32) >= uy && (pt.y as f32) <= uy + 36.0 * sc
            };
            let mut expired = false;
            if let Some(u) = &mut self.undo {
                if hovering && u.paused_remaining.is_none() {
                    u.paused_remaining = Some(u.until.saturating_sub(now).max(1));
                } else if !hovering {
                    if let Some(rem) = u.paused_remaining.take() {
                        u.until = now + rem;
                    }
                }
                expired = u.paused_remaining.is_none() && now > u.until;
            }
            if expired {
                self.undo = None;
            }
        }
        let dt = ((now.saturating_sub(self.last_tick)) as f32 / 1000.0).clamp(0.001, 0.05);
        if self.last_tick > 0 {
            let ms = dt * 1000.0;
            self.frame_ms = if self.frame_ms == 0.0 { ms } else { self.frame_ms * 0.9 + ms * 0.1 };
        }
        self.last_tick = now;
        self.eq_step(now);
        if self.pomo_running {
            self.pomo_left -= dt;
            if self.pomo_left <= 0.0 {
                /* Fase selesai: ganti fase + siapkan durasi
                   berikutnya. Notify on -> fase menunggu
                   pilihan toast aksi / Start di panel (tidak
                   auto-jalan); notify off -> auto-jalan seperti
                   lama (tidak ada toast untuk memilih, user
                   tidak terkunci tanpa pemberitahuan).
                   Snooze fokus ekstra tidak menambah sesi. */
                if self.pomo_focus {
                    if self.full.pomo_extra_focus {
                        self.full.pomo_extra_focus = false;
                    } else {
                        self.pomo_sessions += 1;
                    }
                    self.pomo_focus = false;
                    self.pomo_left = self.full.value("pomoBreak").parse::<f32>().unwrap_or(5.0) * 60.0;
                } else {
                    self.pomo_focus = true;
                    self.pomo_left = self.full.value("pomoFocus").parse::<f32>().unwrap_or(25.0) * 60.0;
                }
                if self.full.on("pomoNotify") {
                    self.pomo_running = false;
                }
            }
        }
        let (open_w, open_h) = self.open_size();
        // Idle melebar otomatis mengikuti baris lirik aktif.
        let idle_w = self.idle_width();
        let idle_cat_mins: u64 = self.full.value("idleCatMode")
            .parse().unwrap_or(0);
        let idle_cat = idle_cat_mins > 0 && !self.expanded
            && !self.media.playing && self.toast.is_none()
            && self.full.pill_toast.is_none()
            && self.last_interact > 0
            && now.saturating_sub(self.last_interact)
                > idle_cat_mins * 60_000;
        let minimal = !self.expanded && self.toast.is_none()
            && self.charge_toast.is_none() && self.device_toast.is_none()
            && self.full.hud.is_none() && self.full.pill_toast.is_none()
            && (self.minimalistic() || idle_cat)
            && !(self.lyrics_on && self.media.playing && self.full.on("lyricPill"));
        let (tw, th) = if self.expanded {
            (open_w, open_h)
        } else if minimal {
            // Cat only 64x55; Almost hidden 132x38 kucing tengah.
            let mw = if self.full.value("minimalStyle") == "hidden" {
                132.0
            } else { 64.0 };
            (mw * self.idle_scale(), self.idle_h())
        } else {
            (idle_w, self.idle_h())
        };
        /* Pill lirik idle: spring lebar lebih lambat (settle
           ±0,85 dtk, bukan ±0,55) supaya ganti baris terasa smooth,
           bukan menyentak. Expand/collapse panel tetap cepat. */
        let lyric_pill = !self.expanded && self.toast.is_none()
            && self.charge_toast.is_none() && self.device_toast.is_none()
            && self.full.hud.is_none() && self.full.pill_toast.is_none()
            && self.lyrics_on && self.media.playing;
        let (k, c) = if self.full.on("reducedMotion") {
            (140.0f32, 30.0f32) // damping tinggi, tanpa overshoot
        } else if lyric_pill { (85.0, 17.5) }
        else { match self.full.value("animSpeed").as_str() {
            "slow" => (120.0, 21.0), "fast" => (320.0, 34.0),
            _ => (210.0, 27.0),
        } };
        self.lyric_pill_fade = (self.lyric_pill_fade + dt / 0.45).min(1.0);
        let prev_dw = tw - self.w;
        self.vw += ((tw - self.w) * k - self.vw * c) * dt;
        self.vh += ((th - self.h) * 210.0 - self.vh * 27.0) * dt;
        self.w += self.vw * dt;
        self.h += self.vh * dt;
        /* Tanpa bounce: saat idle, lebar tidak boleh melewati
           target ke arah mana pun (menyusut ke idle maupun
           melebar/menyusut mengikuti baris lirik berikutnya). */
        if !self.expanded {
            if prev_dw != 0.0 && (tw - self.w) * prev_dw <= 0.0 {
                self.w = tw;
                self.vw = 0.0;
            }
            if self.h < th { self.h = th; self.vh = self.vh.max(0.0); }
        }
        if (tw - self.w).abs() < 0.4 && self.vw.abs() < 4.0 { self.w = tw; self.vw = 0.0; }
        if (th - self.h).abs() < 0.4 && self.vh.abs() < 4.0 { self.h = th; self.vh = 0.0; }
        // Durasi transisi halaman preview .36 dtk; animSpeed
        // slow/fast dan Reduce motion (.1 dtk) dihormati.
        let page_dur = if self.full.on("reducedMotion") { 0.10 }
            else { match self.full.value("animSpeed").as_str() {
                "slow" => 0.50, "fast" => 0.22, _ => 0.36 } };
        self.page_t = (self.page_t + dt / page_dur).min(1.0);
        if self.page_t >= 1.0 {
            self.prev_page = None;
        }
        self.full_step(hwnd, dt);
        // Scroll Notifications smooth menuju target (wheel/drag).
        let scroll_diff = self.notif_scroll_target - self.notif_scroll;
        if scroll_diff.abs() > 0.05 {
            self.notif_scroll += scroll_diff * (dt * 14.0).min(1.0);
            if (self.notif_scroll_target - self.notif_scroll).abs() < 0.1 {
                self.notif_scroll = self.notif_scroll_target;
            }
        }
        let sec = unsafe { GetLocalTime().wSecond };
        if sec != self.second {
            // Hide in full screen: foreground window menutupi
            // seluruh monitor -> sembunyikan pill.
            if self.full.on("fullscreen") {
                unsafe {
                    let fg = GetForegroundWindow();
                    let mut fr = RECT::default();
                    let _ = GetWindowRect(fg, &mut fr);
                    let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
                    let mut mi = MONITORINFO {
                        cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                        ..Default::default()
                    };
                    let _ = GetMonitorInfoW(mon, &mut mi);
                    let fs = fg != hwnd
                        && fr.left <= mi.rcMonitor.left
                        && fr.top <= mi.rcMonitor.top
                        && fr.right >= mi.rcMonitor.right
                        && fr.bottom >= mi.rcMonitor.bottom;
                    if fs && !self.fs_hidden {
                        self.fs_hidden = true;
                        let _ = ShowWindow(hwnd, SW_HIDE);
                    } else if !fs && self.fs_hidden {
                        self.fs_hidden = false;
                        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                    }
                }
            } else if self.fs_hidden {
                self.fs_hidden = false;
                unsafe { let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE); }
            }
            unsafe {
                // Layer mode: behind = lepas topmost (di belakang
                // app lain), top/clickthrough = tetap topmost.
                let z = if self.full.value("layerMode") == "behind" {
                    HWND_NOTOPMOST
                } else { HWND_TOPMOST };
                let _ = SetWindowPos(hwnd, Some(z), 0, 0, 0, 0,
                                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                // Settings yang terbuka harus tetap di depan panel
                // (v0.4.2): re-assert topmost pill di atas tidak
                // boleh mengubur Settings di belakang Notifications.
                // Pill sendiri tetap aktif/hover seperti biasa.
                if self.full.settings_hwnd != 0 {
                    let sh = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
                    let _ = SetWindowPos(sh, Some(HWND_TOPMOST), 0, 0, 0, 0,
                                         SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                }
            }
            if self.expanded && self.page == 0 && self.drag != Drag::Volume {
                if let Some(v) = volume_get() {
                    self.volume = v;
                }
            }
        }
        let animating = self.vw != 0.0 || self.vh != 0.0 || self.page_t < 1.0
            || (self.notif_scroll_target - self.notif_scroll).abs() > 0.05;
        // Redraw animasi tekan/Pause/toggle hanya selama berjalan
        // (±0,35 dtk), sesudah itu idle kembali diam (RAM enteng).
        let pomo_anim = self.full.pomo_anim_at > 0
            && now.saturating_sub(self.full.pomo_anim_at) < self.anim_dur_ms();
        let toggle_anim = self.full.toggle_anim
            .map(|(_, started, _)| {
                now.saturating_sub(started) < self.anim_dur_ms()
            }).unwrap_or(false);
        if animating || self.media.playing || self.pomo_running || sec != self.second || self.toast.is_some() || self.charge_toast.is_some() || self.device_toast.is_some() || self.undo.is_some() || self.full.hud.is_some() || self.full.pill_toast.is_some() || self.full.needs_draw || self.full.timer_running || !self.full.ghosts.is_empty()
            || press_active(0) || pomo_anim || toggle_anim {
            self.second = sec;
            self.draw(hwnd);
        }
        if self.full.settings_hwnd != 0
            && (press_active(1) || toggle_anim) {
            let sh = HWND(self.full.settings_hwnd as *mut std::ffi::c_void);
            self.draw_settings(sh);
        }
        self.full.needs_draw = false;
    }

    /* Klik di koordinat jendela. Return true bila tertangani. */
    fn click(&mut self, cx: f32, cy: f32) -> bool {
        if !self.expanded {
            // Toast aksi di pill idle: tombol/x/badan toast
            // ditangani di sini, panel tidak ikut terbuka.
            if self.full.pill_toast.as_ref()
                .map(|t| t.action.is_some()).unwrap_or(false) {
                let x = (WIN_W as f32 - self.w) / 2.0;
                return self.click_action_toast(
                    cx, cy, x, 0.0, self.w, self.h,
                    self.idle_scale(), false);
            }
            // Open notch = Click: klik pill idle yang membuka.
            if self.full.value("openMode") == "click" {
                let x = (WIN_W as f32 - self.w) / 2.0;
                if cx >= x && cx <= x + self.w && cy >= 0.0 && cy <= self.h {
                    self.expanded = true;
                    self.hover_latch = false;
                    return true;
                }
            }
            return false;
        }
        let x = (WIN_W as f32 - self.w) / 2.0;
        // Toast aksi di kartu panel: sebelum pin/dock/halaman
        // supaya klik tombol tidak menembus ke kontrol bawah.
        if self.full.toast_msg.as_ref()
            .map(|t| t.action.is_some()).unwrap_or(false) {
            let t = self.full.toast_msg.clone().unwrap();
            let (tx, ty, tw, th) =
                self.panel_toast_geom(x, self.w, self.h, &t);
            if self.click_action_toast(cx, cy, tx, ty, tw, th, 1.0, true) {
                return true;
            }
        }
        let g = self.music_geom();
        // Pill Ask AI: header (pin/expand) tidak digambar, jadi
        // kliknya jangan ditelan handler header tak terlihat.
        if self.page == 5 && !self.full.all_open {
            return self.full_click(cx, cy);
        }
        if self.page == 13 && self.full.tr_picker != 0 {
            return self.full_click(cx, cy);
        }
        if (cx - g.pin.0).hypot(cy - g.pin.1) <= 15.0 {
            self.pinned = !self.pinned;
            return true;
        }
        // Expand/collapse kanan atas semua halaman.
        if (cx - (x + self.w - 26.0)).hypot(cy - 25.0) <= 16.0 {
            if self.page == 15 {
                self.notif_full = !self.notif_full;
                if !self.notif_full {
                    self.hover_hold_w = NOTIF_FULL_W;
                    self.hover_hold_h = NOTIF_FULL_H;
                }
                self.notif_scroll_target =
                    self.notif_scroll_target.min(self.notif_max_scroll());
            } else if self.page == 5 {
                // Expand Ask AI: pill <-> chat 680x364 (preview),
                // tidak ada mode lebih besar.
                self.full.ai_chat = !self.full.ai_chat;
                self.page_full = false;
                if !self.full.ai_chat {
                    self.hover_hold_w = 720.0;
                    self.hover_hold_h = FULL_H;
                }
            } else {
                self.page_full = !self.page_full;
                if !self.page_full {
                    // Panel menyusut menjauhi kursor: tahan terbuka.
                    self.hover_hold_w = FULL_W;
                    self.hover_hold_h = FULL_H;
                }
            }
            return true;
        }
        if self.full.all_open {
            return self.all_pages_click(cx, cy);
        }
        if self.dock_click(cx, cy) {
            return true;
        }
        match self.page {
            0 => {
                if (cx - g.lyric_btn.0).hypot(cy - g.lyric_btn.1) <= 19.0 {
                    if !self.full.on("showLyrics") { return true; }
                    self.lyrics_on = !self.lyrics_on;
                    // Panel menyusut menjauhi kursor: tahan terbuka.
                    self.hover_hold_w = if self.lyrics_on { 0.0 } else { LYRICS_W };
                    return true;
                }
                if self.lyrics_on {
                    let (lx, lw, top, bottom) = self.lyric_view();
                    if cx >= lx && cx <= lx + lw && cy >= top && cy <= bottom {
                        // Drag = scroll manual (hold 4 dtk);
                        // klik tanpa geser = seek (drag_end).
                        self.drag = Drag::LyricScroll;
                        self.full.drag_start = (cx, cy, self.lyric_scroll, false);
                        return true;
                    }
                }
                if (cx - g.prev.0).hypot(cy - g.prev.1) <= 18.0 {
                    media_control("prev");
                    return true;
                }
                if (cx - g.play.0).hypot(cy - g.play.1) <= 20.0 {
                    media_control("play");
                    return true;
                }
                if (cx - g.next.0).hypot(cy - g.next.1) <= 18.0 {
                    media_control("next");
                    return true;
                }
                if (cy - g.seek.1).abs() <= 12.0 && cx >= g.seek.0 - 6.0 && cx <= g.seek.0 + g.seek.2 + 6.0 {
                    self.drag = Drag::Seek;
                    self.drag_to(cx, cy);
                    return true;
                }
                if (cy - g.vol.1).abs() <= 14.0 && cx >= g.vol.0 - 6.0 && cx <= g.vol.0 + g.vol.2 + 6.0 {
                    self.drag = Drag::Volume;
                    self.drag_to(cx, cy);
                    return true;
                }
                false
            }
            15 => {
                // Undo toast melayang di atas dock (tengah).
                if let Some(u) = &self.undo {
                    let uy = self.h - 104.0;
                    let label_w = self.measure_text(&u.label, 13.0, true).min(self.w - 220.0);
                    let tw2 = label_w + 128.0;
                    let tx = x + (self.w - tw2) / 2.0;
                    if cy >= uy && cy <= uy + 38.0 && cx >= tx && cx <= tx + tw2 {
                        if cx >= tx + tw2 - 102.0 && cx <= tx + tw2 - 44.0 {
                            self.undo_clear();
                        } else if cx >= tx + tw2 - 40.0 {
                            self.undo = None;
                        }
                        return true;
                    }
                }
                let pad = if self.notif_full { 34.0 } else { 26.0 };
                let list_x = x + pad;
                let list_w = self.w - pad * 2.0;
                // Clear all.
                if !self.history.is_empty() && cy >= 54.0 && cy <= 81.0 {
                    let clear_w = self.measure_text("Clear all", 11.5, true) + 22.0;
                    if cx >= list_x + list_w - clear_w && cx <= list_x + list_w {
                        self.clear_notifs(None);
                        self.notif_scroll_target = 0.0;
                        return true;
                    }
                }
                // Daftar: klik ditunda sampai mouse-up supaya drag
                // scroll tidak ikut membuka/menutup grup.
                if cy >= 88.0 && cy <= self.h - 72.0
                    && cx >= list_x && cx <= list_x + list_w
                    && !self.history.is_empty()
                {
                    self.drag = Drag::NotifScroll;
                    self.notif_drag = Some((cx, cy, self.notif_scroll_target, 0.0, false));
                    return true;
                }
                false
            }
            _ => self.full_click(cx, cy),
        }
    }

    fn drag_to(&mut self, cx: f32, cy: f32) {
        let g = self.music_geom();
        match self.drag {
            Drag::Seek => {
                if self.media.duration > 0.0 {
                    let f = ((cx - g.seek.0) / g.seek.2).clamp(0.0, 1.0) as f64;
                    self.media.position = f * self.media.duration;
                    self.media_pending_seek = None;
                    self.media_at = unsafe {
                        windows::Win32::System::SystemInformation::GetTickCount64()
                    };
                }
            }
            Drag::Volume => {
                self.volume = ((cx - g.vol.0) / g.vol.2).clamp(0.0, 1.0);
                volume_set(self.volume);
            }
            Drag::NotifScroll => {
                if let Some((sx, sy, start_scroll, _, mut moved)) = self.notif_drag {
                    if (cx - sx).abs() + (cy - sy).abs() > 5.0 {
                        moved = true;
                    }
                    self.notif_drag = Some((sx, sy, start_scroll, 0.0, moved));
                    if moved {
                        let max = self.notif_max_scroll();
                        self.notif_scroll_target =
                            (start_scroll + (sy - cy)).clamp(0.0, max);
                        self.notif_scroll = self.notif_scroll_target;
                    }
                }
            }
            Drag::LyricScroll => {
                let (sx, sy, start, _) = self.full.drag_start;
                if (cx - sx).abs() + (cy - sy).abs() > 5.0 {
                    self.full.drag_start.3 = true;
                }
                if self.full.drag_start.3 {
                    self.lyric_scroll = (start + (sy - cy)).max(0.0);
                    self.lyric_hold_until = unsafe {
                        windows::Win32::System::SystemInformation::GetTickCount64()
                    } + 4000;
                }
            }
            Drag::ShelfDragOut => {
                // Threshold ~6px FISIK (koordinat di sini logis,
                // sudah dibagi skala universal): di bawah itu
                // masih klik biasa, di atasnya wndproc memulai
                // DoDragDrop OLE di luar borrow STATE.
                let (sx, sy, _, _) = self.full.drag_start;
                if (cx - sx).hypot(cy - sy) > 6.0 / ui_scale() {
                    self.full.drag_start.3 = true;
                }
            }
            Drag::ListScroll | Drag::DockScroll | Drag::TranslatePicker => self.full_drag(cx, cy),
            Drag::NoteSelect => {
                // Anchor tetap di titik tekan, caret mengikuti mouse
                // (capture aktif, jadi drag keluar editor tetap jalan).
                self.full.note_caret = self.note_offset_at(cx, cy);
                self.full.needs_draw = true;
            }
            Drag::None => {}
        }
    }

    fn drag_end(&mut self) {
        if self.drag == Drag::LyricScroll && !self.full.drag_start.3
            && self.lyric_state == "synced"
        {
            // Klik baris lirik: seek + reset hold (auto-scroll lagi).
            let (_, cy, _, _) = self.full.drag_start;
            let (_, _, top, _) = self.lyric_view();
            for (i, ry, rh) in self.lyric_rows() {
                let y = top + ry - self.lyric_scroll;
                if cy >= y && cy <= y + rh {
                    let t = self.lyric_lines[i].0;
                    self.media.position = t;
                    self.media_pending_seek = None;
                    self.media_at = unsafe {
                        windows::Win32::System::SystemInformation::GetTickCount64()
                    };
                    media_seek(t);
                    self.lyric_hold_until = 0;
                    break;
                }
            }
        }
        self.full_drag_end();
        if self.drag == Drag::ShelfDragOut && !self.full.shelf_ole_started {
            // Mouse-up sebelum threshold = klik baris biasa.
            // (Bila OLE sempat jalan, finish-nya di wndproc dan
            // drag sudah None, jadi tidak masuk sini.)
            self.shelf_row_click();
        }
        if self.drag == Drag::Seek && self.media.duration > 0.0 {
            media_seek(self.media.position);
        }
        if self.drag == Drag::NotifScroll {
            if let Some((cx, cy, _, _, moved)) = self.notif_drag.take() {
                if !moved {
                    self.notif_click_at(cx, cy);
                }
            }
        }
        self.drag = Drag::None;
    }
    /* Klik kartu Notifications: trash = clear grup, selain itu
       buka/tutup grup inline (banyak grup bisa terbuka). */
    fn notif_click_at(&mut self, cx: f32, cy: f32) {
        let x = (WIN_W as f32 - self.w) / 2.0;
        let pad = if self.notif_full { 34.0 } else { 26.0 };
        let list_x = x + pad;
        let list_w = self.w - pad * 2.0;
        let mut card_y = 88.0 - self.notif_scroll;
        for (app, items) in self.notif_groups_full() {
            let card_h = self.notif_card_h(&app, &items, list_w);
            if cy >= card_y && cy < card_y + 46.0
                && cx >= list_x && cx <= list_x + list_w
            {
                if cx >= list_x + list_w - 40.0 {
                    self.clear_notifs(Some(&app));
                    self.notif_scroll_target =
                        self.notif_scroll_target.min(self.notif_max_scroll());
                } else if self.notif_open.contains(&app) {
                    self.notif_open.remove(&app);
                } else {
                    self.notif_open.insert(app);
                }
                return;
            }
            card_y += card_h + 8.0;
        }
    }
}

struct MusicGeom {
    x: f32,
    col: f32,
    seek: (f32, f32, f32),
    prev: (f32, f32),
    play: (f32, f32),
    next: (f32, f32),
    vol: (f32, f32, f32),
    pin: (f32, f32),
    lyric_btn: (f32, f32),
    lyric_col: (f32, f32),
}


/* Logo app: icon.ico tertanam di exe lewat build.rs (resource
   id 1). Dipakai exe (Explorer/taskbar), tray, dan window class
   pill + Settings. Fallback ikon bawaan Windows bila resource
   gagal dimuat, supaya app tetap jalan. */
pub(crate) fn app_icon(small: bool) -> HICON {
    unsafe {
        let hinst = HINSTANCE(GetModuleHandleW(None).unwrap_or_default().0);
        let name = PCWSTR(1usize as *const u16);
        if small {
            if let Ok(h) = LoadImageW(Some(hinst), name, IMAGE_ICON, 16, 16, LR_DEFAULTCOLOR) {
                return HICON(h.0);
            }
        }
        LoadIconW(Some(hinst), name)
            .unwrap_or_else(|_| LoadIconW(None, IDI_APPLICATION).unwrap_or_default())
    }
}

fn tray_icon(hwnd: HWND, add: bool) {
    unsafe {
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: 1,
            uFlags: NIF_MESSAGE | NIF_ICON | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: app_icon(true),
            ..Default::default()
        };
        let tip: Vec<u16> = format!("Notch Native v{VERSION}").encode_utf16().collect();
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


impl State {
    /* Titik layar fisik di dalam siluet pill/panel saat ini
       atau siluet tujuan expand (panel sedang morph membuka
       karena drag: area tujuan sudah zona drop). Cutout bahu
       concave tidak memicu. */
    fn drop_point_inside(&mut self, sx: i32, sy: i32) -> bool {
        let hwnd = HWND(self.main_hwnd as *mut std::ffi::c_void);
        let mut wr = RECT::default();
        unsafe { let _ = GetWindowRect(hwnd, &mut wr); }
        let sc = ui_scale();
        let lx = (sx - wr.left) as f32 / sc;
        let ly = (sy - wr.top) as f32 / sc;
        self.full.mouse = (lx, ly);
        let x = (WIN_W as f32 - self.w) / 2.0;
        if self.current_silhouette().contains(lx - x, ly, self.w, self.h) {
            return true;
        }
        if self.expanded || self.drop_session.is_some() {
            let (tw, th) = self.open_size();
            let tx = (WIN_W as f32 - tw) / 2.0;
            return self.target_silhouette(true)
                .contains(lx - tx, ly, tw, th);
        }
        false
    }

    fn restore_drop_session(&mut self) {
        if let Some(sess) = self.drop_session.take() {
            self.expanded = sess.expanded;
            self.page = sess.page;
            self.full.all_open = sess.all_open;
            self.page_full = sess.page_full;
            self.notif_full = sess.notif_full;
            self.full.ai_chat = sess.ai_chat;
            self.pinned = sess.pinned;
            self.full.focus = sess.focus;
            self.prev_page = None;
            self.page_t = 1.0;
            // Kursor masih di pill sesudah cancel: jangan
            // langsung membuka lagi karena hover.
            self.hover_latch = !sess.expanded;
        }
        self.full.drop_route = 0;
        self.full.drop_count = 0;
        self.full.shelf_drag_over = false;
        self.full.needs_draw = true;
    }

    /* Handler OLE drag-in eksternal. Routing: Ask AI terbuka
       -> lampiran; OCR terbuka -> OCR; selain itu Shelf
       (termasuk pill idle tertutup dan halaman lain). */
    fn external_drop(&mut self, event: droptarget::DropEvent) -> bool {
        use droptarget::DropEvent;
        match event {
            DropEvent::Leave => {
                if self.drop_session.is_some() {
                    self.restore_drop_session();
                }
                false
            }
            DropEvent::Enter { paths, x, y }
            | DropEvent::Over { paths, x, y } => {
                if self.fs_hidden || self.full.settings_hwnd != 0 {
                    return false;
                }
                if !self.drop_point_inside(x, y) {
                    if let Some(sess) = &mut self.drop_session {
                        if sess.leave_at == 0 {
                            sess.leave_at = full::now_tick();
                        }
                    }
                    return false;
                }
                if self.drop_session.is_none() {
                    let route = if self.expanded && self.page == 5
                        && !self.full.all_open {
                        2
                    } else if self.expanded && self.page == 9
                        && !self.full.all_open {
                        3
                    } else {
                        1
                    };
                    if route == 2 && self.full.ai_busy {
                        return false;
                    }
                    self.drop_session = Some(DropSession {
                        expanded: self.expanded,
                        page: self.page,
                        all_open: self.full.all_open,
                        page_full: self.page_full,
                        notif_full: self.notif_full,
                        ai_chat: self.full.ai_chat,
                        pinned: self.pinned,
                        focus: self.full.focus,
                        route,
                        leave_at: 0,
                    });
                    self.expanded = true;
                    self.hover_latch = false;
                    self.prev_page = None;
                    self.page_t = 1.0;
                    self.full.shelf_confirm = false;
                    if route == 2 {
                        self.full.ai_key_open = false;
                    }
                    match route {
                        1 => {
                            self.page = 3;
                            self.full.all_open = false;
                            self.page_full = false;
                            self.notif_full = false;
                        }
                        2 => {
                            self.full.ai_chat = true;
                            self.full.all_open = false;
                        }
                        _ => {}
                    }
                    self.full.drop_route = route;
                }
                if let Some(sess) = &mut self.drop_session {
                    sess.leave_at = 0;
                }
                if !paths.is_empty() {
                    self.full.drop_count = paths.len();
                }
                self.full.shelf_drag_over = self.full.drop_route == 1;
                self.full.needs_draw = true;
                true
            }
            DropEvent::Drop { paths, x, y } => {
                let route = self.drop_session.map(|s| s.route)
                    .unwrap_or(if self.expanded && self.page == 5 {
                        2
                    } else if self.expanded && self.page == 9 {
                        3
                    } else {
                        1
                    });
                if paths.is_empty() || !self.drop_point_inside(x, y) {
                    if self.drop_session.is_some() {
                        self.restore_drop_session();
                    }
                    return false;
                }
                // Sesi selesai: panel tujuan tetap terbuka.
                self.drop_session = None;
                self.full.drop_route = 0;
                self.full.drop_count = 0;
                self.full.shelf_drag_over = false;
                self.expanded = true;
                self.hover_latch = false;
                self.drop_paths_route(paths, route);
                self.full.needs_draw = true;
                true
            }
        }
    }
}

/* Callback IDropTarget (thread UI). STATE sedang di-borrow
   (dialog/modal lain) = tolak sesaat; DragOver berikutnya
   mencoba lagi, tidak panic. */
fn external_drop_event(event: droptarget::DropEvent) -> bool {
    STATE.with(|s| {
        if let Ok(mut g) = s.try_borrow_mut() {
            if let Some(st) = g.as_mut() {
                return st.external_drop(event);
            }
        }
        false
    })
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if matches!(msg, WM_GETMINMAXINFO | WM_NCCREATE | WM_NCCALCSIZE | WM_CREATE) {
        CREATE_LOG.with(|l| {
            if let Ok(mut l) = l.try_borrow_mut() {
                if l.len() < 64 {
                    l.push(msg);
                }
            }
        });
    }
    let is_settings = SETTINGS_HWND.with(|c| {
        let v = c.get();
        v != 0 && hwnd.0 as isize == v
    });
    if is_settings {
        return full::settings_wndproc(hwnd, msg, wp, lp);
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
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.step(hwnd);
                }
                }
            });
            LRESULT(0)
        }
        WM_NCHITTEST => {
            let sx = (lp.0 & 0xFFFF) as i16 as f32;
            let sy = ((lp.0 >> 16) & 0xFFFF) as i16 as f32;
            let inside = STATE.with(|s| {
                s.try_borrow().ok().and_then(|g| g.as_ref().map(|st| {
                    let (px, py, _pw, _ph) = st.pill_rect(hwnd);
                    // Hit-test siluet persis: klik di cutout bahu
                    // concave / sudut bawah jatuh ke desktop
                    // (HTTRANSPARENT), badan + bahu yang terisi
                    // tetap HTCLIENT. Ini juga yang menjaga
                    // pengecualian toast aksi di bawah.
                    let sc = ui_scale();
                    let inside = st.current_silhouette().contains(
                        (sx - px) / sc, (sy - py) / sc, st.w, st.h);
                    if !st.expanded
                        && (st.full.on("clickThrough")
                            || st.full.value("layerMode") == "clickthrough") {
                        // Pengecualian: area toast aksi tetap bisa
                        // diklik; di luar toast click-through
                        // seperti biasa. Sesudah toast hilang
                        // pengecualian ikut hilang (tidak nyangkut).
                        let action = st.full.pill_toast.as_ref()
                            .map(|t| t.action.is_some()).unwrap_or(false);
                        return (action || st.full.drop_probe) && inside;
                    }
                    inside
                }))
            });
            match inside {
                Some(true) => LRESULT(HTCLIENT as isize),
                Some(false) => LRESULT(HTTRANSPARENT as isize),
                None => DefWindowProcW(hwnd, msg, wp, lp),
            }
        }
        WM_LBUTTONDOWN => {
            // Koordinat fisik jendela -> logis (skala universal).
            let cx = (lp.0 & 0xFFFF) as i16 as f32 / ui_scale();
            let cy = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / ui_scale();
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    let focus_before = st.full.focus;
                    let expanded_before = st.expanded;
                    let action_before = st.full.pill_toast.as_ref()
                        .map(|t| t.action.is_some()).unwrap_or(false)
                        || st.full.toast_msg.as_ref()
                            .map(|t| t.action.is_some()).unwrap_or(false);
                    let (page_before, all_before, menu_before) =
                        (st.page, st.full.all_open, st.full.settings_menu);
                    if st.click(cx, cy) {
                        // Animasi tekan semua kontrol: aksi sudah
                        // jalan di click(), ini murni visual.
                        // Tanpa ripple: input (fokus baru), slider
                        // drag, scroll/list, drag-out Shelf, dan
                        // klik membuka pill idle.
                        let suppress = (!expanded_before && !action_before)
                            || matches!(st.drag, Drag::Seek | Drag::Volume
                                | Drag::NotifScroll | Drag::ListScroll
                                | Drag::LyricScroll | Drag::NoteSelect
                                | Drag::TranslatePicker
                                | Drag::ShelfDragOut)
                            || (st.full.focus != focus_before
                                && !st.full.focus.is_empty());
                        if !suppress {
                            st.trigger_press(0, cx, cy, page_before,
                                             all_before, menu_before);
                        }
                        if st.drag != Drag::None {
                            let _ = SetCapture(hwnd);
                        }
                        st.draw(hwnd);
                    }
                }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let cx = (lp.0 & 0xFFFF) as i16 as f32 / ui_scale();
            let cy = ((lp.0 >> 16) & 0xFFFF) as i16 as f32 / ui_scale();
            /* Shelf drag-out: begitu threshold lewat, DoDragDrop
               OLE harus jalan TANPA borrow STATE (loop modalnya
               memompa pesan; timer step/hover polling butuh
               borrow itu). Jadi ekstrak path, gambar baris
               meredup, lepas borrow, baru drag. drag tetap
               ShelfDragOut selama modal supaya step menahan
               panel terbuka. */
            let mut pending: Option<String> = None;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    if st.drag != Drag::None {
                        st.drag_to(cx, cy);
                        if st.drag == Drag::ShelfDragOut
                            && st.full.drag_start.3
                            && !st.full.shelf_ole_started {
                            if let Some(i) = st.full.shelf_drag_idx {
                                if i < st.full.shelf.len() {
                                    st.full.shelf_ole_started = true;
                                    pending = Some(st.full.shelf[i].clone());
                                }
                            }
                        }
                        st.draw(hwnd);
                    }
                }
                }
            });
            if let Some(path) = pending {
                let result = dragout::shelf_drag_out(&path);
                STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                            st.shelf_drag_finish(&path, result);
                            st.draw(hwnd);
                        }
                    }
                });
                // Capture mouse dari LBUTTONDOWN dilepas di sini;
                // LBUTTONUP yang mungkin menyusul jadi no-op
                // karena drag sudah None.
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            // Hover badan baris Shelf / tombol toast aksi =
            // kursor tangan.
            let grab = STATE.with(|s| {
                s.try_borrow().ok().and_then(|g| {
                    g.as_ref().map(|st| {
                        (st.expanded && st.full.drop_route == 0
                            && st.shelf_hover_row().is_some())
                            || st.action_toast_hover()
                    })
                }).unwrap_or(false)
            });
            if grab {
                unsafe {
                    if let Ok(cur) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(cur));
                    }
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wp, lp)
        }
        WM_MOUSEHWHEEL => {
            // Swipe dua jari horizontal: ganti halaman / scroll dock.
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.full_hwheel(delta);
                    st.draw(hwnd);
                }
                }
            });
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            // Scroll daftar Notifications (wheel + two-finger).
            let delta = ((wp.0 >> 16) & 0xFFFF) as i16 as f32;
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    if unsafe { GetAsyncKeyState(0x10) } < 0 {
                        // Shift+wheel = swipe horizontal.
                        st.full_hwheel(-delta);
                        st.draw(hwnd);
                    } else if st.expanded && st.page == 15 && !st.full.all_open {
                        let max = st.notif_max_scroll();
                        st.notif_scroll_target =
                            (st.notif_scroll_target - delta / 120.0 * 56.0)
                                .clamp(0.0, max);
                        st.draw(hwnd);
                    } else if st.expanded {
                        st.full_wheel(delta);
                        st.draw(hwnd);
                    }
                }
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    if st.drag != Drag::None {
                        st.drag_end();
                        let _ = ReleaseCapture();
                        st.draw(hwnd);
                    }
                }
                }
            });
            LRESULT(0)
        }
        WM_CHAR => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.full_char(wp.0 as u32);
                    let main = HWND(st.main_hwnd as *mut std::ffi::c_void);
                    st.draw(main);
                }
                }
            });
            LRESULT(0)
        }
        WM_KEYDOWN => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.full_key(wp.0);
                    let main = HWND(st.main_hwnd as *mut std::ffi::c_void);
                    st.draw(main);
                }
                }
            });
            LRESULT(0)
        }
        WM_DROPFILES => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.full_drop(wp.0);
                    let main = HWND(st.main_hwnd as *mut std::ffi::c_void);
                    st.draw(main);
                }
                }
            });
            LRESULT(0)
        }
        WM_TRAY => {
            let event = (lp.0 & 0xFFFF) as u32;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                STATE.with(|s| {
                    if let Ok(mut g) = s.try_borrow_mut() {
                        if let Some(st) = g.as_mut() {
                        st.tray_menu(hwnd);
                    }
                    }
                });
            }
            LRESULT(0)
        }
        // Resolusi/DPI berubah: skala universal dihitung ulang
        // sekarang juga (cek per detik di step jadi cadangan bila
        // STATE sedang di-borrow saat pesan ini masuk).
        0x02E0 | 0x007E => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                        st.scale_at = windows::Win32::System::SystemInformation::GetTickCount64();
                        if st.apply_ui_scale(hwnd) {
                            st.draw(hwnd);
                        }
                    }
                }
            });
            LRESULT(0)
        }
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            STATE.with(|s| {
                if let Ok(g) = s.try_borrow() {
                    if let Some(st) = g.as_ref() {
                    if st.layered_fallback {
                        let _ = BitBlt(hdc, 0, 0, st.dib_w, st.dib_h,
                                       Some(st.mem_dc), 0, 0, SRCCOPY);
                    }
                }
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_RBUTTONDOWN => {
            STATE.with(|s| {
                if let Ok(mut g) = s.try_borrow_mut() {
                    if let Some(st) = g.as_mut() {
                    st.tray_menu(hwnd);
                }
                }
            });
            LRESULT(0)
        }
        WM_DESTROY => {
            droptarget::unregister(hwnd);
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
    /* Panic juga tidak boleh diam-diam (panic=abort + subsystem
       windows = mati tanpa jejak): tampilkan pesannya. */
    std::panic::set_hook(Box::new(|info| unsafe {
        let msg = HSTRING::from(format!(
            "Notch Native crash:\n{info}\n\nScreenshot pesan ini kirim ke Muse."));
        MessageBoxW(None, &msg, w!("Notch Native"), MB_OK | MB_ICONERROR);
    }));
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
            /* Instance lama masih jalan: jangan keluar diam-diam
               (kelihatan seperti "gamau kebuka, no error"). */
            MessageBoxW(None,
                w!("Notch Native sudah jalan.\nTutup dulu yang lama (klik kanan pill / tray > Exit, atau End task di Task Manager), lalu jalankan lagi."),
                w!("Notch Native"), MB_OK | MB_ICONINFORMATION);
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
            hIcon: app_icon(false),
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hbrBackground: CreateSolidBrush(COLORREF(0)),
            lpszClassName: class,
            hIconSm: app_icon(true),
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
        // Skala universal sejak start (resolusi + DPI monitor utama).
        let (init_scale, _) = monitor_ui_scale(monitor, 0);
        set_ui_scale(init_scale);
        let (win_pw, win_ph) = (win_phys_w(), win_phys_h());
        let mon_w = mi.rcMonitor.right - mi.rcMonitor.left;
        let (win_x, win_y) = if mon_w > 0 {
            (mi.rcMonitor.left + (mon_w - win_pw) / 2, mi.rcMonitor.top)
        } else {
            // GetMonitorInfoW gagal: jangan pakai rect nol (-350,0).
            ((GetSystemMetrics(SM_CXSCREEN) - win_pw) / 2, 0)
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
             WS_POPUP, win_x, win_y, win_pw, win_ph),
            ("layered+topmost/popup",
             WS_EX_LAYERED | WS_EX_TOPMOST,
             WS_POPUP, win_x, win_y, win_pw, win_ph),
            ("polos/popup",
             WINDOW_EX_STYLE(0),
             WS_POPUP, win_x, win_y, win_pw, win_ph),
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
                WS_POPUP, win_x, win_y, win_pw, win_ph,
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
                hwnd, Some(HWND_TOPMOST), win_x, win_y, win_pw, win_ph,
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
        bmi.bmiHeader.biWidth = win_pw;
        bmi.bmiHeader.biHeight = -win_ph;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB.0;
        bmi.bmiHeader.biSizeImage = (win_pw * win_ph * 4) as u32;
        let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
        let dib = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut bits, None, 0) {
            Ok(h) if !h.is_invalid() && !bits.is_null() => h,
            first => {
                /* Coba lagi lewat DC layar + tinggi positif. */
                let screen = GetDC(None);
                bmi.bmiHeader.biHeight = win_ph;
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

        let (lyric_tx, lyric_rx) = channel();
        let device_poll_on = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        STATE.with(|s| {
            *s.borrow_mut() = Some(State {
                factory,
                dwrite,
                rt,
                mem_dc,
                dib,
                bits: bits as *mut u32,
                dib_w: win_pw,
                dib_h: win_ph,
                scale_at: 0,
                layered_fallback: false,
                w: IDLE_W,
                h: IDLE_H,
                vw: 0.0,
                vh: 0.0,
                expanded: false,
                pinned: false,
                page: 0,
                page_t: 1.0,
                prev_page: None,
                page_dir: 1.0,
                last_tick: 0,
                frame_ms: 0.0,
                second: 61,
                media: MediaInfo::default(),
                media_rx: spawn_media_poll(),
                media_at: 0,
                media_pending_seek: None,
                volume: volume_get().unwrap_or(0.59),
                eq_smooth: [0.0; 4],
                eq_tick: 0,
                eq_at: 0,
                eq_retry_at: 0,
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
                notif_init: false,
                toast: None,
                charge_toast: None,
                charge_queue: None,
                charge_stable: None,
                charge_pending: None,
                device_toast: None,
                device_queue: Vec::new(),
                known_devices: None,
                pending_devices: std::collections::HashMap::new(),
                device_rx: spawn_device_poll(device_poll_on.clone()),
                device_poll_on,
                history: load_history(),
                notif_open: std::collections::HashSet::new(),
                notif_scroll: 0.0,
                notif_scroll_target: 0.0,
                notif_full: false,
                page_full: false,
                ai_return_page: None,
                esc_down: false,
                notif_drag: None,
                hover_hold_h: 0.0,
                undo: None,
                icon_bmps: std::collections::HashMap::new(),
                lyrics_on: false,
                lyric_key: String::new(),
                lyric_state: "",
                lyric_lines: Vec::new(),
                lyric_tx,
                lyric_rx,
                lyric_pill_line: String::new(),
                lyric_pill_text: String::new(),
                lyric_pill_w: IDLE_W,
                lyric_pill_prev: String::new(),
                lyric_pill_fade: 1.0,
                lyric_last_active: 0,
                lyric_active_key: String::new(),
                lyric_scroll: 0.0,
                lyric_hold_until: 0,
                hover_latch: false,
                hover_hold_w: 0.0,
                last_cursor: (-1, -1),
                last_interact: 0,
                fs_hidden: false,
                art_bmp: None,
                grad_key: String::new(),
                grad_from: None,
                grad_to: None,
                grad_start: 0,
                full: full::Full::load(),
                main_hwnd: hwnd.0 as isize,
                drop_session: None,
                drop_target: None,
                attach_bmps: std::collections::HashMap::new(),
            });
        });
        /* Tampilkan dulu baru present: UpdateLayeredWindow pada
           jendela yang belum pernah ditampilkan bisa tidak
           menghasilkan apa-apa di sebagian konfigurasi. */
        tray_icon(hwnd, true);
        /* Drag-in OLE asli (hover membuka Shelf/Ask AI).
           Gagal register = fallback WM_DROPFILES lama
           (drop tanpa hover), app tetap jalan. */
        match droptarget::register(hwnd, external_drop_event) {
            Ok(target) => {
                STATE.with(|s| {
                    if let Some(st) = s.borrow_mut().as_mut() {
                        st.drop_target = Some(target);
                    }
                });
            }
            Err(_) => {
                windows::Win32::UI::Shell::DragAcceptFiles(hwnd, true);
            }
        }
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

#[cfg(test)]
mod lyric_viewport_tests {
    use super::{lyric_viewport, FULL_H, LYRIC_VIEW_TOP, OPEN_H};

    #[test]
    fn lyric_viewport_stays_below_header() {
        // Header (pin/expand/baterai/tanggal/jam/equalizer)
        // berakhir sekitar y=41; lirik tidak boleh mulai di atasnya.
        assert!(LYRIC_VIEW_TOP >= 44.0);
        for panel_h in [OPEN_H, FULL_H, 330.0, 520.0] {
            let (top, bottom) = lyric_viewport(panel_h);
            assert_eq!(top, LYRIC_VIEW_TOP);
            assert!(bottom > top, "panel {panel_h}: {top}..{bottom}");
            assert_eq!(bottom, panel_h - 72.0);
        }
    }

    #[test]
    fn lyric_viewport_safe_at_animation_heights() {
        for panel_h in [0.0, 38.0, 55.0, 90.0, 119.0, 120.0, -10.0,
                        f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            let (top, bottom) = lyric_viewport(panel_h);
            assert_eq!(top, LYRIC_VIEW_TOP);
            assert!(bottom >= top, "panel {panel_h}: {top}..{bottom}");
            assert!((bottom - top).is_finite());
        }
    }
}
