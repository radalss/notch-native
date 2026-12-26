//! Notch Native — prototipe full native Rust (Win32 + Direct2D).
//! Terpisah dari Notch Island (Tauri/WebView2): untuk membandingkan
//! RAM dan smoothness animasi. Tanpa browser engine sama sekali:
//! jendela layered transparan, pill digambar Direct2D, animasi
//! spring diintegrasikan per frame dengan timer 8ms.
//!
//! Hover pill = expand, keluar = collapse, klik panel = ganti
//! halaman (Music/Pomodoro/Water/Todo), klik kanan = keluar.
//! Sudut panel menampilkan frame time rata-rata + working set
//! proses ini, supaya bisa dibandingkan langsung dengan versi
//! WebView2 di Task Manager.

#![windows_subsystem = "windows"]

use std::cell::RefCell;
use windows::core::{w, HSTRING, Interface, Result, PCWSTR};
use windows_numerics::Vector2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentProcessId};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::*;

// Ukuran logis sama dengan Notch Island (panel 494x215, dock 252).
const WIN_W: i32 = 700;
const WIN_H: i32 = 300;
const IDLE_W: f32 = 271.0;
const IDLE_H: f32 = 44.0;
const OPEN_W: f32 = 494.0;
const OPEN_H: f32 = 252.0;

const PAGES: [(&str, &str, &str); 4] = [
    ("Music", "No music playing", "Play a song in Spotify, YouTube..."),
    ("Pomodoro", "25:00", "Focus - 1 of 4"),
    ("Water", "0.0 / 1.5 L", "Drink reminder off"),
    ("TodoList", "No tasks today", "Click panel to switch page"),
];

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
    page: usize,
    page_t: f32, // 0..1 progress transisi halaman
    last_tick: u64,
    frame_ms: f32,
    second: u16,
}

thread_local! {
    static STATE: RefCell<Option<State>> = const { RefCell::new(None) };
    /* Pesan yang diterima wndproc selama CreateWindowExW. Kalau
       pembuatan gagal tapi daftar ini kosong, wndproc tidak pernah
       dipanggil: veto dari luar proses (WH_CBT hook), bukan kode ini. */
    static CREATE_LOG: RefCell<Vec<u32>> = const { RefCell::new(Vec::new()) };
}

fn color(r: f32, g: f32, b: f32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F { r, g, b, a }
}
fn rect(x: f32, y: f32, w: f32, h: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: x, top: y, right: x + w, bottom: y + h }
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

impl State {
    fn brush(&self, c: D2D1_COLOR_F) -> ID2D1SolidColorBrush {
        unsafe { self.rt.cast::<ID2D1RenderTarget>().unwrap().CreateSolidColorBrush(&c, None).unwrap() }
    }
    fn text(&self, s: &str, x: f32, y: f32, w: f32, size: f32, bold: bool, c: D2D1_COLOR_F, center: bool) {
        unsafe {
            let weight = if bold { DWRITE_FONT_WEIGHT_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
            if let Ok(fmt) = self.dwrite.CreateTextFormat(
                w!("Segoe UI"), None, weight, DWRITE_FONT_STYLE_NORMAL,
                DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"),
            ) {
                if center {
                    let _ = fmt.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER);
                }
                let wide: Vec<u16> = s.encode_utf16().collect();
                self.rt.DrawText(
                    &wide, &fmt, &rect(x, y, w, size * 1.6), &self.brush(c),
                    D2D1_DRAW_TEXT_OPTIONS_NONE, DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
    fn cat(&self, cx: f32, cy: f32, s: f32) {
        // Kucing garis pink: kepala, telinga segitiga, mata, ekor.
        unsafe {
            let pink = self.brush(color(0.98, 0.31, 0.42, 1.0));
            for side in [-1.0f32, 1.0] {
                if let Ok(geo) = self.factory.CreatePathGeometry() {
                    if let Ok(sink) = geo.Open() {
                        sink.BeginFigure(
                            Vector2 { X: cx + side * 9.0 * s, Y: cy - 6.0 * s },
                            D2D1_FIGURE_BEGIN_HOLLOW,
                        );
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
                    &D2D1_ELLIPSE {
                        point: Vector2 { X: cx + side * 5.0 * s, Y: cy - 1.0 * s },
                        radiusX: 1.8 * s, radiusY: 2.6 * s,
                    },
                    &pink,
                );
            }
            self.rt.DrawLine(
                Vector2 { X: cx + 13.0 * s, Y: cy + 6.0 * s },
                Vector2 { X: cx + 20.0 * s, Y: cy - 4.0 * s },
                &pink, 2.2 * s, None,
            );
        }
    }
    #[allow(dead_code)] // dipakai lagi saat prototipe punya musik asli
    fn eq(&self, x: f32, cy: f32, t: f32) {
        unsafe {
            let white = self.brush(color(1.0, 1.0, 1.0, 0.9));
            for i in 0..4 {
                let h = 4.0 + 9.0 * (0.5 + 0.5 * (t * 6.0 + i as f32 * 1.7).sin());
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: rect(x + i as f32 * 6.0, cy - h / 2.0, 3.5, h), radiusX: 1.7, radiusY: 1.7 },
                    &white,
                );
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
            // Panel hitam, sudut atas rata (nempel tepi layar), bawah bulat.
            let radius = 22.0 + 18.0 * open;
            self.rt.FillRoundedRectangle(
                &D2D1_ROUNDED_RECT { rect: rect(x, -radius, w, h + radius), radiusX: radius, radiusY: radius },
                &self.brush(color(0.0, 0.0, 0.0, 0.96)),
            );
            let now = GetLocalTime();
            let clock = format!("{:02}:{:02}", now.wHour, now.wMinute);
            if open < 0.55 {
                // Idle: kucing + jam + equalizer, fade out saat membuka.
                let a = 1.0 - open / 0.55;
                self.cat(x + 34.0, h / 2.0, 0.95);
                self.text(&clock, x + w / 2.0 - 60.0, h / 2.0 - 13.0, 120.0, 20.0, true,
                          color(1.0, 1.0, 1.0, a), true);
                /* Equalizer idle dihapus: hanya tampil saat musik
                   play, prototipe ini tidak memutar musik. */
            }
            if open > 0.35 {
                let a = ((open - 0.35) / 0.65).clamp(0.0, 1.0);
                let (name, big, small) = PAGES[self.page];
                // Header: tanggal + jam kanan.
                self.text(&format!("{}  {}", name, clock), x + 28.0, 16.0, w - 56.0, 15.0, true,
                          color(1.0, 1.0, 1.0, a), false);
                // Konten halaman, geser masuk dari kanan.
                let slide = (1.0 - self.page_t) * 26.0;
                self.text(big, x + 28.0 + slide, 58.0, w - 56.0, 30.0, true,
                          color(1.0, 1.0, 1.0, a * self.page_t), false);
                self.text(small, x + 28.0 + slide, 102.0, w - 56.0, 15.0, false,
                          color(0.62, 0.62, 0.66, a * self.page_t), false);
                if self.page == 0 {
                    // Progress musik contoh.
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: rect(x + 28.0, 148.0, w - 56.0, 5.0), radiusX: 2.5, radiusY: 2.5 },
                        &self.brush(color(0.29, 0.29, 0.31, a)),
                    );
                    self.rt.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: rect(x + 28.0, 148.0, (w - 56.0) * 0.35, 5.0), radiusX: 2.5, radiusY: 2.5 },
                        &self.brush(color(0.98, 0.31, 0.42, a)),
                    );
                }
                // Dock: ikon + label, aktif pink.
                let dock_w = 320.0;
                let dx = x + (w - dock_w) / 2.0;
                let dy = h - 52.0;
                self.rt.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect: rect(dx, dy, dock_w, 42.0), radiusX: 21.0, radiusY: 21.0 },
                    &self.brush(color(0.11, 0.11, 0.12, a)),
                );
                for (i, (label, _, _)) in PAGES.iter().enumerate() {
                    let cx = dx + 40.0 + i as f32 * 80.0;
                    let active = i == self.page;
                    let c = if active { color(0.98, 0.31, 0.42, a) } else { color(0.75, 0.75, 0.78, a) };
                    self.rt.FillEllipse(
                        &D2D1_ELLIPSE { point: Vector2 { X: cx, Y: dy + 14.0 }, radiusX: 5.0, radiusY: 5.0 },
                        &self.brush(c),
                    );
                    self.text(label, cx - 40.0, dy + 23.0, 80.0, 10.5, active, c, true);
                }
                // Metrik perbandingan: frame time + RAM proses ini.
                self.text(
                    &format!("native  {:.1} ms/frame  {:.1} MB", self.frame_ms, working_set_mb()),
                    x + 28.0, h - 72.0, w - 56.0, 11.0, false,
                    color(0.45, 0.85, 0.55, a), false,
                );
            }
            let _ = self.rt.EndDraw(None, None);

            /* DC render target di sebagian driver menulis RGB tapi
               alpha 0: UpdateLayeredWindow lalu menampilkan nol
               piksel (jendela tidak muncul sama sekali). Perbaiki
               alpha langsung di DIB: piksel berwarna jadi opaque,
               dan bila tengah pill alpha-nya 0, isi alpha area pill. */
            if !self.bits.is_null() {
                let px = std::slice::from_raw_parts_mut(
                    self.bits, (WIN_W * WIN_H) as usize);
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

            // Present ke jendela layered (alpha per piksel).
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
                /* Fallback: alpha jendela penuh + WM_PAINT BitBlt,
                   supaya pill tetap muncul walau ULW ditolak. */
                self.layered_fallback = true;
                let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 255, LWA_ALPHA);
                let _ = InvalidateRect(Some(hwnd), None, false);
            }
        }
    }

    /// Rect pill saat ini dalam koordinat layar.
    fn pill_rect(&self, hwnd: HWND) -> (f32, f32, f32, f32) {
        let mut wr = RECT::default();
        unsafe {
            let _ = GetWindowRect(hwnd, &mut wr);
        }
        let x = wr.left as f32 + (WIN_W as f32 - self.w) / 2.0;
        (x, wr.top as f32, self.w, self.h)
    }

    fn step(&mut self, hwnd: HWND) {
        /* Hover TIDAK mengandalkan WM_MOUSEMOVE/WM_MOUSELEAVE:
           jendela layered per-pixel-alpha hanya menerima pesan
           mouse di piksel opaque, dan jendela lain di atas pill
           (mis. Notch Island WebView2 yang juga di tengah atas)
           bisa menangkap mouse lebih dulu — pill muncul tapi hover
           tidak pernah sampai, persis laporan di PC Aru. Polling
           posisi kursor global tiap tick kebal dua-duanya.
           Area hover: saat expanded pakai ukuran panel penuh
           (kursor di tepi panel tidak memicu collapse di tengah
           animasi membuka), saat collapse/idle pakai ukuran pill
           saat ini (masuk lagi ke panel yang menyusut = buka lagi,
           diam di idle = tetap idle). */
        unsafe {
            let mut pt = POINT::default();
            if GetCursorPos(&mut pt).is_ok() {
                let (px, py, pw, ph) = self.pill_rect(hwnd);
                let (hw, hh) = if self.expanded {
                    (OPEN_W, OPEN_H)
                } else {
                    (pw, ph)
                };
                let hx = px + (pw - hw) / 2.0;
                let inside = (pt.x as f32) >= hx
                    && (pt.x as f32) <= hx + hw
                    && (pt.y as f32) >= py
                    && (pt.y as f32) <= py + hh;
                self.expanded = inside;
            }
        }
        let now = unsafe { windows::Win32::System::SystemInformation::GetTickCount64() };
        let dt = ((now.saturating_sub(self.last_tick)) as f32 / 1000.0).clamp(0.001, 0.05);
        if self.last_tick > 0 {
            let ms = dt * 1000.0;
            self.frame_ms = if self.frame_ms == 0.0 { ms } else { self.frame_ms * 0.9 + ms * 0.1 };
        }
        self.last_tick = now;
        // Spring kritis-ish: kaku tapi tidak overshoot berlebihan.
        let (tw, th) = if self.expanded { (OPEN_W, OPEN_H) } else { (IDLE_W, IDLE_H) };
        let (k, c) = (210.0f32, 27.0f32);
        self.vw += ((tw - self.w) * k - self.vw * c) * dt;
        self.vh += ((th - self.h) * k - self.vh * c) * dt;
        self.w += self.vw * dt;
        self.h += self.vh * dt;
        if (tw - self.w).abs() < 0.4 && self.vw.abs() < 4.0 { self.w = tw; self.vw = 0.0; }
        if (th - self.h).abs() < 0.4 && self.vh.abs() < 4.0 { self.h = th; self.vh = 0.0; }
        self.page_t = (self.page_t + dt / 0.34).min(1.0);
        let sec = unsafe { GetLocalTime().wSecond };
        if sec != self.second {
            /* Tetap di atas jendela topmost lain (Notch Island)
               supaya klik panel juga sampai, tanpa mengambil fokus. */
            unsafe {
                let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0,
                                     SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        let animating = self.vw != 0.0 || self.vh != 0.0 || self.page_t < 1.0;
        if animating || !self.expanded || sec != self.second {
            self.second = sec;
            self.draw(hwnd);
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
        /* Eksplisit, jangan andalkan default: WM_NCCREATE wajib TRUE
           dan WM_CREATE wajib 0. Return FALSE/-1 membatalkan
           CreateWindowExW dengan GetLastError 0 persis seperti
           laporan di PC Aru. */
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
        /* Hover diurus polling kursor di step(); di sini hanya
           hit-test: di dalam pill = HTCLIENT (klik ganti halaman /
           klik kanan keluar sampai), di luar pill = HTTRANSPARENT
           supaya area transparan 700x300 tidak memblokir aplikasi
           di bawahnya. lParam WM_NCHITTEST = koordinat layar. */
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
            STATE.with(|s| {
                if let Some(st) = s.borrow_mut().as_mut() {
                    if st.expanded {
                        st.page = (st.page + 1) % PAGES.len();
                        st.page_t = 0.0;
                    }
                }
            });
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
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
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
                page: 0,
                page_t: 1.0,
                last_tick: 0,
                frame_ms: 0.0,
                second: 61,
            });
        });
        /* Tampilkan dulu baru present: UpdateLayeredWindow pada
           jendela yang belum pernah ditampilkan bisa tidak
           menghasilkan apa-apa di sebagian konfigurasi. */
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
